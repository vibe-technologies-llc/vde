use std::{collections::HashMap, future::poll_fn, pin::Pin};

use futures_core::Stream;
use serde::{Serialize, de::DeserializeOwned};
use vde_core::Secret;
use vde_vault::{Bytes, Offer, Sealing};
use zbus::{
    Connection, DynamicType, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant,
    Type, Variant, block_on, message::Type as Kind,
};

use crate::error::{Error, Result};

const SECRETS: &str = "org.freedesktop.secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const ITEM: &str = "org.freedesktop.Secret.Item";
const PROMPT: &str = "org.freedesktop.Secret.Prompt";
const ROOT: &str = "/org/freedesktop/secrets";
const NOWHERE: &str = "/";

type Sent = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

pub type Attributes = HashMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item(OwnedObjectPath);

#[derive(Debug)]
pub struct Client {
    bus: Connection,
    session: OwnedObjectPath,
    sealing: SealedWith,
}

struct SealedWith(Sealing);

impl std::fmt::Debug for SealedWith {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Sealing")
    }
}

impl Client {
    pub fn here() -> Result<Self> {
        let bus = block_on(Connection::session()).map_err(not_there)?;

        Self::over(bus)
    }

    pub fn over(bus: Connection) -> Result<Self> {
        const SEALED: &str = "dh-ietf1024-sha256-aes128-cbc-pkcs7";

        let (offer, public) = Offer::made().map_err(|source| Error::NotSealed { source })?;

        block_on(async {
            let answer = bus
                .call_method(
                    Some(SECRETS),
                    ROOT,
                    Some(SERVICE),
                    "OpenSession",
                    &(SEALED, Variant::from(public)),
                )
                .await
                .map_err(not_there)?;
            let (theirs, session): (OwnedVariant, OwnedObjectPath) = read(&answer)?;
            let theirs = Vec::<u8>::try_from(theirs).map_err(|_| Error::Garbled)?;
            let sealing = offer.answered(&theirs).ok_or(Error::Garbled)?;

            Ok(Self {
                bus,
                session,
                sealing: SealedWith(sealing),
            })
        })
    }

    pub const fn bus(&self) -> &Connection {
        &self.bus
    }

    pub fn found(&self, wanted: &Attributes) -> Result<Vec<Item>> {
        block_on(async {
            let root = OwnedObjectPath::try_from(ROOT).map_err(|_| Error::Garbled)?;
            let (mut open, locked) = self.sought(&root, wanted).await?;

            if !locked.is_empty() {
                let answer = self.asked(&root, SERVICE, "Unlock", &(&locked,)).await?;
                let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = read(&answer)?;

                self.prompted(&prompt).await?;
                open.extend(locked);
            }

            Ok(open.into_iter().map(Item).collect())
        })
    }

    pub fn found_open(&self, wanted: &Attributes) -> Result<Vec<Item>> {
        block_on(async {
            let root = OwnedObjectPath::try_from(ROOT).map_err(|_| Error::Garbled)?;
            let (open, _) = self.sought(&root, wanted).await?;

            Ok(open.into_iter().map(Item).collect())
        })
    }

    pub fn knows(&self, wanted: &Attributes) -> Result<bool> {
        block_on(async {
            let root = OwnedObjectPath::try_from(ROOT).map_err(|_| Error::Garbled)?;
            let (open, locked) = self.sought(&root, wanted).await?;

            Ok(!open.is_empty() || !locked.is_empty())
        })
    }

    async fn sought(
        &self,
        root: &OwnedObjectPath,
        wanted: &Attributes,
    ) -> Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
        let answer = self.asked(root, SERVICE, "SearchItems", &(wanted,)).await?;

        read(&answer)
    }

    pub fn attributes_of(&self, item: &Item) -> Result<Attributes> {
        block_on(async {
            let answer = self
                .asked(
                    &item.0,
                    "org.freedesktop.DBus.Properties",
                    "Get",
                    &(ITEM, "Attributes"),
                )
                .await?;
            let attributes: OwnedVariant = read(&answer)?;

            Attributes::try_from(attributes).map_err(|_| Error::Garbled)
        })
    }

    pub fn value_of(&self, item: &Item) -> Result<Secret> {
        block_on(async {
            let answer = self
                .asked(&item.0, ITEM, "GetSecret", &(&self.session,))
                .await?;
            let ((_, begins, sent, _),): (Sent,) = read(&answer)?;

            let revealed = self
                .sealing
                .0
                .receives(&begins, &sent)
                .ok_or(Error::Garbled)?;

            std::str::from_utf8(revealed.reveal())
                .map(Secret::of)
                .map_err(|_| Error::Garbled)
        })
    }

    pub fn keeps(&self, label: String, attributes: Attributes, value: &Secret) -> Result<()> {
        const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";
        const COLLECTION: &str = "org.freedesktop.Secret.Collection";

        let plain = Bytes::of(value.reveal().as_bytes());
        let (begins, sealed) = self
            .sealing
            .0
            .sends(&plain)
            .map_err(|source| Error::NotSealed { source })?;
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Variant::from(label)),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Variant::from(attributes),
            ),
        ]);

        let secret: Sent = (
            self.session.clone(),
            begins,
            sealed,
            "text/plain".to_owned(),
        );

        block_on(async {
            let usual = OwnedObjectPath::try_from(DEFAULT).map_err(|_| Error::Garbled)?;
            let answer = self
                .asked(
                    &usual,
                    COLLECTION,
                    "CreateItem",
                    &(properties, secret, true),
                )
                .await?;
            let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = read(&answer)?;

            self.prompted(&prompt).await
        })
    }

    pub fn forgets(&self, item: &Item) -> Result<()> {
        block_on(async {
            let answer = self.asked(&item.0, ITEM, "Delete", &()).await?;
            let prompt: OwnedObjectPath = read(&answer)?;

            self.prompted(&prompt).await
        })
    }

    async fn asked<T: Serialize + DynamicType>(
        &self,
        path: &OwnedObjectPath,
        interface: &str,
        method: &str,
        told: &T,
    ) -> Result<Message> {
        self.bus
            .call_method(Some(SECRETS), path.as_str(), Some(interface), method, told)
            .await
            .map_err(refused)
    }

    async fn prompted(&self, prompt: &OwnedObjectPath) -> Result<()> {
        if prompt.as_str() == NOWHERE {
            return Ok(());
        }

        let rule = MatchRule::builder()
            .msg_type(Kind::Signal)
            .interface(PROMPT)
            .member("Completed")
            .path(prompt.as_str())
            .build()
            .map_err(refused)?;
        let mut answered = MessageStream::for_match_rule(rule, &self.bus, None)
            .await
            .map_err(refused)?;

        self.asked(prompt, PROMPT, "Prompt", &("",)).await?;

        let message = poll_fn(|context| Pin::new(&mut answered).poll_next(context))
            .await
            .ok_or(Error::Dismissed)?
            .map_err(refused)?;
        let (is_dismissed, _): (bool, OwnedVariant) = read(&message)?;

        if is_dismissed {
            return Err(Error::Dismissed);
        }

        Ok(())
    }
}

fn read<T: DeserializeOwned + Type>(message: &Message) -> Result<T> {
    message.body().deserialize().map_err(|_| Error::Garbled)
}

fn not_there(source: zbus::Error) -> Error {
    Error::NotThere {
        source: Box::new(source),
    }
}

fn refused(source: zbus::Error) -> Error {
    Error::Refused {
        source: Box::new(source),
    }
}
