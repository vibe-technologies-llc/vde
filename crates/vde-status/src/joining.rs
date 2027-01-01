use std::{
    collections::HashMap,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    thread,
};

use vde_core::Secret;
use zbus::{Connection, ObjectPath, OwnedObjectPath, Variant, block_on};

use crate::{
    address::Domain,
    around::{
        ACCOUNT, Lock, Nearby, NotJoined, OF_THE_AIR, SECURITY, antennas, joined_anew, said_of,
    },
    network::{MANAGER, MANAGER_AT},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    Peap(Secret),
    TtlsPap(Secret),
    TtlsMschapv2(Secret),
    Certificate {
        certificate: PathBuf,
        key: PathBuf,
        key_password: Secret,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Server {
    System(Domain),
    Own {
        authority: PathBuf,
        domain: Option<Domain>,
    },
    Unchecked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub identity: String,
    pub anonymous: String,
    pub way: Way,
    pub server: Server,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Protection {
    Open,
    Password(Secret),
    Account(Box<Login>),
    AccountWithLongKeys(Box<Login>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joining {
    pub name: String,
    pub seen: Option<Box<Nearby>>,
    pub protection: Protection,
}

type Made<'a> = HashMap<&'static str, HashMap<&'static str, Variant<'a>>>;

impl Joining {
    pub fn join(self, ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        thread::spawn(move || {
            ended(block_on(async {
                let connection = Connection::system().await?;

                self.joined_over(&connection).await
            }));
        });
    }

    pub(crate) async fn joined_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        let (device, point) = match &self.seen {
            Some(seen) => (seen.device.clone(), seen.point.clone()),

            None => {
                let manager = said_of(connection, MANAGER_AT, MANAGER).await?;
                let device = antennas(connection, &manager)
                    .await
                    .into_iter()
                    .next()
                    .ok_or(NotJoined::NoAntenna)?;
                let nowhere = ObjectPath::try_from("/")?;

                (device, OwnedObjectPath::from(nowhere))
            }
        };

        joined_anew(connection, &self.settings()?, (&device, &point), &self.name).await
    }

    fn settings(&self) -> Result<Made<'_>, NotJoined> {
        const WITH_LONG_KEYS: &str = "wpa-eap-suite-b-192";

        let ssid = self
            .seen
            .as_ref()
            .map_or_else(|| self.name.clone().into_bytes(), |seen| seen.ssid.clone());
        let mut air = HashMap::from([("ssid", Variant::from(ssid))]);

        if self.seen.is_none() {
            air.insert("hidden", Variant::from(true));
        }

        let mut settings = HashMap::from([
            (
                "connection",
                HashMap::from([("id", Variant::from(self.name.as_str()))]),
            ),
            (OF_THE_AIR, air),
        ]);

        let way = match &self.protection {
            Protection::Open => return Ok(settings),
            Protection::Password(_) => "wpa-psk",
            Protection::AccountWithLongKeys(_) => WITH_LONG_KEYS,

            Protection::Account(_) => match self.seen.as_ref().map(|seen| seen.lock) {
                Some(Lock::StrongAccount) => WITH_LONG_KEYS,
                _ => "wpa-eap",
            },
        };
        let mut security = HashMap::from([("key-mgmt", Variant::from(way))]);

        match &self.protection {
            Protection::Open => {}

            Protection::Password(password) => {
                security.insert("psk", Variant::from(password.reveal()));
            }

            Protection::Account(login) | Protection::AccountWithLongKeys(login) => {
                settings.insert(ACCOUNT, login.settings());
            }
        }

        settings.insert(SECURITY, security);
        Ok(settings)
    }
}

impl Login {
    fn settings(&self) -> HashMap<&'static str, Variant<'_>> {
        const NOT_NEEDED: u32 = 4;

        let mut login = HashMap::from([("identity", Variant::from(self.identity.as_str()))]);
        let (method, inner) = match &self.way {
            Way::Peap(password) => ("peap", Some(("mschapv2", password))),
            Way::TtlsPap(password) => ("ttls", Some(("pap", password))),
            Way::TtlsMschapv2(password) => ("ttls", Some(("mschapv2", password))),
            Way::Certificate { .. } => ("tls", None),
        };

        login.insert("eap", Variant::from(vec![method]));

        if !self.anonymous.is_empty() {
            login.insert("anonymous-identity", Variant::from(self.anonymous.as_str()));
        }

        if let Some((inner, password)) = inner {
            login.insert("phase2-auth", Variant::from(inner));
            login.insert("password", Variant::from(password.reveal()));
        }

        if let Way::Certificate {
            certificate,
            key,
            key_password,
        } = &self.way
        {
            login.insert("client-cert", Variant::from(as_a_file(certificate)));
            login.insert("private-key", Variant::from(as_a_file(key)));

            if key_password.is_empty() {
                login.insert("private-key-password-flags", Variant::from(NOT_NEEDED));
            } else {
                login.insert("private-key-password", Variant::from(key_password.reveal()));
            }
        }

        let domain = match &self.server {
            Server::System(domain) => {
                login.insert("system-ca-certs", Variant::from(true));
                Some(domain)
            }

            Server::Own { authority, domain } => {
                login.insert("ca-cert", Variant::from(as_a_file(authority)));
                domain.as_ref()
            }

            Server::Unchecked => None,
        };

        if let Some(domain) = domain {
            login.insert("domain-suffix-match", Variant::from(domain.name()));
        }

        login
    }
}

fn as_a_file(path: &Path) -> Vec<u8> {
    const SCHEME: &[u8] = b"file://";

    [SCHEME, path.as_os_str().as_bytes(), &[0]].concat()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vde_core::Secret;
    use zbus::block_on;

    use super::{Joining, Login, Protection, Server, Way};
    use crate::{
        address::Domain,
        around::{
            Around, Lock, Nearby, NotJoined,
            tests::{Done, Settings, WORKS, reached},
        },
    };

    fn told(settings: &Settings, group: &str, key: &str) -> Option<String> {
        String::try_from(settings.get(group)?.get(key)?.clone()).ok()
    }

    fn bytes(settings: &Settings, group: &str, key: &str) -> Option<Vec<u8>> {
        Vec::try_from(settings.get(group)?.get(key)?.clone()).ok()
    }

    fn hidden(protection: Protection) -> Joining {
        Joining {
            name: "Cellar".to_owned(),
            seen: None,
            protection,
        }
    }

    fn login(way: Way, server: Server) -> Protection {
        Protection::Account(Box::new(Login {
            identity: "person@example.edu".to_owned(),
            anonymous: "anonymous@example.edu".to_owned(),
            way,
            server,
        }))
    }

    fn peap(server: Server) -> Protection {
        login(Way::Peap(Secret::of(WORKS)), server)
    }

    fn domain() -> Domain {
        Domain::of_a_server("radius.example.edu").unwrap()
    }

    fn sent(protection: Protection) -> Settings {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let _ = block_on(hidden(protection).joined_over(&client));
        let added = done.added.lock();

        added[0].clone()
    }

    #[test]
    fn a_hidden_network_is_marked_hidden_and_joined_with_its_password() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        block_on(hidden(Protection::Password(Secret::of(WORKS))).joined_over(&client)).unwrap();

        let added = done.added.lock();
        let settings = &added[0];

        assert_eq!(
            bytes(settings, "802-11-wireless", "ssid").unwrap(),
            b"Cellar"
        );
        assert_eq!(
            bool::try_from(settings["802-11-wireless"]["hidden"].clone()),
            Ok(true)
        );
        assert_eq!(
            told(settings, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-psk")
        );
        assert_eq!(*done.events.lock(), [format!("add:{WORKS}")]);
        assert!(!settings.contains_key("802-1x"));
    }

    #[test]
    fn an_open_hidden_network_has_no_security_and_one_that_turns_away_is_not_kept() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        let outcome = block_on(hidden(Protection::Open).joined_over(&client));

        assert!(matches!(outcome, Err(NotJoined::TurnedAway { name }) if name == "Cellar"));
        assert_eq!(*done.events.lock(), ["add:", "deleted:new"]);
        assert!(!done.added.lock()[0].contains_key("802-11-wireless-security"));
    }

    #[test]
    fn a_network_with_an_account_checks_the_server_by_the_certificates_of_the_system() {
        let settings = sent(peap(Server::System(domain())));
        let of = |key| told(&settings, "802-1x", key);

        assert_eq!(
            told(&settings, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-eap")
        );
        assert_eq!(
            Vec::<String>::try_from(settings["802-1x"]["eap"].clone()).unwrap(),
            ["peap"]
        );
        assert_eq!(of("identity").as_deref(), Some("person@example.edu"));
        assert_eq!(
            of("anonymous-identity").as_deref(),
            Some("anonymous@example.edu")
        );
        assert_eq!(of("phase2-auth").as_deref(), Some("mschapv2"));
        assert_eq!(of("password").as_deref(), Some(WORKS));
        assert_eq!(
            bool::try_from(settings["802-1x"]["system-ca-certs"].clone()),
            Ok(true)
        );
        assert_eq!(
            of("domain-suffix-match").as_deref(),
            Some("radius.example.edu")
        );
    }

    #[test]
    fn a_certificate_of_ones_own_checks_the_server_without_the_system() {
        let settings = sent(peap(Server::Own {
            authority: PathBuf::from("/home/x/eduroam.pem"),
            domain: Some(domain()),
        }));

        assert_eq!(
            bytes(&settings, "802-1x", "ca-cert").unwrap(),
            b"file:///home/x/eduroam.pem\0"
        );
        assert!(!settings["802-1x"].contains_key("system-ca-certs"));
        assert_eq!(
            told(&settings, "802-1x", "domain-suffix-match").as_deref(),
            Some("radius.example.edu")
        );
    }

    #[test]
    fn only_a_server_that_was_said_to_go_unchecked_goes_unchecked() {
        let checks = ["system-ca-certs", "ca-cert", "domain-suffix-match"];
        let unchecked = sent(peap(Server::Unchecked));

        assert!(
            checks
                .iter()
                .all(|key| !unchecked["802-1x"].contains_key(*key))
        );

        for server in [
            Server::System(domain()),
            Server::Own {
                authority: PathBuf::from("/a.pem"),
                domain: None,
            },
        ] {
            let checked = sent(peap(server));

            assert!(
                checked["802-1x"].contains_key("system-ca-certs")
                    || checked["802-1x"].contains_key("ca-cert")
            );
        }
    }

    #[test]
    fn the_ways_in_are_said_as_network_manager_says_them() {
        let password = || Secret::of(WORKS);

        for (way, method, inner) in [
            (Way::Peap(password()), "peap", "mschapv2"),
            (Way::TtlsPap(password()), "ttls", "pap"),
            (Way::TtlsMschapv2(password()), "ttls", "mschapv2"),
        ] {
            let settings = sent(login(way, Server::System(domain())));

            assert_eq!(
                Vec::<String>::try_from(settings["802-1x"]["eap"].clone()).unwrap(),
                [method]
            );
            assert_eq!(
                told(&settings, "802-1x", "phase2-auth").as_deref(),
                Some(inner)
            );
        }
    }

    #[test]
    fn a_certificate_of_the_person_is_given_with_its_key() {
        let way = |key_password| Way::Certificate {
            certificate: PathBuf::from("/c.pem"),
            key: PathBuf::from("/k.pem"),
            key_password,
        };
        let settings = sent(login(way(Secret::of(WORKS)), Server::System(domain())));

        assert_eq!(
            Vec::<String>::try_from(settings["802-1x"]["eap"].clone()).unwrap(),
            ["tls"]
        );
        assert_eq!(
            bytes(&settings, "802-1x", "private-key").unwrap(),
            b"file:///k.pem\0"
        );
        assert_eq!(
            bytes(&settings, "802-1x", "client-cert").unwrap(),
            b"file:///c.pem\0"
        );
        assert_eq!(
            told(&settings, "802-1x", "private-key-password").as_deref(),
            Some(WORKS)
        );
        assert!(!settings["802-1x"].contains_key("password"));
        assert!(!settings["802-1x"].contains_key("phase2-auth"));

        let open = sent(login(way(Secret::default()), Server::System(domain())));

        assert_eq!(
            u32::try_from(open["802-1x"]["private-key-password-flags"].clone()),
            Ok(4)
        );
    }

    #[test]
    fn a_network_with_an_account_that_is_seen_is_joined_where_it_is() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let around = block_on(Around::read(&client)).unwrap();
        let work = around
            .networks
            .iter()
            .find(|nearby| nearby.name == "Work")
            .unwrap();
        let joining = Joining {
            name: "Work".to_owned(),
            seen: Some(Box::new(work.clone())),
            protection: peap(Server::System(domain())),
        };

        block_on(joining.joined_over(&client)).unwrap();

        assert!(!done.added.lock()[0]["802-11-wireless"].contains_key("hidden"));
    }

    #[test]
    fn a_network_with_keys_of_192_bits_is_joined_as_one() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let joining = Joining {
            name: "Vault".to_owned(),
            seen: Some(Box::new(Nearby::unknown("Vault", 80, Lock::StrongAccount))),
            protection: login(
                Way::Certificate {
                    certificate: PathBuf::from("/c.pem"),
                    key: PathBuf::from("/k.pem"),
                    key_password: Secret::of(WORKS),
                },
                Server::System(domain()),
            ),
        };

        block_on(joining.joined_over(&client)).unwrap();

        let added = done.added.lock();

        assert_eq!(
            told(&added[0], "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-eap-suite-b-192")
        );
        assert_eq!(
            Vec::<String>::try_from(added[0]["802-1x"]["eap"].clone()).unwrap(),
            ["tls"]
        );
    }

    #[test]
    fn a_hidden_network_with_keys_of_192_bits_is_joined_as_the_person_says_it_is() {
        let certificate = Way::Certificate {
            certificate: PathBuf::from("/c.pem"),
            key: PathBuf::from("/k.pem"),
            key_password: Secret::of(WORKS),
        };
        let Protection::Account(login) = login(certificate, Server::System(domain())) else {
            panic!("an account");
        };

        let settings = sent(Protection::AccountWithLongKeys(login));

        assert_eq!(
            told(&settings, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-eap-suite-b-192")
        );
        assert_eq!(
            bool::try_from(settings["802-11-wireless"]["hidden"].clone()),
            Ok(true)
        );
        assert_eq!(
            Vec::<String>::try_from(settings["802-1x"]["eap"].clone()).unwrap(),
            ["tls"]
        );
    }

    #[test]
    fn neither_a_refusal_nor_what_is_shown_of_a_joining_says_the_password() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        *done.refuses.lock() = Some("no");

        let joining = hidden(peap(Server::System(domain())));
        let outcome = block_on(joining.joined_over(&client));

        assert!(matches!(outcome, Err(NotJoined::NotAllowed)));
        assert!(!format!("{joining:?} {outcome:?}").contains(WORKS));
    }
}
