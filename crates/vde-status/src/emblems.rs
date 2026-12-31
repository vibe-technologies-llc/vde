use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use zbus::{
    Connection, MatchRule, Message, OwnedObjectPath, OwnedVariant, Proxy, Variant, block_on,
    connection::Builder,
    fdo, interface,
    message::{Header, Type},
    object_server::SignalEmitter,
};

use crate::{
    missed::Image,
    patience::Patience,
    said::{Said, taken},
    signals::Ears,
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_AT: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const WHOLE: i32 = 0;

type Pixmap = (i32, i32, Vec<u8>);
type Twig = (i32, Said, Vec<OwnedVariant>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emblem {
    pub key: String,
    pub id: String,
    pub name: String,
    pub is_hidden: bool,
    pub asks_to_be_seen: bool,
    pub icon: Option<String>,
    pub icons_at: Option<PathBuf>,
    pub image: Option<Image>,
    pub is_a_menu: bool,
    pub menu: Vec<MenuLine>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuLine {
    pub id: i32,
    pub text: String,
    pub is_on: Option<bool>,
    pub can_be_chosen: bool,
    pub is_a_parting: bool,
    pub below: Vec<Self>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfEmblems {
    All(Vec<Emblem>),
    HasOnlyAMenu(String),
}

#[derive(Clone, Debug)]
pub struct Emblems {
    asks: Sender<Ask>,
    all: Arc<Mutex<Vec<Emblem>>>,
}

#[derive(Debug)]
enum Ask {
    Press(String, Option<String>),
    Turn(String, i32),
    LookAtTheMenu(String),
    Choose(String, i32, Option<String>),
    Came(String),
    Went(String),
    Changed(String),
    MenuChanged(String),
    WatchedAnew,
    Lost,
}

#[derive(Debug)]
struct Kept {
    emblem: Emblem,
    bus: String,
    owner: String,
    path: OwnedObjectPath,
    menu_at: Option<OwnedObjectPath>,
}

#[derive(Clone, Default)]
struct Watcher {
    items: Arc<Mutex<Vec<String>>>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let sender = header.sender().map(|sender| sender.as_str());
        let item = item_of(&service, sender.unwrap_or_default());
        let is_known = {
            let mut items = self.items.lock();

            let is_known = items.contains(&item);

            if !is_known {
                items.push(item.clone());
            }

            is_known
        };

        if !is_known {
            Self::status_notifier_item_registered(&emitter, &item).await?;
        }

        Ok(())
    }

    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Emblems {
    pub fn watched(told: impl Fn(OfEmblems) + Send + 'static) -> Self {
        Self::on(None, told)
    }

    fn on(address: Option<String>, told: impl Fn(OfEmblems) + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let emblems = Self {
            asks: asks.clone(),
            all: Arc::default(),
        };
        let all = Arc::clone(&emblems.all);

        thread::spawn(move || {
            keep_up(address.as_deref(), &asks, &asked, |of| {
                if let OfEmblems::All(emblems) = &of {
                    all.lock().clone_from(emblems);
                }

                told(of);
            });
        });
        emblems
    }

    pub fn all(&self) -> Vec<Emblem> {
        self.all.lock().clone()
    }

    pub fn press(&self, key: String, token: Option<String>) {
        let _ = self.asks.send(Ask::Press(key, token));
    }

    pub fn turn(&self, key: String, down: i32) {
        let _ = self.asks.send(Ask::Turn(key, down));
    }

    pub fn look_at_the_menu(&self, key: String) {
        let _ = self.asks.send(Ask::LookAtTheMenu(key));
    }

    pub fn choose(&self, key: String, line: i32, token: Option<String>) {
        let _ = self.asks.send(Ask::Choose(key, line, token));
    }
}

impl Kept {
    async fn found(connection: &Connection, key: &str) -> Option<Self> {
        let at = key.find('/')?;
        let (bus, path) = key.split_at(at);
        let names = fdo::DBusProxy::new(connection).await.ok()?;

        let owner = names.get_name_owner(bus.try_into().ok()?).await.ok()?;
        let mut kept = Self {
            emblem: Emblem {
                key: key.to_owned(),
                ..Emblem::default()
            },
            bus: bus.to_owned(),
            owner: owner.to_string(),
            path: path.try_into().ok()?,
            menu_at: None,
        };

        kept.read(connection).await.ok()?;
        kept.look_at_the_menu(connection).await;
        Some(kept)
    }

    async fn read(&mut self, connection: &Connection) -> zbus::Result<()> {
        let said: Said = connection
            .call_method(
                Some(self.bus.as_str()),
                &self.path,
                Some(PROPERTIES),
                "GetAll",
                &(ITEM,),
            )
            .await?
            .body()
            .deserialize()?;

        self.menu_at =
            taken::<OwnedObjectPath>(&said, "Menu").filter(|path| !is_nowhere(path.as_str()));

        let read = Emblem::of(&said);

        self.emblem = Emblem {
            key: std::mem::take(&mut self.emblem.key),
            menu: std::mem::take(&mut self.emblem.menu),
            is_a_menu: self.emblem.is_a_menu || read.is_a_menu,
            ..read
        };
        Ok(())
    }

    async fn look_at_the_menu(&mut self, connection: &Connection) {
        let Some(path) = &self.menu_at else {
            return;
        };
        let on_the_menu = Proxy::new(connection, self.bus.as_str(), path, MENU).await;

        if let Ok(menu) = on_the_menu {
            let _: zbus::Result<bool> = menu.call("AboutToShow", &(WHOLE,)).await;
        }

        self.read_the_menu(connection).await;
    }

    async fn read_the_menu(&mut self, connection: &Connection) {
        const ALL_BELOW: i32 = -1;

        let Some(path) = &self.menu_at else {
            self.emblem.menu.clear();
            return;
        };
        let nothing_left_out: [&str; 0] = [];

        let read = connection
            .call_method(
                Some(self.bus.as_str()),
                path,
                Some(MENU),
                "GetLayout",
                &(WHOLE, ALL_BELOW, nothing_left_out.as_slice()),
            )
            .await
            .and_then(|answer| answer.body().deserialize::<(u32, Twig)>());

        if let Ok((_, (_, _, below))) = read {
            self.emblem.menu = below.into_iter().filter_map(MenuLine::of).collect();
        }
    }

    async fn of_the_item(
        &self,
        connection: &Connection,
        method: &str,
        with: &(impl serde::Serialize + zbus::DynamicType + Sync),
    ) -> zbus::Result<Message> {
        connection
            .call_method(
                Some(self.bus.as_str()),
                &self.path,
                Some(ITEM),
                method,
                with,
            )
            .await
    }

    async fn lets_it_come_to_the_front(&self, connection: &Connection, token: Option<String>) {
        if let Some(token) = token {
            let _ = self
                .of_the_item(connection, "ProvideXdgActivationToken", &(token,))
                .await;
        }
    }

    async fn choose(&self, connection: &Connection, line: i32, token: Option<String>) {
        const NOTHING_ELSE: i32 = 0;
        const NOW: u32 = 0;

        let Some(path) = &self.menu_at else {
            return;
        };

        self.lets_it_come_to_the_front(connection, token).await;

        let _ = connection
            .call_method(
                Some(self.bus.as_str()),
                path,
                Some(MENU),
                "Event",
                &(line, "clicked", Variant::from(NOTHING_ELSE), NOW),
            )
            .await;
    }
}

impl Emblem {
    fn of(said: &Said) -> Self {
        let text = |key: &str| taken::<String>(said, key).filter(|text| !text.is_empty());
        let told = said
            .get("ToolTip")
            .and_then(|told| {
                Variant::from(told.clone())
                    .downcast::<(String, Vec<Pixmap>, String, String)>()
                    .ok()
            })
            .map(|(.., title, _)| title.trim().to_owned())
            .filter(|title| !title.is_empty());
        let status = text("Status").unwrap_or_default();
        let asks_to_be_seen = status == "NeedsAttention";
        let own = asks_to_be_seen.then_some("Attention");
        let icon = |kind: &str| text(&format!("{kind}IconName"));
        let image =
            |kind: &str| image_of(taken::<Vec<Pixmap>>(said, &format!("{kind}IconPixmap"))?);

        Self {
            key: String::new(),
            id: text("Id").unwrap_or_default(),
            name: told
                .or_else(|| text("Title"))
                .or_else(|| text("Id"))
                .unwrap_or_default(),
            is_hidden: status == "Passive",
            asks_to_be_seen,
            icon: own.and_then(icon).or_else(|| icon("")),
            icons_at: text("IconThemePath").map(PathBuf::from),
            image: own.and_then(image).or_else(|| image("")),
            is_a_menu: taken(said, "ItemIsMenu").unwrap_or(false),
            menu: Vec::new(),
        }
    }
}

impl MenuLine {
    fn of(twig: OwnedVariant) -> Option<Self> {
        let (id, said, below) = Variant::from(twig).downcast::<Twig>().ok()?;
        let is_so = |key: &str| taken::<bool>(&said, key).unwrap_or(true);
        let kind: String = taken(&said, "type").unwrap_or_default();
        let is_marked = taken::<String>(&said, "toggle-type").is_some_and(|kind| !kind.is_empty());

        is_so("visible").then(|| Self {
            id,
            text: without_the_letter_to_press(&taken::<String>(&said, "label").unwrap_or_default()),
            is_on: is_marked.then(|| taken::<i32>(&said, "toggle-state") == Some(1)),
            can_be_chosen: is_so("enabled"),
            is_a_parting: kind == "separator",
            below: below.into_iter().filter_map(Self::of).collect(),
        })
    }
}

fn keep_up(
    address: Option<&str>,
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: impl Fn(OfEmblems),
) {
    const LONGEST_ANSWER: Duration = Duration::from_secs(2);

    let mut patience = Patience::default();

    loop {
        let watcher = Watcher::default();
        let builder = address.map_or_else(Builder::session, Builder::address);

        let reached = block_on(
            builder
                .method_timeout(LONGEST_ANSWER)
                .serve_at(WATCHER_AT, watcher.clone())
                .build(),
        );

        if let Ok(connection) = reached {
            let (asks, heard_on) = (asks.clone(), connection.clone());

            thread::spawn(move || {
                let _ = block_on(listen(&heard_on, &asks));
                let _ = asks.send(Ask::Lost);
            });

            if !follow(&connection, &watcher, asked, &told) {
                return;
            }
        }

        told(OfEmblems::All(Vec::new()));
        thread::sleep(patience.waits());
    }
}

fn follow(
    connection: &Connection,
    watcher: &Watcher,
    asked: &Receiver<Ask>,
    told: &impl Fn(OfEmblems),
) -> bool {
    let mut all: Vec<Kept> = Vec::new();
    let mut known: Vec<Emblem> = Vec::new();

    while let Ok(first) = asked.recv() {
        let mut changed = BTreeSet::new();
        let mut menus_changed = BTreeSet::new();

        for ask in std::iter::once(first).chain(asked.try_iter()) {
            match ask {
                Ask::Lost => return true,

                Ask::Changed(owner) => {
                    changed.insert(owner);
                }

                Ask::MenuChanged(owner) => {
                    menus_changed.insert(owner);
                }

                ask => block_on(done(ask, connection, watcher, &mut all, told)),
            }
        }

        for kept in &mut all {
            if changed.contains(&kept.owner) {
                let _ = block_on(kept.read(connection));
            }

            if menus_changed.contains(&kept.owner) {
                block_on(kept.read_the_menu(connection));
            }
        }

        let now: Vec<Emblem> = all.iter().map(|kept| kept.emblem.clone()).collect();

        if now != known {
            told(OfEmblems::All(now.clone()));
            known = now;
        }
    }

    false
}

async fn done(
    ask: Ask,
    connection: &Connection,
    watcher: &Watcher,
    all: &mut Vec<Kept>,
    told: &impl Fn(OfEmblems),
) {
    let place = |all: &[Kept], key: &str| all.iter().position(|kept| kept.emblem.key == key);

    match ask {
        Ask::Lost | Ask::Changed(_) | Ask::MenuChanged(_) => {}

        Ask::WatchedAnew => {
            let items: Vec<String> =
                match Proxy::new(connection, WATCHER, WATCHER_AT, WATCHER).await {
                    Ok(watcher) => watcher
                        .get_property("RegisteredStatusNotifierItems")
                        .await
                        .unwrap_or_default(),
                    Err(_) => Vec::new(),
                };

            all.retain(|kept| items.contains(&kept.emblem.key));

            for item in items {
                if place(all, &item).is_none() {
                    all.extend(Kept::found(connection, &item).await);
                }
            }
        }

        Ask::Came(key) => {
            if place(all, &key).is_none() {
                all.extend(Kept::found(connection, &key).await);
            }
        }

        Ask::Went(name) => {
            all.retain(|kept| kept.owner != name && kept.bus != name);
            forget(connection, watcher, &name).await;
        }

        Ask::Press(key, token) => {
            let Some(kept) = place(all, &key).map(|place| &mut all[place]) else {
                return;
            };

            kept.lets_it_come_to_the_front(connection, token).await;

            let activated = kept.of_the_item(connection, "Activate", &(0, 0)).await;

            if activated.is_err_and(|error| knows_no_such_method(&error)) {
                kept.emblem.is_a_menu = true;
                told(OfEmblems::HasOnlyAMenu(key));
            }
        }

        Ask::Turn(key, down) => {
            const A_NOTCH: i32 = 120;

            if let Some(place) = place(all, &key) {
                let _ = all[place]
                    .of_the_item(connection, "Scroll", &(-down * A_NOTCH, "vertical"))
                    .await;
            }
        }

        Ask::LookAtTheMenu(key) => {
            let Some(kept) = place(all, &key).map(|place| &mut all[place]) else {
                return;
            };

            if kept.menu_at.is_none() {
                let _ = kept.of_the_item(connection, "ContextMenu", &(0, 0)).await;
            }

            kept.look_at_the_menu(connection).await;
        }

        Ask::Choose(key, line, token) => {
            if let Some(place) = place(all, &key) {
                all[place].choose(connection, line, token).await;
            }
        }
    }
}

async fn forget(connection: &Connection, watcher: &Watcher, name: &str) {
    let gone: Vec<String> = {
        let is_of_it = |item: &mut String| item.split('/').next() == Some(name);

        watcher.items.lock().extract_if(.., is_of_it).collect()
    };
    let Ok(emitter) = SignalEmitter::new(connection, WATCHER_AT) else {
        return;
    };

    for item in gone {
        let _ = Watcher::status_notifier_item_unregistered(&emitter, &item).await;
    }
}

async fn listen(connection: &Connection, asks: &Sender<Ask>) -> zbus::Result<()> {
    let from = |interface: &'static str| {
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(interface)
            .build()
    };
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .build()?;

    let ears = Ears::open(
        connection,
        [from(WATCHER)?, from(ITEM)?, from(MENU)?, owned],
    )
    .await?;

    connection
        .request_name_with_flags(WATCHER, fdo::RequestNameFlags::empty())
        .await?;

    if asks.send(Ask::WatchedAnew).is_ok() {
        ears.hear(|heard| ask_of(heard).is_none_or(|ask| asks.send(ask).is_ok()))
            .await;
    }

    Ok(())
}

fn ask_of(heard: &Message) -> Option<Ask> {
    let header = heard.header();
    let sender = || Some(header.sender()?.to_string());

    match (header.interface()?.as_str(), header.member()?.as_str()) {
        (WATCHER, "StatusNotifierItemRegistered") => {
            Some(Ask::Came(heard.body().deserialize().ok()?))
        }

        (ITEM, _) => Some(Ask::Changed(sender()?)),
        (MENU, "LayoutUpdated" | "ItemsPropertiesUpdated") => Some(Ask::MenuChanged(sender()?)),

        (_, "NameOwnerChanged") => {
            let (name, _, new): (String, String, String) = heard.body().deserialize().ok()?;

            match (name.as_str(), new.is_empty()) {
                (WATCHER, _) => Some(Ask::WatchedAnew),
                (_, true) => Some(Ask::Went(name)),
                (_, false) => None,
            }
        }

        _ => None,
    }
}

fn knows_no_such_method(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::FDO(error) if matches!(**error, fdo::Error::UnknownMethod(_)))
}

fn item_of(service: &str, sender: &str) -> String {
    const USUAL: &str = "/StatusNotifierItem";

    if service.starts_with('/') {
        format!("{sender}{service}")
    } else if service.contains('/') {
        service.to_owned()
    } else {
        format!("{service}{USUAL}")
    }
}

fn is_nowhere(path: &str) -> bool {
    matches!(path, "/" | "/NO_DBUSMENU")
}

fn without_the_letter_to_press(label: &str) -> String {
    let mut letters = label.chars();
    let mut text = String::new();

    while let Some(letter) = letters.next() {
        if letter == '_' {
            text.extend(letters.next());
        } else {
            text.push(letter);
        }
    }

    text
}

fn image_of(pixmaps: Vec<Pixmap>) -> Option<Image> {
    const LEAST: i32 = 48;

    let (width, height, bytes) = pixmaps
        .into_iter()
        .filter(|(width, height, bytes)| {
            let needed = i64::from(*width) * i64::from(*height) * 4;

            *width > 0 && *height > 0 && i64::try_from(bytes.len()) == Ok(needed)
        })
        .min_by_key(|(_, height, _)| (*height < LEAST, (*height - LEAST).abs()))?;
    let bytes = bytes
        .as_chunks()
        .0
        .iter()
        .flat_map(|&[alpha, red, green, blue]: &[u8; 4]| {
            let laid = |part: u8| (u16::from(part) * u16::from(alpha) / 255) as u8;

            [laid(blue), laid(green), laid(red), alpha]
        })
        .collect();

    Some(Image {
        width,
        height,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        future,
        sync::mpsc::{Receiver, channel},
        thread,
        time::{Duration, Instant},
    };

    use zbus::{Connection, OwnedVariant, Variant, block_on, interface};

    use super::{
        Emblem, Emblems, MenuLine, OfEmblems, Said, Twig, WATCHER, WATCHER_AT, image_of, item_of,
        without_the_letter_to_press,
    };
    use crate::private_bus::Bus;

    const ITEM_AT: &str = "/StatusNotifierItem";
    const PATIENCE: Duration = Duration::from_secs(5);

    struct SlowToAnswer;

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl SlowToAnswer {
        async fn activate(&self, _x: i32, _y: i32) {
            future::pending::<()>().await;
        }

        #[zbus(property)]
        fn id(&self) -> String {
            "slow".to_owned()
        }
    }

    struct MenuOnly;

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl MenuOnly {
        #[zbus(property)]
        fn id(&self) -> String {
            "menu".to_owned()
        }
    }

    fn program(bus: &Bus, item: impl zbus::object_server::Interface) -> Connection {
        let connection = bus.joined();

        block_on(connection.object_server().at(ITEM_AT, item)).unwrap();
        register(&connection);
        connection
    }

    fn register(connection: &Connection) {
        let until = Instant::now() + PATIENCE;

        while block_on(connection.call_method(
            Some(WATCHER),
            WATCHER_AT,
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &ITEM_AT,
        ))
        .is_err()
        {
            assert!(Instant::now() < until, "nobody watches");

            thread::sleep(Duration::from_millis(10));
        }
    }

    fn watched(bus: &Bus) -> (Emblems, Receiver<OfEmblems>) {
        let (tells, told) = channel();
        let emblems = Emblems::on(Some(bus.address.clone()), move |of| {
            let _ = tells.send(of);
        });

        (emblems, told)
    }

    fn until_all(told: &Receiver<OfEmblems>, is_so: impl Fn(&[Emblem]) -> bool) -> Vec<Emblem> {
        loop {
            if let OfEmblems::All(all) = told.recv_timeout(PATIENCE).unwrap()
                && is_so(&all)
            {
                return all;
            }
        }
    }

    fn has_only_a_menu_within(told: &Receiver<OfEmblems>, patience: Duration) -> Option<String> {
        let until = Instant::now() + patience;

        loop {
            match told.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(OfEmblems::HasOnlyAMenu(key)) => return Some(key),
                Ok(OfEmblems::All(_)) => {}
                Err(_) => return None,
            }
        }
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_press_that_is_not_answered_in_time_does_not_make_a_program_one_with_only_a_menu() {
        let bus = Bus::new("emblems-slow");
        let (emblems, told) = watched(&bus);
        let _program = program(&bus, SlowToAnswer);
        let key = until_all(&told, |all| !all.is_empty()).remove(0).key;

        emblems.press(key, None);

        assert_eq!(has_only_a_menu_within(&told, PATIENCE), None);
        assert!(!emblems.all()[0].is_a_menu);
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_program_that_knows_no_press_has_only_a_menu() {
        let bus = Bus::new("emblems-menu");
        let (emblems, told) = watched(&bus);
        let _program = program(&bus, MenuOnly);
        let key = until_all(&told, |all| !all.is_empty()).remove(0).key;

        emblems.press(key.clone(), None);

        assert_eq!(has_only_a_menu_within(&told, PATIENCE), Some(key));

        until_all(&told, |all| all[0].is_a_menu);
    }

    fn said(said: Vec<(&str, Variant<'static>)>) -> Said {
        said.into_iter()
            .map(|(key, value)| (key.to_owned(), value.try_to_owned().unwrap()))
            .collect()
    }

    fn twig(id: i32, of: Vec<(&str, Variant<'static>)>, below: Vec<OwnedVariant>) -> OwnedVariant {
        let twig: Twig = (id, said(of), below);

        Variant::from(twig).try_to_owned().unwrap()
    }

    #[test]
    fn a_program_is_found_by_the_name_or_the_place_it_tells() {
        assert_eq!(item_of("/org/some/place", ":1.7"), ":1.7/org/some/place");
        assert_eq!(item_of(":1.9", ":1.7"), ":1.9/StatusNotifierItem");
        assert_eq!(
            item_of("org.kde.StatusNotifierItem-4-1", ":1.7"),
            "org.kde.StatusNotifierItem-4-1/StatusNotifierItem"
        );
    }

    #[test]
    fn an_emblem_shows_what_it_has_for_its_state() {
        let of = |status: &'static str| {
            Emblem::of(&said(vec![
                ("Id", "mail".into()),
                ("Title", "".into()),
                ("Status", status.into()),
                ("IconName", "mail-read".into()),
                ("AttentionIconName", "mail-unread".into()),
                (
                    "ToolTip",
                    (
                        "",
                        Vec::<(i32, i32, Vec<u8>)>::new(),
                        "Three new letters",
                        "",
                    )
                        .into(),
                ),
            ]))
        };

        assert_eq!(of("Active").icon.as_deref(), Some("mail-read"));
        assert_eq!(of("Active").name, "Three new letters");
        assert_eq!(of("NeedsAttention").icon.as_deref(), Some("mail-unread"));
        assert!(of("NeedsAttention").asks_to_be_seen);
        assert!(of("Passive").is_hidden);
        assert_eq!(Emblem::of(&HashMap::new()), Emblem::default());
    }

    #[test]
    fn a_menu_is_read_with_what_lies_below_its_lines() {
        let below = twig(4, vec![("label", "Italy".into())], Vec::new());
        let read = MenuLine::of(twig(
            2,
            vec![
                ("label", "_Exit nodes".into()),
                ("enabled", false.into()),
                ("toggle-type", "checkmark".into()),
                ("toggle-state", 1.into()),
            ],
            vec![
                below,
                twig(5, vec![("visible", false.into())], Vec::new()),
                twig(6, vec![("type", "separator".into())], Vec::new()),
            ],
        ))
        .unwrap();

        assert_eq!(read.text, "Exit nodes");
        assert_eq!(read.is_on, Some(true));
        assert!(!read.can_be_chosen);
        assert_eq!(
            read.below
                .iter()
                .map(|line| (line.id, line.text.as_str(), line.is_a_parting))
                .collect::<Vec<_>>(),
            [(4, "Italy", false), (6, "", true)]
        );
    }

    #[test]
    fn the_letter_to_press_is_no_part_of_a_label() {
        assert_eq!(without_the_letter_to_press("_Quit"), "Quit");
        assert_eq!(without_the_letter_to_press("a__b_"), "a_b");
    }

    #[test]
    fn the_picture_nearest_in_size_is_taken_and_its_colours_are_put_in_order() {
        let of = |side: i32, letter: u8| {
            (
                side,
                side,
                [128, letter, 0, 255].repeat((side * side) as usize),
            )
        };
        let image = image_of(vec![of(16, 1), of(64, 200), of(256, 3), (9, 9, Vec::new())]).unwrap();

        assert_eq!((image.width, image.height), (64, 64));
        assert_eq!(image.bytes[..4], [128, 0, 100, 128]);
        assert_eq!(image_of(vec![of(16, 1), of(22, 2)]).unwrap().width, 22);
        assert_eq!(image_of(Vec::new()), None);
    }
}
