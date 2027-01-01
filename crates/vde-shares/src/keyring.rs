use std::sync::Arc;

use parking_lot::Mutex;
use vde_secrets_client::{Attributes, Client, Item};
use zbus::Connection;

use crate::{
    error::{Error, KeyringError},
    listed::Login,
    words,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub host: String,
    pub share: Option<String>,
    pub person: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Remembered {
    pub login: Login,
    item: Item,
}

#[derive(Debug)]
pub struct Keyring {
    client: Client,
}

#[derive(Clone, Debug)]
pub struct KeyringLine {
    opens: fn() -> Result<Keyring, KeyringError>,
    bus: Arc<Mutex<Option<Connection>>>,
}

#[derive(Debug)]
pub struct Knocked<T> {
    pub answer: Result<T, Error>,
    pub remembered: Option<Login>,
    pub was_wrong: bool,
}

impl Place {
    fn attributes(&self) -> Attributes {
        const SCHEMA: &str = "org.vde.files.share";

        Attributes::from([
            ("xdg:schema".to_owned(), SCHEMA.to_owned()),
            ("server".to_owned(), self.host.to_lowercase()),
        ])
    }

    fn wanted(&self) -> Attributes {
        let mut wanted = self.attributes();

        wanted.extend(
            self.person
                .clone()
                .map(|person| ("user".to_owned(), person)),
        );
        wanted
    }

    fn lowercase_share(&self) -> Option<String> {
        self.share.as_ref().map(|share| share.to_lowercase())
    }

    fn rank(&self, kept: &Attributes) -> u8 {
        match (self.lowercase_share(), kept.get("share")) {
            (Some(share), Some(kept)) if share == *kept => 0,
            (None, None) | (Some(_), None) => 1,
            _ => 2,
        }
    }
}

impl Keyring {
    pub fn here() -> Result<Self, KeyringError> {
        let client = Client::here()?;

        Ok(Self { client })
    }

    pub fn over(bus: Connection) -> Result<Self, KeyringError> {
        let client = Client::over(bus)?;

        Ok(Self { client })
    }

    pub const fn bus(&self) -> &Connection {
        self.client.bus()
    }

    pub fn remembered(&self, place: &Place) -> Result<Option<Remembered>, KeyringError> {
        self.best_of(place, self.client.found(&place.wanted())?)
    }

    pub fn remembered_if_open(&self, place: &Place) -> Result<Option<Remembered>, KeyringError> {
        self.best_of(place, self.client.found_open(&place.wanted())?)
    }

    fn best_of(&self, place: &Place, found: Vec<Item>) -> Result<Option<Remembered>, KeyringError> {
        let mut best: Option<(u8, Item, Attributes)> = None;

        for item in found {
            let attributes = self.client.attributes_of(&item)?;
            let rank = place.rank(&attributes);

            if best.as_ref().is_none_or(|(known, ..)| rank < *known) {
                best = Some((rank, item, attributes));
            }
        }

        let Some((_, item, attributes)) = best else {
            return Ok(None);
        };

        let password = self.client.value_of(&item)?;
        let name = attributes.get("user").cloned().unwrap_or_default();

        Ok(Some(Remembered {
            login: Login { name, password },
            item,
        }))
    }

    pub fn remember(&self, place: &Place, login: &Login) -> Result<(), KeyringError> {
        let mut attributes = place.attributes();

        attributes.extend(
            place
                .lowercase_share()
                .map(|share| ("share".to_owned(), share)),
        );

        for item in self.client.found(&place.attributes())? {
            if self.client.attributes_of(&item)?.get("share") == attributes.get("share") {
                self.client.forgets(&item)?;
            }
        }

        attributes.insert("user".to_owned(), login.name.clone());

        let label = match &place.share {
            Some(share) => words::kept_password_of_a_share(&place.host, share),
            None => words::kept_password_of_a_host(&place.host),
        };

        self.client.keeps(label, attributes, &login.password)?;
        Ok(())
    }

    pub fn forget(&self, remembered: &Remembered) -> Result<(), KeyringError> {
        self.client.forgets(&remembered.item)?;
        Ok(())
    }
}

impl Default for KeyringLine {
    fn default() -> Self {
        Self::opened_by(Keyring::here)
    }
}

impl KeyringLine {
    pub fn opened_by(opens: fn() -> Result<Keyring, KeyringError>) -> Self {
        Self {
            opens,
            bus: Arc::default(),
        }
    }

    pub fn keyring(&self) -> Result<Keyring, KeyringError> {
        let mut bus = self.bus.lock();

        let on_the_same_line = bus.clone().and_then(|known| Keyring::over(known).ok());

        if let Some(keyring) = on_the_same_line {
            return Ok(keyring);
        }

        let keyring = (self.opens)()?;

        *bus = Some(keyring.bus().clone());
        Ok(keyring)
    }
}

pub fn knocked<T>(
    place: &Place,
    login: &Login,
    is_typed: bool,
    keyring: impl FnOnce() -> Result<Keyring, KeyringError>,
    mut tries: impl FnMut(&Login) -> Result<T, Error>,
) -> Knocked<T> {
    let answer = tries(login);
    let as_it_was = |answer| Knocked {
        answer,
        remembered: None,
        was_wrong: false,
    };

    if is_typed || !matches!(answer, Err(Error::WantsALogin { .. })) {
        return as_it_was(answer);
    }

    let kept = keyring().and_then(|keyring| {
        keyring
            .remembered(place)
            .map(|kept| kept.map(|kept| (keyring, kept)))
    });
    let (keyring, kept) = match kept {
        Ok(Some(found)) => found,
        Ok(None) => return as_it_was(answer),

        Err(error) => {
            eprintln!("vde-files: the keyring was not asked: {error}");
            return as_it_was(answer);
        }
    };
    let answer = tries(&kept.login);
    let was_wrong = matches!(answer, Err(Error::WantsALogin { is_wrong: true, .. }));

    if was_wrong && let Err(error) = keyring.forget(&kept) {
        eprintln!("vde-files: a password that no longer works stays kept: {error}");
    }

    Knocked {
        answer,
        remembered: Some(kept.login),
        was_wrong,
    }
}
