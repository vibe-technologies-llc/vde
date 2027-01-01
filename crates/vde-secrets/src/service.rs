use std::{collections::HashMap, sync::Arc};

use parking_lot::Mutex;
use smol::channel::Receiver;
use vde_vault::{Attributes, Item as Kept, Place, Sealing};
use vde_work::{Asked, Doing};
use zbus::{
    Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant,
    connection::Builder,
    fdo::{self, RequestNameFlags},
    interface,
    message::Header,
    object_server::SignalEmitter,
};
use zeroize::Zeroizing;

use crate::{
    askers,
    error::{Error, Refused},
    host::{Host, Wish},
    notice,
    paths::{self, ALIASES, COLLECTIONS, PROMPTS, SERVICE, SESSIONS},
    portal::{self, Portal},
    safe::{Asker, Deed, News, Refusal, Safe},
    telling,
};

const NAME: &str = "org.freedesktop.secrets";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
const USUAL_ALIAS: &str = "default";

type Sent = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);
type Properties = HashMap<String, OwnedVariant>;
type Result<T, E = Refused> = std::result::Result<T, E>;

struct Service(Arc<Host>);

struct Collection(Arc<Host>);

struct Item(Arc<Host>);

struct Session(Arc<Host>);

struct Prompt(Arc<Host>);

#[interface(name = "org.freedesktop.Secret.Service")]
impl Service {
    async fn open_session(
        &self,
        algorithm: String,
        input: OwnedVariant,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(OwnedVariant, OwnedObjectPath)> {
        const PLAIN: &str = "plain";
        const SEALED: &str = "dh-ietf1024-sha256-aes128-cbc-pkcs7";

        let not_known = |said: String| {
            Refused::ZBus(zbus::Error::FDO(Box::new(fdo::Error::NotSupported(said))))
        };
        let (line, output) = match algorithm.as_str() {
            PLAIN => (Sealing::Plain, OwnedVariant::try_from(Variant::from(""))),

            SEALED => {
                let theirs: Vec<u8> = Vec::try_from(input).unwrap_or_default();
                let (line, ours) = smol::unblock(move || Sealing::agreed(&theirs))
                    .await
                    .map_err(Refusal::from)?
                    .ok_or_else(|| not_known("this is no public key".to_owned()))?;

                (line, OwnedVariant::try_from(Variant::from(ours)))
            }

            other => return Err(not_known(format!("{other} is not spoken here"))),
        };
        let asker = asker(&self.0, &header, bus).await;

        Ok((output?, self.0.begins_a_session(&asker, line)))
    }

    async fn create_collection(
        &self,
        properties: Properties,
        alias: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(OwnedObjectPath, OwnedObjectPath)> {
        let label = said::<String>(&properties, COLLECTION, "Label").unwrap_or_default();
        let is_usual = alias == USUAL_ALIAS;
        let there = self
            .0
            .looks(|safe| safe.usual().filter(|_| is_usual).map(paths::of_a_ring));

        if let Some(there) = there {
            return Ok((there, paths::nowhere()));
        }

        let asker = asker(&self.0, &header, bus).await;
        let (wished, by) = (label.clone(), asker.program.clone());
        let made = self
            .0
            .does(move |safe| safe.adds_a_ring(&label, is_usual, &by))
            .await;

        match made {
            Ok(ring) => Ok((paths::of_a_ring(&ring), paths::nowhere())),

            Err(Refusal::Closed) => {
                let wish = Wish::AddsARing {
                    label: wished,
                    is_usual,
                };

                Ok((paths::nowhere(), self.0.puts_off(&asker, wish)))
            }

            Err(refusal) => Err(refusal.into()),
        }
    }

    async fn search_items(
        &self,
        attributes: Attributes,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
        if self.0.looks(|safe| safe.is_unreadable()) {
            return Err(Refusal::Unreadable.into());
        }

        let [open, locked] = self
            .0
            .searched(&attributes, &asker(&self.0, &header, bus).await);

        Ok((open, locked))
    }

    async fn unlock(
        &self,
        objects: Vec<OwnedObjectPath>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(Vec<OwnedObjectPath>, OwnedObjectPath)> {
        let asker = asker(&self.0, &header, bus).await;
        let (open, locked): (Vec<_>, Vec<_>) = objects
            .into_iter()
            .filter(|path| is_known(&self.0, path.as_str()))
            .partition(|path| !is_locked(&self.0, path.as_str(), &asker));

        let prompt = if locked.is_empty() {
            paths::nowhere()
        } else {
            self.0.puts_off(&asker, Wish::Unlocks(locked))
        };

        Ok((open, prompt))
    }

    async fn lock(
        &self,
        objects: Vec<OwnedObjectPath>,
    ) -> Result<(Vec<OwnedObjectPath>, OwnedObjectPath)> {
        let locks_all = objects.iter().any(|path| {
            ring_of(&self.0, path.as_str()).is_some_and(|ring| {
                self.0
                    .looks(|safe| ring != vde_vault::PASSING && safe.is_open())
            })
        });

        if locks_all {
            self.0.does(|safe| safe.closes()).await?;
        }

        Ok((objects, paths::nowhere()))
    }

    async fn get_secrets(
        &self,
        items: Vec<OwnedObjectPath>,
        session: OwnedObjectPath,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<HashMap<OwnedObjectPath, Sent>> {
        let asker = asker(&self.0, &header, bus).await;
        let mut sent = HashMap::new();

        for path in items {
            match read(&self.0, path.as_str(), &session, &asker).await {
                Ok(secret) => {
                    sent.insert(path, secret);
                }

                Err(Refused::IsLocked(_) | Refused::NoSuchObject(_)) => {}
                Err(refused) => return Err(refused),
            }
        }

        Ok(sent)
    }

    fn read_alias(&self, name: String) -> OwnedObjectPath {
        aliased(&self.0, &name).map_or_else(paths::nowhere, |ring| paths::of_a_ring(&ring))
    }

    async fn set_alias(
        &self,
        name: String,
        collection: OwnedObjectPath,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<()> {
        let ring = paths::ring_at(collection.as_str())
            .filter(|ring| name == USUAL_ALIAS && *ring != vde_vault::PASSING)
            .map(str::to_owned);
        let Some(ring) = ring else {
            return Err(Refused::ZBus(zbus::Error::FDO(Box::new(
                fdo::Error::NotSupported(format!("{name} always means the same")),
            ))));
        };

        if self.0.looks(|safe| safe.usual() == Some(ring.as_str())) {
            return Ok(());
        }

        let asker = asker(&self.0, &header, bus).await;

        let asked = Asked::default();
        let is_let = self
            .0
            .is_let_reshape(&asker, &ring, Deed::BecomesTheUsual, &asked);

        while_it_waits(is_let, &asked, &asker, bus).await?;

        Ok(self.0.does(move |safe| safe.makes_usual(&ring)).await?)
    }

    #[zbus(property)]
    fn collections(&self) -> Vec<OwnedObjectPath> {
        rings(&self.0)
    }

    #[zbus(signal)]
    async fn collection_created(
        emitter: &SignalEmitter<'_>,
        collection: OwnedObjectPath,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn collection_deleted(
        emitter: &SignalEmitter<'_>,
        collection: OwnedObjectPath,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn collection_changed(
        emitter: &SignalEmitter<'_>,
        collection: OwnedObjectPath,
    ) -> zbus::Result<()>;
}

#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    async fn delete(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<OwnedObjectPath> {
        let ring = self.ring(path_of(&header))?;

        if ring == vde_vault::PASSING {
            return Err(Refused::ZBus(zbus::Error::FDO(Box::new(
                fdo::Error::NotSupported("this one goes when the person logs out".to_owned()),
            ))));
        }

        let asker = asker(&self.0, &header, bus).await;

        Ok(self.0.puts_off(&asker, Wish::RemovesTheRing(ring)))
    }

    async fn search_items(
        &self,
        attributes: Attributes,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<Vec<OwnedObjectPath>> {
        let ring = self.ring(path_of(&header))?;

        if self.0.looks(|safe| safe.is_unreadable()) {
            return Err(Refusal::Unreadable.into());
        }

        let asker = asker(&self.0, &header, bus).await;
        let mut found = self.0.looks(|safe| safe.with_all(&attributes));

        found.retain(|place| place.ring == ring);

        Ok(self.0.shown_to(&asker, found))
    }

    async fn create_item(
        &self,
        properties: Properties,
        secret: Sent,
        replace: bool,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(OwnedObjectPath, OwnedObjectPath)> {
        const SCHEMA: &str = "xdg:schema";

        let ring = self.ring(path_of(&header))?;
        let asker = asker(&self.0, &header, bus).await;
        let attributes: Attributes = said(&properties, ITEM, "Attributes").unwrap_or_default();
        let (session, begins, sent, content) = secret;

        let item = Kept {
            label: said(&properties, ITEM, "Label").unwrap_or_default(),
            schema: attributes
                .get(SCHEMA)
                .cloned()
                .or_else(|| said(&properties, ITEM, "Type"))
                .unwrap_or_default(),
            value: received(&self.0, session.as_str(), &begins, sent, &asker)?,
            by: asker.program.clone(),
            attributes,
            content,
            ..Kept::default()
        };
        let kept = {
            let (ring, item, asker) = (ring.clone(), item.clone(), asker.clone());

            self.0
                .does(move |safe| safe.keeps(&ring, item, replace, &asker))
                .await
        };

        match kept {
            Ok(place) => Ok((paths::of(&place), paths::nowhere())),

            Err(Refusal::Closed | Refusal::MustAsk) => {
                let wish = Wish::Keeps {
                    ring,
                    item: Box::new(item),
                    replaces: replace,
                };

                Ok((paths::nowhere(), self.0.puts_off(&asker, wish)))
            }

            Err(refusal) => Err(refusal.into()),
        }
    }

    #[zbus(property)]
    async fn items(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<Vec<OwnedObjectPath>> {
        let ring = self.ring(at.path().as_str())?;

        let Some(header) = header else {
            return Ok(Vec::new());
        };
        let asker = asker(&self.0, &header, bus).await;
        let within = self.0.looks(|safe| safe.within(&ring));

        Ok(self.0.shown_to(&asker, within))
    }

    #[zbus(property)]
    fn label(&self, #[zbus(signal_emitter)] at: SignalEmitter<'_>) -> fdo::Result<String> {
        let ring = self.ring(at.path().as_str())?;

        Ok(self.0.looks(|safe| {
            safe.ring(&ring)
                .ok()
                .map(|known| known.label.clone())
                .filter(|label| !label.is_empty())
                .unwrap_or(ring)
        }))
    }

    #[zbus(property)]
    async fn set_label(
        &self,
        label: String,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let ring = self.ring(at.path().as_str())?;
        let Some(header) = header else {
            return Err(fdo::Error::AccessDenied("nobody asks for it".to_owned()));
        };
        let asker = asker(&self.0, &header, bus).await;

        let asked = Asked::default();
        let is_let = self
            .0
            .is_let_reshape(&asker, &ring, Deed::Renames(label.clone()), &asked);

        while_it_waits(is_let, &asked, &asker, bus)
            .await
            .map_err(Refused::from)?;

        self.0
            .does(move |safe| safe.names_the_ring(&ring, &label))
            .await
            .map_err(|refusal| Refused::from(refusal).into())
    }

    #[zbus(property)]
    fn locked(&self, #[zbus(signal_emitter)] at: SignalEmitter<'_>) -> fdo::Result<bool> {
        let ring = self.ring(at.path().as_str())?;

        Ok(self.0.looks(|safe| safe.is_ring_closed(&ring)))
    }

    #[zbus(property)]
    fn created(&self, #[zbus(signal_emitter)] at: SignalEmitter<'_>) -> fdo::Result<u64> {
        let ring = self.ring(at.path().as_str())?;

        Ok(self
            .0
            .looks(|safe| safe.ring(&ring).map_or(0, |ring| ring.made)))
    }

    #[zbus(property)]
    fn modified(&self, #[zbus(signal_emitter)] at: SignalEmitter<'_>) -> fdo::Result<u64> {
        let ring = self.ring(at.path().as_str())?;

        Ok(self
            .0
            .looks(|safe| safe.ring(&ring).map_or(0, |ring| ring.changed)))
    }

    #[zbus(signal)]
    async fn item_created(emitter: &SignalEmitter<'_>, item: OwnedObjectPath) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn item_deleted(emitter: &SignalEmitter<'_>, item: OwnedObjectPath) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn item_changed(emitter: &SignalEmitter<'_>, item: OwnedObjectPath) -> zbus::Result<()>;
}

impl Collection {
    fn ring(&self, path: &str) -> Result<String> {
        ring_of(&self.0, path)
            .filter(|_| paths::place_at(path).is_none())
            .ok_or_else(|| Refused::nothing_at(path))
    }
}

#[interface(name = "org.freedesktop.Secret.Item")]
impl Item {
    async fn delete(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<OwnedObjectPath> {
        let place = self.place(path_of(&header))?;
        let asker = asker(&self.0, &header, bus).await;

        let may = self
            .0
            .looks(|safe| safe.may_do(&place, Doing::Deletes, &asker));

        match may {
            Ok(()) => {
                self.0.does(move |safe| safe.forgets(&place)).await?;
                Ok(paths::nowhere())
            }

            Err(Refusal::Closed | Refusal::MustAsk) => {
                Ok(self.0.puts_off(&asker, Wish::Forgets(place)))
            }

            Err(refusal) => Err(refusal.into()),
        }
    }

    async fn get_secret(
        &self,
        session: OwnedObjectPath,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(Sent,)> {
        let asker = asker(&self.0, &header, bus).await;

        Ok((read(&self.0, path_of(&header), &session, &asker).await?,))
    }

    async fn set_secret(
        &self,
        secret: Sent,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<()> {
        let place = self.place(path_of(&header))?;
        let asker = asker(&self.0, &header, bus).await;
        let (session, begins, sent, content) = secret;

        let value = received(&self.0, session.as_str(), &begins, sent, &asker)?;

        let asked = Asked::default();
        let is_let = self.0.is_let_do(&asker, &place, Doing::Changes, &asked);

        while_it_waits(is_let, &asked, &asker, bus).await?;

        self.0
            .does(move |safe| {
                safe.changes(&place, |item| {
                    item.value = value;
                    item.content = content;
                })
            })
            .await?;
        Ok(())
    }

    #[zbus(property)]
    async fn locked(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<bool> {
        let place = self.place(at.path().as_str())?;

        let Some(header) = header else {
            return Ok(self.0.looks(|safe| safe.is_ring_closed(&place.ring)));
        };
        let asker = asker(&self.0, &header, bus).await;

        Ok(self.0.looks(|safe| safe.may(&place, &asker).is_err()))
    }

    #[zbus(property(emits_changed_signal = "false"))]
    async fn attributes(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<Attributes> {
        self.told(&at, header, bus, |item| item.attributes.clone())
            .await
    }

    #[zbus(property)]
    async fn set_attributes(
        &self,
        attributes: Attributes,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.changes(&at, header, bus, |item| item.attributes = attributes)
            .await
    }

    #[zbus(property(emits_changed_signal = "false"))]
    async fn label(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<String> {
        self.told(&at, header, bus, |item| item.label.clone()).await
    }

    #[zbus(property)]
    async fn set_label(
        &self,
        label: String,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.changes(&at, header, bus, |item| item.label = label)
            .await
    }

    #[zbus(property, name = "Type")]
    async fn schema(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<String> {
        self.told(&at, header, bus, |item| item.schema.clone())
            .await
    }

    #[zbus(property)]
    async fn created(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<u64> {
        self.told(&at, header, bus, |item| item.made).await
    }

    #[zbus(property)]
    async fn modified(
        &self,
        #[zbus(header)] header: Option<Header<'_>>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] at: SignalEmitter<'_>,
    ) -> fdo::Result<u64> {
        self.told(&at, header, bus, |item| item.changed).await
    }
}

impl Item {
    fn place(&self, path: &str) -> Result<Place> {
        paths::place_at(path)
            .filter(|place| self.0.looks(|safe| safe.knows(place)))
            .ok_or_else(|| Refused::nothing_at(path))
    }

    async fn told<T: Default>(
        &self,
        at: &SignalEmitter<'_>,
        header: Option<Header<'_>>,
        bus: &Connection,
        of: impl FnOnce(&Kept) -> T,
    ) -> fdo::Result<T> {
        let place = self.place(at.path().as_str())?;

        let Some(header) = header else {
            return Ok(T::default());
        };
        let asker = asker(&self.0, &header, bus).await;

        Ok(self.0.looks(|safe| {
            safe.item(&place)
                .ok()
                .filter(|_| safe.may(&place, &asker).is_ok())
                .map(of)
                .unwrap_or_default()
        }))
    }

    async fn changes(
        &self,
        at: &SignalEmitter<'_>,
        header: Option<Header<'_>>,
        bus: &Connection,
        change: impl FnOnce(&mut Kept) + Send + 'static,
    ) -> fdo::Result<()> {
        let place = self.place(at.path().as_str())?;
        let name = header.as_ref().and_then(Header::sender);
        let asker = self.0.who(name.map(|name| name.as_str()), bus).await;

        let asked = Asked::default();
        let is_let = self.0.is_let_do(&asker, &place, Doing::Changes, &asked);

        while_it_waits(is_let, &asked, &asker, bus)
            .await
            .map_err(Refused::from)?;

        self.0
            .does(move |safe| safe.changes(&place, change))
            .await
            .map_err(|refusal: Refusal| Refused::from(refusal).into())
    }
}

#[interface(name = "org.freedesktop.Secret.Session")]
impl Session {
    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) {
        let asker = asker(&self.0, &header, bus).await;

        self.0.ends_the_session(path_of(&header), &asker);
    }
}

#[interface(name = "org.freedesktop.Secret.Prompt")]
impl Prompt {
    async fn prompt(
        &self,
        _window_id: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<()> {
        let asker = asker(&self.0, &header, bus).await;
        let path = path_of(&header).to_owned();

        let (number, wish) = self.0.takes_up(&path, &asker)?;
        let (host, bus) = (Arc::clone(&self.0), bus.clone());

        smol::spawn(async move {
            let nothing = wish.comes_to_nothing_as();
            let done = host.fulfils(number, &asker, wish).await;
            let is_dismissed = done.is_none();

            let result = done.map_or(nothing, Variant::from);
            let told = answers(&host, &bus, &path, &asker, is_dismissed, result).await;

            if let Err(error) = told {
                eprintln!("vde-secrets: {} was not answered: {error}", asker.program);
            }
        })
        .detach();
        Ok(())
    }

    async fn dismiss(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<()> {
        let asker = asker(&self.0, &header, bus).await;
        let path = path_of(&header);

        if let Some(wish) = self.0.dismisses(path, &asker)? {
            let nothing = wish.comes_to_nothing_as();

            answers(&self.0, bus, path, &asker, true, nothing).await?;
        }

        Ok(())
    }

    #[zbus(signal)]
    async fn completed(
        emitter: &SignalEmitter<'_>,
        dismissed: bool,
        result: Variant<'_>,
    ) -> zbus::Result<()>;
}

async fn while_it_waits(
    is_let: impl Future<Output = Result<(), Refusal>>,
    asked: &Asked,
    asker: &Asker,
    bus: &Connection,
) -> Result<(), Refusal> {
    let is_gone = async {
        if askers::is_gone(&asker.name, bus).await.is_ok() {
            asked.stop();
        }

        std::future::pending().await
    };

    smol::future::or(is_let, is_gone).await
}

async fn answers(
    host: &Host,
    bus: &Connection,
    prompt: &str,
    asker: &Asker,
    is_dismissed: bool,
    result: Variant<'_>,
) -> zbus::Result<()> {
    if let Variant::Array(unlocked) = &result {
        for path in unlocked.iter() {
            let Variant::ObjectPath(path) = path else {
                continue;
            };

            let read = paths::place_at(path.as_str()).and_then(|place| {
                host.looks(|safe| {
                    safe.may(&place, asker).ok()?;
                    safe.item(&place).ok().cloned()
                })
            });

            if let Some(item) = read {
                let emitter = emitter_to(bus, path.as_str().to_owned(), asker)?;
                let attributes: HashMap<String, String> = item.attributes.into_iter().collect();
                let now = [
                    ("Locked", Variant::from(false)),
                    ("Label", Variant::from(item.label)),
                    ("Attributes", Variant::from(attributes)),
                ];

                changed(&emitter, ITEM, now).await?;
            }
        }
    }

    Prompt::completed(
        &emitter_to(bus, prompt.to_owned(), asker)?,
        is_dismissed,
        result,
    )
    .await
}

fn emitter_to(
    bus: &Connection,
    path: String,
    asker: &Asker,
) -> zbus::Result<SignalEmitter<'static>> {
    let emitter = SignalEmitter::new(bus, ObjectPath::try_from(path)?)?.into_owned();

    Ok(if asker.name.starts_with(':') {
        emitter.set_destination(asker.name.clone().try_into()?)
    } else {
        emitter
    })
}

async fn changed<const MANY: usize>(
    emitter: &SignalEmitter<'_>,
    interface: &str,
    now: [(&str, Variant<'_>); MANY],
) -> zbus::Result<()> {
    emitter
        .emit(
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(interface, HashMap::from(now), Vec::<&str>::new()),
        )
        .await
}

async fn tells(host: &Host, bus: &Connection, news: News) -> zbus::Result<()> {
    let at = |path: OwnedObjectPath| SignalEmitter::new(bus, path);
    let of_the_service = SignalEmitter::new(bus, SERVICE)?;
    let within = |ring: &str| {
        host.looks(|safe| {
            safe.within(ring)
                .iter()
                .map(paths::of)
                .collect::<Vec<OwnedObjectPath>>()
        })
    };

    match news {
        News::Came(place) => {
            let ring = at(paths::of_a_ring(&place.ring))?;

            changed(
                &ring,
                COLLECTION,
                [("Items", Variant::from(within(&place.ring)))],
            )
            .await?;
            Collection::item_created(&ring, paths::of(&place)).await
        }

        News::Changed(place) => {
            let told = host.looks(|safe| {
                safe.item(&place)
                    .map(|item| (item.label.clone(), item.changed, item.attributes.clone()))
                    .ok()
            });

            if let Some((label, modified, attributes)) = told {
                let attributes: HashMap<String, String> = attributes.into_iter().collect();

                for asker in host.who_may_read(&place) {
                    let to_them = emitter_to(bus, paths::of(&place).to_string(), &asker)?;
                    let now = [
                        ("Label", Variant::from(label.clone())),
                        ("Modified", Variant::from(modified)),
                        ("Attributes", Variant::from(attributes.clone())),
                    ];

                    changed(&to_them, ITEM, now).await?;
                }
            }

            Collection::item_changed(&at(paths::of_a_ring(&place.ring))?, paths::of(&place)).await
        }

        News::Went(place) => {
            let ring = at(paths::of_a_ring(&place.ring))?;

            changed(
                &ring,
                COLLECTION,
                [("Items", Variant::from(within(&place.ring)))],
            )
            .await?;
            Collection::item_deleted(&ring, paths::of(&place)).await
        }

        News::RingCame(ring) => {
            changed(
                &of_the_service,
                "org.freedesktop.Secret.Service",
                [("Collections", Variant::from(rings(host)))],
            )
            .await?;
            Service::collection_created(&of_the_service, paths::of_a_ring(&ring)).await
        }

        News::RingWent(ring) => {
            changed(
                &of_the_service,
                "org.freedesktop.Secret.Service",
                [("Collections", Variant::from(rings(host)))],
            )
            .await?;
            Service::collection_deleted(&of_the_service, paths::of_a_ring(&ring)).await
        }

        News::RingChanged(ring) => {
            Service::collection_changed(&of_the_service, paths::of_a_ring(&ring)).await
        }

        News::Opened | News::Closed => {
            for ring in host.looks(|safe| safe.rings()) {
                let is_closed = host.looks(|safe| safe.is_ring_closed(&ring));
                let path = paths::of_a_ring(&ring);

                changed(
                    &at(path.clone())?,
                    COLLECTION,
                    [("Locked", Variant::from(is_closed))],
                )
                .await?;
                Service::collection_changed(&of_the_service, path).await?;
            }

            Ok(())
        }

        News::Heed(heed) => {
            telling::in_the_background(bus, telling::of_the_file(heed));
            Ok(())
        }

        News::Else => Ok(()),
    }
}

fn is_known(host: &Host, path: &str) -> bool {
    match paths::place_at(path) {
        Some(place) => host.looks(|safe| safe.knows(&place)),
        None => ring_of(host, path).is_some(),
    }
}

fn is_locked(host: &Host, path: &str, asker: &Asker) -> bool {
    match paths::place_at(path) {
        Some(place) => host.looks(|safe| safe.may(&place, asker).is_err()),

        None => {
            ring_of(host, path).is_none_or(|ring| host.looks(|safe| safe.is_ring_closed(&ring)))
        }
    }
}

fn ring_of(host: &Host, path: &str) -> Option<String> {
    let ring = paths::ring_at(path)
        .map(str::to_owned)
        .or_else(|| aliased(host, paths::alias_at(path)?))?;

    host.looks(|safe| safe.has_the_ring(&ring)).then_some(ring)
}

fn aliased(host: &Host, alias: &str) -> Option<String> {
    host.looks(|safe| match alias {
        USUAL_ALIAS => safe.usual().map(str::to_owned),

        other => safe.has_the_ring(other).then(|| other.to_owned()),
    })
}

fn rings(host: &Host) -> Vec<OwnedObjectPath> {
    host.looks(|safe| {
        safe.rings()
            .iter()
            .map(|ring| paths::of_a_ring(ring))
            .collect()
    })
}

fn path_of<'a>(header: &'a Header<'_>) -> &'a str {
    header.path().map_or("", |path| path.as_str())
}

async fn asker(host: &Arc<Host>, header: &Header<'_>, bus: &Connection) -> Asker {
    let name = header.sender().map(ToString::to_string);

    host.who(name.as_deref(), bus).await
}

fn said<T: TryFrom<OwnedVariant>>(
    properties: &Properties,
    interface: &str,
    name: &str,
) -> Option<T> {
    properties
        .get(&format!("{interface}.{name}"))?
        .try_clone()
        .ok()?
        .try_into()
        .ok()
}

fn received(
    host: &Host,
    session: &str,
    begins: &[u8],
    sent: Vec<u8>,
    asker: &Asker,
) -> Result<vde_vault::Bytes> {
    let sent = Zeroizing::new(sent);

    host.line_of(session, asker)?
        .receives(begins, &sent)
        .ok_or_else(|| {
            Refused::ZBus(zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs(
                "the secret is not sealed for this session".to_owned(),
            ))))
        })
}

async fn read(host: &Host, path: &str, session: &OwnedObjectPath, asker: &Asker) -> Result<Sent> {
    let line = host.line_of(session.as_str(), asker)?;
    let place = paths::place_at(path).ok_or_else(|| Refused::nothing_at(path))?;
    let (value, content) = host.looks_and_marks(&place, asker)?;

    let (begins, sent) = line.sends(&value).map_err(Refusal::from)?;

    Ok((session.clone(), begins, sent, content))
}

pub async fn offered(
    bus: Builder<'_>,
    host: Arc<Host>,
    news: Receiver<News>,
) -> Result<Connection, Error> {
    let not_offered = |source| Error::NotOffered {
        source: Box::new(source),
    };
    let bus = bus
        .serve_at(SERVICE, Service(Arc::clone(&host)))
        .serve_at(portal::PLACE, Portal(Arc::clone(&host)))
        .build()
        .await
        .map_err(not_offered)?;
    let server = bus.object_server();

    for place in [COLLECTIONS, ALIASES] {
        server
            .at_fallback(place, Collection(Arc::clone(&host)))
            .await
            .map_err(not_offered)?;
    }

    server
        .at_fallback(COLLECTIONS, Item(Arc::clone(&host)))
        .await
        .map_err(not_offered)?;
    server
        .at_fallback(SESSIONS, Session(Arc::clone(&host)))
        .await
        .map_err(not_offered)?;
    server
        .at_fallback(PROMPTS, Prompt(Arc::clone(&host)))
        .await
        .map_err(not_offered)?;

    let teller = bus.clone();

    smol::spawn(async move {
        while let Ok(news) = news.recv().await {
            if let Err(error) = tells(&host, &teller, news).await {
                eprintln!("vde-secrets: nobody was told of a change: {error}");
            }
        }
    })
    .detach();

    Ok(bus)
}

pub async fn takes_its_names(bus: &Connection, safe: &Arc<Mutex<Safe>>) {
    for name in [NAME, portal::NAME] {
        let taken = bus
            .request_name_with_flags(name, RequestNameFlags::REPLACE_EXISTING)
            .await;

        match taken {
            Ok(fdo::RequestNameReply::InQueue) => {
                eprintln!("vde-secrets: {name} is answered by another until that one leaves");

                if name == NAME {
                    notice::of_another(bus.clone(), NAME);
                    telling::of_who_answers_for(name, bus, Arc::clone(safe));
                }
            }

            Ok(_) => {}
            Err(error) => eprintln!("vde-secrets: {name} cannot be answered: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        env, fs,
        future::poll_fn,
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        path::PathBuf,
        pin::Pin,
        process::{self, Child, Command, Stdio},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
            mpsc,
        },
        time::Duration,
    };

    use futures_core::Stream;
    use parking_lot::Mutex;
    use vde_core::Secret;
    use vde_shares::{Keyring, KeyringError, KeyringLine, Login, Place, knocked};
    use vde_vault::{Bytes, Item as Kept, Rule, USUAL};
    use vde_work::{Asked, Doing, Given};
    use zbus::{
        Connection, Guid, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
        block_on, connection::Builder, fdo::RequestNameFlags, interface, message::Type,
    };

    use super::{COLLECTION, ITEM, NAME, Sent, offered, takes_its_names};
    use crate::{
        error::NotAsked,
        host::{Asks, Host, Reshaping, Wants},
        paths::SERVICE,
        portal,
        safe::{Deed, Safe},
    };

    struct Opens(Arc<Mutex<Safe>>);

    impl Asks for Opens {
        fn to_open(&self, _: &str, _: &Asked) -> Result<(), NotAsked> {
            let mut safe = self.0.lock();

            let recipe = safe.stands().recipe;
            let key = recipe.makes(&Secret::of("open")).unwrap();

            safe.opens(recipe, &key, true).unwrap();
            Ok(())
        }

        fn for_leave(&self, _: &Wants, _: &Asked) -> Result<Option<Given>, NotAsked> {
            Ok(None)
        }

        fn to_reshape(&self, _: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            Ok(false)
        }
    }

    #[derive(Default)]
    struct Answering {
        says_yes: AtomicBool,
        asked: Mutex<Vec<Reshaping>>,
    }

    impl Asks for Arc<Answering> {
        fn to_open(&self, _: &str, _: &Asked) -> Result<(), NotAsked> {
            Ok(())
        }

        fn for_leave(&self, _: &Wants, _: &Asked) -> Result<Option<Given>, NotAsked> {
            Ok(None)
        }

        fn to_reshape(&self, wants: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            self.asked.lock().push(wants.clone());
            Ok(self.says_yes.load(Ordering::Relaxed))
        }
    }

    async fn asked<T>(bus: &Connection, path: &str, method: &str, told: T) -> zbus::Message
    where
        T: serde::Serialize + zbus::DynamicType,
    {
        let (interface, method) = method.rsplit_once('.').unwrap();

        bus.call_method(
            None::<&str>,
            path,
            Some(format!("org.freedesktop.Secret.{interface}").as_str()),
            method,
            &told,
        )
        .await
        .unwrap()
    }

    #[test]
    fn a_program_keeps_a_secret_through_a_question_and_reads_it_again() {
        let folder = env::temp_dir().join(format!("vde-secrets-bus-{}", process::id()));
        let safe = Arc::new(Mutex::new(Safe::at(folder.join("secrets")).unwrap()));
        let news = safe.lock().listens();
        let host = Arc::new(Host::new(Arc::clone(&safe), Arc::new(Opens(safe))));
        let (ours, theirs) = UnixStream::pair().unwrap();

        block_on(async {
            let guid = Guid::generate();
            let served = Builder::unix_stream(ours).server(guid).p2p();
            let (served, bus) = smol::future::zip(
                offered(served, host, news),
                Builder::unix_stream(theirs).p2p().build(),
            )
            .await;

            let (_served, bus) = (served.unwrap(), bus.unwrap());

            let begun = asked(
                &bus,
                SERVICE,
                "Service.OpenSession",
                ("plain", Variant::from("")),
            )
            .await;
            let (_, session): (OwnedVariant, OwnedObjectPath) = begun.body().deserialize().unwrap();
            let usual = format!("{SERVICE}/aliases/default");
            let attributes = HashMap::from([("user", "ada")]);
            let properties = HashMap::from([
                (
                    "org.freedesktop.Secret.Item.Label",
                    Variant::from("A token"),
                ),
                (
                    "org.freedesktop.Secret.Item.Attributes",
                    Variant::from(attributes.clone()),
                ),
            ]);
            let secret: Sent = (
                session.clone(),
                Vec::new(),
                b"hunter2".to_vec(),
                "text/plain".to_owned(),
            );

            let made = asked(
                &bus,
                &usual,
                "Collection.CreateItem",
                (properties, secret, true),
            )
            .await;
            let (item, prompt): (OwnedObjectPath, OwnedObjectPath) =
                made.body().deserialize().unwrap();

            assert_eq!(item.as_str(), "/");

            asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;

            let found = loop {
                let found = asked(&bus, SERVICE, "Service.SearchItems", (&attributes,)).await;
                let (open, _): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
                    found.body().deserialize().unwrap();

                if let Some(found) = open.into_iter().next() {
                    break found;
                }
            };
            let read = asked(&bus, found.as_str(), "Item.GetSecret", (&session,)).await;
            let (_, _, value, _): Sent = read.body().deserialize::<(Sent,)>().unwrap().0;

            assert_eq!(value, b"hunter2");
        });

        fs::remove_dir_all(folder).unwrap();
    }

    struct Refuses;

    impl Asks for Refuses {
        fn to_open(&self, _: &str, _: &Asked) -> Result<(), NotAsked> {
            Ok(())
        }

        fn for_leave(&self, _: &Wants, _: &Asked) -> Result<Option<Given>, NotAsked> {
            Ok(None)
        }

        fn to_reshape(&self, _: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            Ok(false)
        }
    }

    struct TakenBack(Arc<AtomicUsize>);

    impl Asks for TakenBack {
        fn to_open(&self, _: &str, _: &Asked) -> Result<(), NotAsked> {
            Ok(())
        }

        fn for_leave(&self, _: &Wants, asked: &Asked) -> Result<Option<Given>, NotAsked> {
            self.0.fetch_add(1, Ordering::Relaxed);
            asked.stop();
            Ok(None)
        }

        fn to_reshape(&self, _: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            Ok(false)
        }
    }

    struct Served {
        keyring: Keyring,
        safe: Arc<Mutex<Safe>>,
        folder: PathBuf,
        _service: Connection,
    }

    impl Served {
        fn new(name: &str, asks: impl FnOnce(Arc<Mutex<Safe>>) -> Arc<dyn Asks>) -> Self {
            let folder = env::temp_dir().join(format!("vde-secrets-{name}-{}", process::id()));
            let safe = Arc::new(Mutex::new(Safe::at(folder.join("secrets")).unwrap()));
            let news = safe.lock().listens();
            let host = Arc::new(Host::new(Arc::clone(&safe), asks(Arc::clone(&safe))));
            let (ours, theirs) = UnixStream::pair().unwrap();

            let (service, bus) = block_on(smol::future::zip(
                offered(
                    Builder::unix_stream(ours).server(Guid::generate()).p2p(),
                    host,
                    news,
                ),
                Builder::unix_stream(theirs).p2p().build(),
            ));

            Self {
                keyring: Keyring::over(bus.unwrap()).unwrap(),
                safe,
                folder,
                _service: service.unwrap(),
            }
        }

        fn opening(name: &str) -> Self {
            Self::new(name, |safe| Arc::new(Opens(safe)))
        }
    }

    impl Drop for Served {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn share(share: Option<&str>) -> Place {
        Place {
            host: "Nas.local".to_owned(),
            share: share.map(str::to_owned),
            person: None,
        }
    }

    fn login(name: &str, password: &str) -> Login {
        Login {
            name: name.to_owned(),
            password: Secret::of(password),
        }
    }

    fn kept(served: &Served, place: &Place) -> Option<Login> {
        served
            .keyring
            .remembered(place)
            .unwrap()
            .map(|remembered| remembered.login)
    }

    fn door(right: &'static str) -> impl FnMut(&Login) -> Result<(), vde_shares::Error> {
        move |login| {
            (login.password.reveal() == right)
                .then_some(())
                .ok_or(vde_shares::Error::WantsALogin {
                    host: "nas.local".to_owned(),
                    is_wrong: true,
                })
        }
    }

    #[test]
    fn a_password_of_a_share_is_kept_read_again_and_replaced() {
        let served = Served::opening("share-kept");
        let music = share(Some("Music"));

        assert_eq!(kept(&served, &music), None);

        served
            .keyring
            .remember(&music, &login("WORK\\ada", "first ö"))
            .unwrap();

        assert_eq!(kept(&served, &music), Some(login("WORK\\ada", "first ö")));
        assert_eq!(
            kept(&served, &share(Some("MUSIC"))),
            Some(login("WORK\\ada", "first ö"))
        );
        assert_eq!(
            kept(&served, &share(Some("Films"))),
            Some(login("WORK\\ada", "first ö"))
        );
        assert_eq!(
            kept(&served, &share(None)),
            Some(login("WORK\\ada", "first ö"))
        );

        served
            .keyring
            .remember(&share(Some("Films")), &login("bea", "films"))
            .unwrap();
        served
            .keyring
            .remember(&music, &login("cleo", "second"))
            .unwrap();

        assert_eq!(kept(&served, &music), Some(login("cleo", "second")));
        assert_eq!(
            kept(&served, &share(Some("films"))),
            Some(login("bea", "films"))
        );
        assert_eq!(served.safe.lock().listed().unwrap().rings[0].items.len(), 2);
        assert_eq!(
            kept(
                &served,
                &Place {
                    person: Some("bea".to_owned()),
                    ..music.clone()
                }
            ),
            Some(login("bea", "films"))
        );
        assert_eq!(
            kept(
                &served,
                &Place {
                    host: "other.local".to_owned(),
                    ..music
                }
            ),
            None
        );
    }

    #[test]
    fn a_locked_keyring_is_opened_to_read_what_it_keeps() {
        let served = Served::opening("share-locked");
        let music = share(Some("Music"));

        served
            .keyring
            .remember(&music, &login("ada", "hunter2"))
            .unwrap();
        served.safe.lock().closes().unwrap();

        assert_eq!(kept(&served, &music), Some(login("ada", "hunter2")));
        assert!(served.safe.lock().is_open());
    }

    #[test]
    fn a_keyring_that_stays_closed_keeps_nothing() {
        let served = Served::new("share-refused", |_| Arc::new(Refuses));
        let refused = served
            .keyring
            .remember(&share(None), &login("ada", "hunter2"));

        assert!(
            matches!(refused, Err(KeyringError::Dismissed)),
            "{refused:?}"
        );
    }

    #[test]
    fn the_kept_password_is_tried_only_where_a_guest_is_refused_and_forgotten_once_wrong() {
        let served = Served::opening("share-knocked");
        let music = share(Some("Music"));
        let guest = Login::of_a_guest();
        let Served { keyring, .. } = &served;
        let over = || Keyring::over(keyring.bus().clone());

        keyring.remember(&music, &login("ada", "right")).unwrap();

        let open_to_all = knocked(&music, &guest, false, over, |_| Ok(()));
        let typed = knocked(&music, &login("ada", "typo"), true, over, door("right"));

        assert_eq!(open_to_all.remembered, None);
        assert_eq!(typed.remembered, None);
        assert!(typed.answer.is_err());

        let let_in = knocked(&music, &guest, false, over, door("right"));

        assert_eq!(let_in.remembered, Some(login("ada", "right")));
        assert!(let_in.answer.is_ok() && !let_in.was_wrong);

        let not_for_them = knocked(&music, &guest, false, over, |_| {
            Err::<(), _>(vde_shares::Error::WantsALogin {
                host: "nas.local".to_owned(),
                is_wrong: false,
            })
        });

        assert!(!not_for_them.was_wrong);
        assert!(kept(&served, &music).is_some());

        let changed = knocked(&music, &guest, false, over, door("newer"));

        assert!(changed.was_wrong);
        assert!(changed.answer.is_err());
        assert_eq!(kept(&served, &music), None);
    }

    type Found = (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>);

    struct Bus {
        daemon: Child,
        address: String,
        folder: PathBuf,
    }

    impl Bus {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-{name}-{}", process::id()));
            let socket = folder.join("bus");
            let rules = folder.join("bus.conf");

            fs::create_dir_all(&folder).unwrap();
            fs::write(
                &rules,
                format!(
                    "<busconfig><type>session</type><listen>unix:path={}</listen>\
                     <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                     <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                     </policy></busconfig>",
                    socket.display()
                ),
            )
            .unwrap();

            let mut daemon = Command::new("dbus-daemon")
                .arg("--nofork")
                .arg("--print-address")
                .arg(format!("--config-file={}", rules.display()))
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut address = String::new();

            BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();

            Self {
                daemon,
                address: address.trim().to_owned(),
                folder,
            }
        }

        fn joined(&self) -> Connection {
            block_on(Builder::address(self.address.as_str()).build()).unwrap()
        }

        fn served(&self) -> (Connection, Arc<Mutex<Safe>>) {
            let safe = Arc::new(Mutex::new(Safe::at(self.folder.join("secrets")).unwrap()));
            let news = safe.lock().listens();
            let host = Arc::new(Host::new(
                Arc::clone(&safe),
                Arc::new(Opens(Arc::clone(&safe))),
            ));

            let service = block_on(async {
                let service = offered(Builder::address(self.address.as_str()), host, news)
                    .await
                    .unwrap();

                takes_its_names(&service, &safe).await;
                service
            });

            (service, safe)
        }

        fn secret_tool(&self, words: &[&str], typed: &str) -> (bool, String) {
            let mut tool = Command::new("timeout")
                .args(["20", "secret-tool"])
                .args(words)
                .env_clear()
                .env("PATH", "/usr/bin")
                .env("LANG", "C.UTF-8")
                .env("HOME", &self.folder)
                .env("XDG_RUNTIME_DIR", &self.folder)
                .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();

            tool.stdin
                .take()
                .unwrap()
                .write_all(typed.as_bytes())
                .unwrap();

            let done = tool.wait_with_output().unwrap();

            assert_ne!(done.status.code(), Some(124), "{words:?} never ended");

            let said = [done.stdout, done.stderr].concat();

            (
                done.status.success(),
                String::from_utf8_lossy(&said).into_owned(),
            )
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn all_of(
        bus: &Connection,
        service: Option<&str>,
        path: &str,
        interface: &str,
    ) -> HashMap<String, OwnedVariant> {
        block_on(bus.call_method(
            service,
            path,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(interface,),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap()
    }

    fn entry(label: &str, user: &str, by: &str) -> Kept {
        Kept {
            label: label.to_owned(),
            attributes: [("user".to_owned(), user.to_owned())].into(),
            value: Bytes::of(b"hunter2"),
            by: by.to_owned(),
            ..Kept::default()
        }
    }

    fn opened(safe: &Mutex<Safe>) {
        let mut safe = safe.lock();

        let recipe = safe.stands().recipe;
        let key = recipe.makes(&Secret::of("open")).unwrap();

        safe.opens(recipe, &key, true).unwrap();
    }

    fn kept_by_git(safe: &Mutex<Safe>, label: &str, user: &str) -> crate::safe::Asker {
        let git = crate::safe::Asker {
            name: ":1.0".to_owned(),
            process: None,
            program: "/usr/bin/git".to_owned(),
            runtime: None,
            is_ours: false,
        };

        safe.lock()
            .keeps(USUAL, entry(label, user, &git.program), true, &git)
            .unwrap();
        git
    }

    async fn heard_until_quiet(heard: &mut MessageStream) -> Vec<zbus::Message> {
        const QUIET: Duration = Duration::from_millis(500);

        let mut all = Vec::new();

        loop {
            let next = smol::future::or(
                poll_fn(|context| Pin::new(&mut *heard).poll_next(context)),
                async {
                    smol::Timer::after(QUIET).await;
                    None
                },
            )
            .await;

            match next {
                Some(message) => all.push(message.unwrap()),
                None => return all,
            }
        }
    }

    fn says(message: &zbus::Message, word: &str) -> bool {
        message
            .data()
            .windows(word.len())
            .any(|bytes| bytes == word.as_bytes())
    }

    #[test]
    fn no_names_are_told_before_it_was_allowed_and_who_is_refused_finds_nothing() {
        let served = Served::opening("told-nothing");
        let bus = served.keyring.bus().clone();
        let usual = format!("{SERVICE}/collection/{USUAL}");
        let wanted = HashMap::from([("user", "ada")]);

        opened(&served.safe);
        kept_by_git(&served.safe, "Bank", "ada");

        let found = || -> (Found, Vec<OwnedObjectPath>, usize) {
            let of_all = block_on(asked(&bus, SERVICE, "Service.SearchItems", (&wanted,)));
            let within = block_on(asked(&bus, &usual, "Collection.SearchItems", (&wanted,)));
            let listed = all_of(&bus, None, &usual, COLLECTION)["Items"]
                .try_clone()
                .unwrap();

            (
                of_all.body().deserialize().unwrap(),
                within.body().deserialize().unwrap(),
                Vec::<OwnedObjectPath>::try_from(listed).unwrap().len(),
            )
        };
        let ((_, locked), within, listed) = found();

        assert_eq!((locked.len(), within.len(), listed), (1, 1, 1));

        let told = || {
            let told = all_of(&bus, None, locked[0].as_str(), ITEM);
            let text = |name: &str| String::try_from(told[name].try_clone().unwrap()).unwrap();
            let attributes = told["Attributes"].try_clone().unwrap();

            (
                text("Label"),
                HashMap::<String, String>::try_from(attributes)
                    .unwrap()
                    .len(),
            )
        };

        assert_eq!(told(), (String::new(), 0));

        served
            .safe
            .lock()
            .rules(|content| {
                content.is_ruled("next to us".to_owned(), Rule::Always);
            })
            .unwrap();

        assert_eq!(told(), ("Bank".to_owned(), 1));

        served
            .safe
            .lock()
            .rules(|content| {
                content.is_ruled("next to us".to_owned(), Rule::Never);
            })
            .unwrap();

        let ((open, still_locked), within, listed) = found();

        assert!(open.is_empty() && still_locked.is_empty() && within.is_empty());
        assert_eq!(listed, 0);
        assert_eq!(told(), (String::new(), 0));
    }

    #[test]
    fn a_no_ends_the_question_with_a_result_of_the_kind_that_was_waited_for() {
        let served = Served::new("said-no", |_| Arc::new(Refuses));
        let bus = served.keyring.bus().clone();

        opened(&served.safe);
        kept_by_git(&served.safe, "Bank", "ada");

        block_on(async {
            let item =
                OwnedObjectPath::try_from(format!("{SERVICE}/collection/{USUAL}/1")).unwrap();
            let asked_to_unlock = asked(&bus, SERVICE, "Service.Unlock", (vec![item],)).await;
            let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                asked_to_unlock.body().deserialize().unwrap();
            let mut heard = MessageStream::from(&bus);

            asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;

            let completed = heard_until_quiet(&mut heard)
                .await
                .into_iter()
                .find(|message| {
                    message
                        .header()
                        .member()
                        .is_some_and(|member| member == "Completed")
                })
                .unwrap();
            let (is_dismissed, result): (bool, OwnedVariant) =
                completed.body().deserialize().unwrap();

            assert!(is_dismissed);
            assert!(Vec::<OwnedObjectPath>::try_from(result).unwrap().is_empty());
        });
    }

    #[derive(Default)]
    struct Allows(Mutex<Vec<Doing>>);

    impl Asks for Arc<Allows> {
        fn to_open(&self, _: &str, _: &Asked) -> Result<(), NotAsked> {
            Ok(())
        }

        fn for_leave(&self, wants: &Wants, _: &Asked) -> Result<Option<Given>, NotAsked> {
            self.0.lock().push(wants.doing);
            Ok(Some(Given::Always))
        }

        fn to_reshape(&self, _: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            Ok(false)
        }
    }

    #[test]
    fn leave_to_read_is_none_to_change_or_delete_and_each_is_asked_for_by_its_name() {
        let allows = Arc::<Allows>::default();
        let asks = Arc::clone(&allows);
        let served = Served::new("doing", move |_| Arc::new(asks));
        let bus = served.keyring.bus().clone();
        let item = format!("{SERVICE}/collection/{USUAL}/1");

        opened(&served.safe);
        kept_by_git(&served.safe, "Bank", "ada");

        let answers = async |prompt: OwnedObjectPath| {
            let mut heard = MessageStream::from(&bus);

            asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;
            heard_until_quiet(&mut heard).await;
        };

        block_on(async {
            let at = OwnedObjectPath::try_from(item.as_str()).unwrap();
            let unlocked = asked(&bus, SERVICE, "Service.Unlock", (vec![at],)).await;
            let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                unlocked.body().deserialize().unwrap();

            answers(prompt).await;

            assert_eq!(*allows.0.lock(), [Doing::Reads]);

            bus.call_method(
                None::<&str>,
                item.as_str(),
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(ITEM, "Label", Variant::from("Savings")),
            )
            .await
            .unwrap();

            assert_eq!(*allows.0.lock(), [Doing::Reads, Doing::Changes]);

            let deleted = asked(&bus, &item, "Item.Delete", ()).await;
            let prompt: OwnedObjectPath = deleted.body().deserialize().unwrap();

            assert_ne!(prompt.as_str(), "/");

            answers(prompt).await;
        });

        assert_eq!(
            *allows.0.lock(),
            [Doing::Reads, Doing::Changes, Doing::Deletes]
        );
        assert!(served.safe.lock().ring(USUAL).unwrap().items.is_empty());
    }

    #[test]
    fn a_question_that_the_program_took_back_is_no_answer_of_the_person() {
        let times = Arc::<AtomicUsize>::default();
        let counted = Arc::clone(&times);
        let served = Served::new("taken-back", move |_| Arc::new(TakenBack(counted)));
        let bus = served.keyring.bus().clone();

        opened(&served.safe);
        kept_by_git(&served.safe, "Bank", "ada");

        for time in 1..=2 {
            block_on(async {
                let item =
                    OwnedObjectPath::try_from(format!("{SERVICE}/collection/{USUAL}/1")).unwrap();
                let asked_to_unlock = asked(&bus, SERVICE, "Service.Unlock", (vec![item],)).await;
                let (open, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                    asked_to_unlock.body().deserialize().unwrap();
                let mut heard = MessageStream::from(&bus);

                assert!(open.is_empty());

                asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;
                heard_until_quiet(&mut heard).await;
            });

            assert_eq!(times.load(Ordering::Relaxed), time);
        }
    }

    #[test]
    fn another_keyring_becomes_the_usual_one_only_once_the_person_said_so() {
        let answering = Arc::<Answering>::default();
        let asks = Arc::clone(&answering);
        let served = Served::new("usual", move |_| Arc::new(asks));
        let bus = served.keyring.bus().clone();

        opened(&served.safe);

        let mine = served
            .safe
            .lock()
            .adds_a_ring("Mine", false, "next to us")
            .unwrap();
        let becomes_usual = |ring: &str| {
            let at = OwnedObjectPath::try_from(format!("{SERVICE}/collection/{ring}")).unwrap();

            block_on(bus.call_method(
                None::<&str>,
                SERVICE,
                Some("org.freedesktop.Secret.Service"),
                "SetAlias",
                &("default", at),
            ))
        };
        let usual = || served.safe.lock().usual().map(str::to_owned);

        assert!(becomes_usual(USUAL).is_ok());
        assert!(becomes_usual(vde_vault::PASSING).is_err());
        assert!(answering.asked.lock().is_empty());

        assert!(becomes_usual(&mine).is_err());
        assert_eq!(usual().as_deref(), Some(USUAL));
        assert_eq!(answering.asked.lock()[0].deed, Deed::BecomesTheUsual);

        answering.says_yes.store(true, Ordering::Relaxed);
        served.safe.lock().is_gone("next to us");

        assert!(becomes_usual(&mine).is_ok());
        assert_eq!(usual(), Some(mine));
    }

    #[test]
    fn who_connected_before_it_closed_itself_stays_on_the_same_line() {
        static BUS: Mutex<Option<Connection>> = Mutex::new(None);
        static OPENED: AtomicUsize = AtomicUsize::new(0);

        fn opens() -> Result<Keyring, KeyringError> {
            OPENED.fetch_add(1, Ordering::Relaxed);
            Keyring::over(BUS.lock().clone().unwrap())
        }

        let served = Served::opening("line");

        *BUS.lock() = Some(served.keyring.bus().clone());

        let line = KeyringLine::opened_by(opens);
        let place = share(Some("Music"));

        line.keyring()
            .unwrap()
            .remember(&place, &login("media", "right"))
            .unwrap();

        let again = line.clone().keyring().unwrap();
        let found = again.remembered(&place).unwrap().unwrap();

        assert_eq!(found.login, login("media", "right"));
        assert_eq!(OPENED.load(Ordering::Relaxed), 1);

        *BUS.lock() = None;
    }

    #[test]
    fn a_keyring_is_renamed_or_removed_only_once_the_person_said_so() {
        let answering = Arc::<Answering>::default();
        let asks = Arc::clone(&answering);
        let served = Served::new("reshaped", move |_| Arc::new(asks));
        let bus = served.keyring.bus().clone();
        let usual = format!("{SERVICE}/collection/{USUAL}");

        opened(&served.safe);

        let work = served.safe.lock().adds_a_ring("Work", false, "").unwrap();
        let work_at = format!("{SERVICE}/collection/{work}");
        let renames = || {
            block_on(bus.call_method(
                None::<&str>,
                usual.as_str(),
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(COLLECTION, "Label", Variant::from("Mine now")),
            ))
        };
        let called = || served.safe.lock().ring(USUAL).unwrap().label.clone();
        let removes = || {
            block_on(async {
                let deleted = asked(&bus, &work_at, "Collection.Delete", ()).await;
                let prompt: OwnedObjectPath = deleted.body().deserialize().unwrap();
                let mut heard = MessageStream::from(&bus);

                asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;
                heard_until_quiet(&mut heard).await;
            });
        };

        assert!(renames().is_err());
        assert!(renames().is_err());
        assert_eq!(called(), "");
        assert_eq!(answering.asked.lock().len(), 1);

        removes();

        assert!(served.safe.lock().has_the_ring(&work));
        assert_eq!(answering.asked.lock().len(), 2);

        answering.says_yes.store(true, Ordering::Relaxed);
        served.safe.lock().is_gone("next to us");

        assert!(renames().is_ok());
        assert_eq!(called(), "Mine now");

        removes();

        assert!(!served.safe.lock().has_the_ring(&work));

        let asked = answering.asked.lock();

        assert_eq!(asked.len(), 4);
        assert_eq!(asked[0].deed, Deed::Renames("Mine now".to_owned()));
        assert_eq!(
            (asked[3].called.as_str(), asked[3].is_empty, &asked[3].deed),
            ("Work", true, &Deed::Removes)
        );
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_change_is_called_out_only_to_who_may_read_the_entry() {
        let bus = Bus::new("secrets-called-out");
        let (_service, safe) = bus.served();
        let (allowed, bystander) = (bus.joined(), bus.joined());

        opened(&safe);

        block_on(async {
            let ask = async |path: &str, interface: &str, method: &str, told: &[&str]| {
                allowed
                    .call_method(
                        Some(NAME),
                        path,
                        Some(interface),
                        method,
                        &(told[0], told[1], Variant::from("Savings".to_owned())),
                    )
                    .await
            };
            let session = allowed
                .call_method(
                    Some(NAME),
                    SERVICE,
                    Some("org.freedesktop.Secret.Service"),
                    "OpenSession",
                    &("plain", Variant::from("")),
                )
                .await
                .unwrap();
            let (_, session): (OwnedVariant, OwnedObjectPath) =
                session.body().deserialize().unwrap();
            let properties = HashMap::from([
                ("org.freedesktop.Secret.Item.Label", Variant::from("Bank")),
                (
                    "org.freedesktop.Secret.Item.Attributes",
                    Variant::from(HashMap::from([("user", "ada@example.org")])),
                ),
            ]);
            let secret: Sent = (
                session,
                Vec::new(),
                b"hunter2".to_vec(),
                "text/plain".to_owned(),
            );

            let made = allowed
                .call_method(
                    Some(NAME),
                    format!("{SERVICE}/collection/{USUAL}").as_str(),
                    Some(COLLECTION),
                    "CreateItem",
                    &(properties, secret, false),
                )
                .await
                .unwrap();
            let (item, _): (OwnedObjectPath, OwnedObjectPath) = made.body().deserialize().unwrap();

            let from_the_keyring = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(NAME)
                .build()
                .unwrap();
            let mut overheard = MessageStream::for_match_rule(from_the_keyring, &bystander, None)
                .await
                .unwrap();
            let mut answered = MessageStream::from(&allowed);

            ask(
                item.as_str(),
                "org.freedesktop.DBus.Properties",
                "Set",
                &[ITEM, "Label"],
            )
            .await
            .unwrap();

            let overheard = heard_until_quiet(&mut overheard).await;
            let answered = heard_until_quiet(&mut answered).await;

            assert!(overheard.iter().any(|message| {
                message
                    .header()
                    .member()
                    .is_some_and(|member| member == "ItemChanged")
            }));

            for message in &overheard {
                let header = message.header();
                let is_of_the_entry = header
                    .path()
                    .is_some_and(|path| path.as_str() == item.as_str());

                assert!(
                    !is_of_the_entry
                        && !says(message, "Savings")
                        && !says(message, "ada@example.org"),
                    "{message:?}"
                );
            }

            assert!(
                answered
                    .iter()
                    .any(|message| says(message, "Savings") && says(message, "ada@example.org"))
            );
        });
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn who_answers_in_place_of_the_keyring_is_known_until_it_leaves() {
        let bus = Bus::new("secrets-another");
        let another = bus.joined();

        block_on(another.request_name_with_flags(NAME, RequestNameFlags::DO_NOT_QUEUE)).unwrap();

        let (_service, safe) = bus.served();

        opened(&safe);

        let who = || safe.lock().listed().unwrap().answered_by_another;
        let until = |is_done: &dyn Fn() -> bool| {
            for _ in 0..500 {
                if is_done() {
                    return;
                }

                std::thread::sleep(Duration::from_millis(10));
            }

            panic!("it took too long");
        };

        until(&|| who().is_some());
        block_on(another.release_name(NAME)).unwrap();
        until(&|| who().is_none());
    }

    #[test]
    #[ignore = "needs dbus-daemon and secret-tool"]
    fn secret_tool_stores_finds_reads_and_clears_and_once_refused_finds_nothing() {
        let bus = Bus::new("secrets-secret-tool");
        let (_service, safe) = bus.served();
        let tool = fs::canonicalize("/usr/bin/secret-tool").unwrap();
        let ran = |words: &[&str]| bus.secret_tool(words, "");

        let (is_stored, said) =
            bus.secret_tool(&["store", "--label=Token", "user", "ada"], "hunter2");

        assert!(is_stored, "{said}");
        assert_eq!(
            ran(&["lookup", "user", "ada"]),
            (true, "hunter2".to_owned())
        );

        let (is_found, said) = ran(&["search", "--all", "user", "ada"]);

        assert!(is_found, "{said}");
        assert!(said.contains("label = Token"), "{said}");
        assert!(said.contains("attribute.user = ada"), "{said}");
        assert!(said.contains("secret = hunter2"), "{said}");

        kept_by_git(&safe, "Forge", "ben");

        let (_, said) = ran(&["search", "--all", "user", "ben"]);

        assert!(!said.contains("Forge"), "{said}");
        assert!(!said.contains("hunter2"), "{said}");
        assert!(!ran(&["lookup", "user", "ben"]).0);

        safe.lock()
            .rules(|content| {
                content.is_ruled(tool.display().to_string(), Rule::Never);
            })
            .unwrap();

        for user in ["ada", "ben"] {
            let (_, said) = ran(&["search", "--all", "user", user]);

            assert!(
                ["label", "attribute", "hunter2", "Token", "Forge"]
                    .iter()
                    .all(|word| !said.contains(word)),
                "{said}"
            );
            assert!(!ran(&["lookup", "user", user]).0);
        }

        safe.lock()
            .rules(|content| content.is_ruled(tool.display().to_string(), Rule::Ask))
            .unwrap();

        let (is_cleared, said) = ran(&["clear", "user", "ada"]);

        assert!(is_cleared, "{said}");
        assert!(!ran(&["lookup", "user", "ada"]).0);
    }

    #[derive(Debug, PartialEq, Eq)]
    enum NoticeEvent {
        Shown { title: String, body: String },
        Closed(u32),
    }

    struct MockNotifications(mpsc::Sender<NoticeEvent>);

    #[interface(name = "org.freedesktop.Notifications")]
    impl MockNotifications {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _program: String,
            _replaces: u32,
            _icon: String,
            title: String,
            body: String,
            _actions: Vec<String>,
            _hints: HashMap<String, OwnedVariant>,
            _timeout: i32,
        ) -> u32 {
            let _ = self.0.send(NoticeEvent::Shown { title, body });
            7
        }

        fn close_notification(&self, id: u32) {
            let _ = self.0.send(NoticeEvent::Closed(id));
        }
    }

    fn offers_notifications(bus: &Bus) -> (Connection, mpsc::Receiver<NoticeEvent>) {
        const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
        const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";

        let (sent, heard) = mpsc::channel();
        let connection = bus.joined();

        block_on(async {
            connection
                .object_server()
                .at(NOTIFICATIONS_AT, MockNotifications(sent))
                .await
                .unwrap();
            connection.request_name(NOTIFICATIONS).await.unwrap();
        });

        (connection, heard)
    }

    fn own_process_name() -> String {
        let exe = env::current_exe().unwrap();

        exe.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn another_owner_of_secrets_leads_to_one_notice_that_is_taken_back_when_it_leaves() {
        const PATIENCE: Duration = Duration::from_secs(5);

        let bus = Bus::new("secrets-other-owner");
        let (_notifications, heard) = offers_notifications(&bus);
        let other = bus.joined();

        block_on(other.request_name_with_flags(NAME, RequestNameFlags::empty())).unwrap();

        let (_service, _safe) = bus.served();
        let shown = heard.recv_timeout(PATIENCE).unwrap();

        match shown {
            NoticeEvent::Shown { title, body } => {
                assert_eq!(title, "Another keyring is running");
                assert!(body.contains(&own_process_name()), "{body}");
                assert!(body.contains("VDE's keyring"), "{body}");
            }

            other => panic!("expected Shown, got {other:?}"),
        }

        assert!(heard.recv_timeout(Duration::from_millis(250)).is_err());

        drop(other);

        assert_eq!(
            heard.recv_timeout(PATIENCE).unwrap(),
            NoticeEvent::Closed(7)
        );
    }

    #[test]
    fn a_notice_service_that_comes_later_still_gets_the_notice_and_vde_secrets_answers_meanwhile() {
        const PATIENCE: Duration = Duration::from_secs(5);

        let bus = Bus::new("secrets-late-notice");
        let other = bus.joined();

        block_on(other.request_name_with_flags(NAME, RequestNameFlags::empty())).unwrap();

        let (service, _safe) = bus.served();
        let client = bus.joined();
        let service_name = service.unique_name().unwrap().to_string();

        let alias: OwnedObjectPath = block_on(client.call_method(
            Some(service_name.as_str()),
            SERVICE,
            Some("org.freedesktop.Secret.Service"),
            "ReadAlias",
            &("default",),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

        assert_eq!(alias.as_str(), format!("{SERVICE}/collection/{USUAL}"));

        let (_notifications, heard) = offers_notifications(&bus);
        let shown = heard.recv_timeout(PATIENCE).unwrap();

        match shown {
            NoticeEvent::Shown { title, body } => {
                assert_eq!(title, "Another keyring is running");
                assert!(body.contains(&own_process_name()), "{body}");
            }

            other => panic!("expected Shown, got {other:?}"),
        }

        drop(other);

        assert_eq!(
            heard.recv_timeout(PATIENCE).unwrap(),
            NoticeEvent::Closed(7)
        );
    }

    #[test]
    fn portal_name_alone_in_other_hands_sends_no_notice() {
        let bus = Bus::new("secrets-portal-only");
        let (_notifications, heard) = offers_notifications(&bus);
        let other = bus.joined();

        block_on(other.request_name_with_flags(portal::NAME, RequestNameFlags::empty())).unwrap();

        let (_service, _safe) = bus.served();

        assert!(heard.recv_timeout(Duration::from_millis(300)).is_err());
    }

    struct CountedRefusal(Arc<AtomicUsize>);

    impl Asks for CountedRefusal {
        fn to_open(&self, _: &str, _: &Asked) -> Result<(), NotAsked> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        fn for_leave(&self, _: &Wants, _: &Asked) -> Result<Option<Given>, NotAsked> {
            Ok(None)
        }

        fn to_reshape(&self, _: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            Ok(false)
        }
    }

    #[test]
    fn a_prompt_refused_while_waiting_ends_as_dismissed_with_the_right_result_kind() {
        let openings = Arc::<AtomicUsize>::default();
        let counted = Arc::clone(&openings);
        let served = Served::new("waiting-bus", move |_| Arc::new(CountedRefusal(counted)));
        let bus = served.keyring.bus().clone();

        opened(&served.safe);
        kept_by_git(&served.safe, "Bank", "ada");
        served.safe.lock().closes().unwrap();

        block_on(async {
            let item =
                OwnedObjectPath::try_from(format!("{SERVICE}/collection/{USUAL}/1")).unwrap();

            for _ in 0..3 {
                let asked_to_unlock =
                    asked(&bus, SERVICE, "Service.Unlock", (vec![item.clone()],)).await;
                let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                    asked_to_unlock.body().deserialize().unwrap();
                let mut heard = MessageStream::from(&bus);

                asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;

                let completed = heard_until_quiet(&mut heard)
                    .await
                    .into_iter()
                    .find(|message| {
                        message
                            .header()
                            .member()
                            .is_some_and(|member| member == "Completed")
                    })
                    .unwrap();
                let (is_dismissed, result): (bool, OwnedVariant) =
                    completed.body().deserialize().unwrap();

                assert!(is_dismissed);
                assert!(Vec::<OwnedObjectPath>::try_from(result).unwrap().is_empty());
            }

            assert_eq!(openings.load(Ordering::Relaxed), 2);

            let properties = HashMap::from([(
                "org.freedesktop.Secret.Collection.Label",
                Variant::from("Work"),
            )]);
            let made = asked(&bus, SERVICE, "Service.CreateCollection", (properties, "")).await;
            let (collection, prompt): (OwnedObjectPath, OwnedObjectPath) =
                made.body().deserialize().unwrap();
            let mut heard = MessageStream::from(&bus);

            assert_eq!(collection.as_str(), "/");

            asked(&bus, prompt.as_str(), "Prompt.Prompt", ("",)).await;

            let completed = heard_until_quiet(&mut heard)
                .await
                .into_iter()
                .find(|message| {
                    message
                        .header()
                        .member()
                        .is_some_and(|member| member == "Completed")
                })
                .unwrap();
            let (is_dismissed, result): (bool, OwnedVariant) =
                completed.body().deserialize().unwrap();

            assert!(is_dismissed);
            assert_eq!(OwnedObjectPath::try_from(result).unwrap().as_str(), "/");
            assert_eq!(openings.load(Ordering::Relaxed), 2);
        });
    }
}
