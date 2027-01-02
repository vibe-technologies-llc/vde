use std::{collections::HashMap, sync::Arc};

use parking_lot::Mutex;
use vde_core::Secret;
use vde_secrets_client::{Attributes, Client, Error, Result};

type Name = (String, String, String);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Known {
    #[default]
    Missing,
    Kept,
    UntilTheAppCloses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeping {
    InTheKeyring,
    UntilTheAppCloses,
}

pub trait Keyring: Send + Sync {
    fn is_there(&self) -> bool;
    fn knows(&self, wanted: &Attributes) -> Result<bool>;
    fn value(&self, wanted: &Attributes) -> Result<Option<Secret>>;
    fn keeps(&self, label: String, attributes: Attributes, value: &Secret) -> Result<()>;
    fn forgets(&self, wanted: &Attributes) -> Result<()>;
}

#[derive(Clone)]
pub struct Keys {
    application: &'static str,
    keyring: Arc<dyn Keyring>,
    for_now: Arc<Mutex<HashMap<Name, Secret>>>,
}

struct OfThePerson;

#[cfg(any(test, feature = "stand-in"))]
#[derive(Default)]
pub struct InMemory {
    pub is_missing: bool,
    pub kept: Mutex<Vec<(Attributes, Secret)>>,
}

impl Keys {
    pub fn of_the_person(application: &'static str) -> Self {
        Self::in_a(application, Arc::new(OfThePerson))
    }

    pub fn in_a(application: &'static str, keyring: Arc<dyn Keyring>) -> Self {
        Self {
            application,
            keyring,
            for_now: Arc::default(),
        }
    }

    pub fn known(&self, service: &str, secret: &str, hosts: &[String]) -> Known {
        let name = name_of(service, secret, hosts);

        if self.for_now.lock().contains_key(&name) {
            return Known::UntilTheAppCloses;
        }

        match self.keyring.knows(&self.attributes(&name)) {
            Ok(true) => Known::Kept,
            Ok(false) | Err(_) => Known::Missing,
        }
    }

    pub fn value(&self, service: &str, secret: &str, hosts: &[String]) -> Result<Option<Secret>> {
        let name = name_of(service, secret, hosts);

        if let Some(value) = self.for_now.lock().get(&name) {
            return Ok(Some(value.clone()));
        }

        match self.keyring.value(&self.attributes(&name)) {
            Err(Error::NotThere { .. }) => Ok(None),
            other => other,
        }
    }

    pub fn keeps(
        &self,
        label: String,
        (service, secret, hosts): (&str, &str, &[String]),
        value: &Secret,
    ) -> Result<Keeping> {
        let name = name_of(service, secret, hosts);

        match self.keyring.keeps(label, self.attributes(&name), value) {
            Ok(()) => {
                self.for_now.lock().remove(&name);
                Ok(Keeping::InTheKeyring)
            }

            Err(Error::NotThere { .. }) => {
                self.for_now.lock().insert(name, value.clone());
                Ok(Keeping::UntilTheAppCloses)
            }

            Err(error) => Err(error),
        }
    }

    pub fn forgets(&self, service: &str) -> Result<()> {
        self.for_now
            .lock()
            .retain(|(known, ..), _| known != service);

        let wanted = [
            ("application".to_owned(), self.application.to_owned()),
            ("service".to_owned(), service.to_owned()),
        ]
        .into();

        match self.keyring.forgets(&wanted) {
            Err(Error::NotThere { .. }) => Ok(()),
            other => other,
        }
    }

    pub fn has_a_keyring(&self) -> bool {
        self.keyring.is_there()
    }

    fn attributes(&self, (service, secret, hosts): &Name) -> Attributes {
        const SCHEMA: &str = "org.freedesktop.Secret.Generic";

        [
            ("xdg:schema", SCHEMA),
            ("application", self.application),
            ("service", service),
            ("secret", secret),
            ("hosts", hosts),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
    }
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Keys of {}", self.application)
    }
}

impl Keyring for OfThePerson {
    fn is_there(&self) -> bool {
        Client::here().is_ok()
    }

    fn knows(&self, wanted: &Attributes) -> Result<bool> {
        Client::here()?.knows(wanted)
    }

    fn value(&self, wanted: &Attributes) -> Result<Option<Secret>> {
        let keyring = Client::here()?;

        keyring
            .found(wanted)?
            .first()
            .map(|item| keyring.value_of(item))
            .transpose()
    }

    fn keeps(&self, label: String, attributes: Attributes, value: &Secret) -> Result<()> {
        Client::here()?.keeps(label, attributes, value)
    }

    fn forgets(&self, wanted: &Attributes) -> Result<()> {
        let keyring = Client::here()?;

        if !keyring.knows(wanted)? {
            return Ok(());
        }

        for item in keyring.found(wanted)? {
            keyring.forgets(&item)?;
        }

        Ok(())
    }
}

#[cfg(any(test, feature = "stand-in"))]
impl InMemory {
    fn reached(&self) -> Result<()> {
        if self.is_missing {
            return Err(Error::NotThere {
                source: Box::new(std::io::Error::from(std::io::ErrorKind::NotFound).into()),
            });
        }

        Ok(())
    }

    fn fits(known: &Attributes, wanted: &Attributes) -> bool {
        wanted
            .iter()
            .all(|(name, value)| known.get(name) == Some(value))
    }
}

#[cfg(any(test, feature = "stand-in"))]
impl Keyring for InMemory {
    fn is_there(&self) -> bool {
        !self.is_missing
    }

    fn knows(&self, wanted: &Attributes) -> Result<bool> {
        Ok(self.value(wanted)?.is_some())
    }

    fn value(&self, wanted: &Attributes) -> Result<Option<Secret>> {
        self.reached()?;

        Ok(self
            .kept
            .lock()
            .iter()
            .find(|(known, _)| Self::fits(known, wanted))
            .map(|(_, value)| value.clone()))
    }

    fn keeps(&self, _label: String, attributes: Attributes, value: &Secret) -> Result<()> {
        self.reached()?;

        let mut kept = self.kept.lock();

        kept.retain(|(known, _)| *known != attributes);
        kept.push((attributes, value.clone()));
        Ok(())
    }

    fn forgets(&self, wanted: &Attributes) -> Result<()> {
        self.reached()?;
        self.kept
            .lock()
            .retain(|(known, _)| !Self::fits(known, wanted));
        Ok(())
    }
}

fn name_of(service: &str, secret: &str, hosts: &[String]) -> Name {
    (service.to_owned(), secret.to_owned(), hosts.join(" "))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_core::Secret;

    use super::{InMemory, Keeping, Keys, Known};

    fn hosts(all: &[&str]) -> Vec<String> {
        all.iter().map(|host| (*host).to_owned()).collect()
    }

    #[test]
    fn a_key_is_not_given_to_a_file_that_names_other_servers() {
        let keys = Keys::in_a("vde-test", Arc::new(InMemory::default()));
        let before = hosts(&["api.one.example"]);
        let after = hosts(&["api.one.example", "api.two.example"]);

        assert_eq!(
            keys.keeps(
                "One".to_owned(),
                ("one", "key", &before),
                &Secret::of("tern")
            )
            .unwrap(),
            Keeping::InTheKeyring
        );
        assert_eq!(keys.known("one", "key", &before), Known::Kept);
        assert_eq!(keys.known("one", "key", &after), Known::Missing);
        assert!(keys.value("one", "key", &after).unwrap().is_none());

        keys.forgets("one").unwrap();

        assert_eq!(keys.known("one", "key", &before), Known::Missing);
    }

    #[test]
    fn without_a_keyring_a_key_is_known_until_the_app_closes() {
        let missing = || {
            Keys::in_a(
                "vde-test",
                Arc::new(InMemory {
                    is_missing: true,
                    ..InMemory::default()
                }),
            )
        };
        let keys = missing();
        let hosts = hosts(&["one.example"]);

        assert_eq!(
            keys.keeps(String::new(), ("one", "key", &hosts), &Secret::of("tern"))
                .unwrap(),
            Keeping::UntilTheAppCloses
        );
        assert_eq!(keys.known("one", "key", &hosts), Known::UntilTheAppCloses);
        assert_eq!(
            keys.value("one", "key", &hosts).unwrap(),
            Some(Secret::of("tern"))
        );
        assert!(missing().value("one", "key", &hosts).unwrap().is_none());
    }
}
