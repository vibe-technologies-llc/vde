use std::{collections::HashMap, thread};

use vde_core::Secret;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant, block_on};

use crate::{
    around::{KEPT, Settings, Tunnel},
    network::MANAGER,
    profile::put,
    said::{Said, taken},
    served::{NotDone, answered},
};

const CONNECTION: &str = "connection";
const VPN: &str = "vpn";
const DATA: &str = "data";
const SECRETS: &str = "secrets";
const REMOTE: &str = "remote";
const PORT: &str = "port";
const PROTO_TCP: &str = "proto-tcp";
const CONNECTION_TYPE: &str = "connection-type";
const USERNAME: &str = "username";
const PASSWORD: &str = "password";
const PASSWORD_FLAGS: &str = "password-flags";

type Words = HashMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptOpenVpn {
    pub name: String,
    pub servers: Vec<String>,
    pub port: u16,
    pub is_over_tcp: bool,
    pub wants_a_name: bool,
    pub username: String,
    pub keeps_the_password: bool,
    kept: OwnedObjectPath,
}

#[derive(Debug, Default)]
pub enum PasswordChange {
    #[default]
    AsItIs,
    Becomes(Secret),
    AskedEachTime,
}

#[derive(Debug, Default)]
pub struct OpenVpnChange {
    pub name: String,
    pub servers: Vec<String>,
    pub port: u16,
    pub is_over_tcp: bool,
    pub username: String,
    pub password: PasswordChange,
}

impl KeptOpenVpn {
    pub fn unknown(name: impl Into<String>, servers: Vec<String>) -> Self {
        Self {
            name: name.into(),
            servers,
            ..Self::default()
        }
    }

    pub fn save(
        self,
        change: OpenVpnChange,
        told: impl FnOnce(Result<Self, NotDone>) + Send + 'static,
    ) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.saved_over(&connection, &change).await
            }));
        });
    }

    pub fn use_now(self, told: impl FnOnce(Result<(), crate::NotJoined>) + Send + 'static) {
        Tunnel::kept_at(self.name, self.kept).open_or_close(told);
    }

    pub(crate) async fn read_over(
        connection: &Connection,
        kept: &OwnedObjectPath,
    ) -> Result<Self, NotDone> {
        const NOT_SAVED: u32 = 0x2;
        const NOT_NEEDED: u32 = 0x4;

        let settings = settings_at(connection, kept).await?;
        let nothing = Said::new();

        let group = |name: &str| settings.get(name).unwrap_or(&nothing);
        let data: Words = taken(group(VPN), DATA).unwrap_or_default();
        let said = |key: &str| data.get(key).cloned().unwrap_or_default();
        let flags: u32 = said(PASSWORD_FLAGS).parse().unwrap_or(0);

        Ok(Self {
            name: taken(group(CONNECTION), "id").unwrap_or_default(),
            servers: said(REMOTE)
                .split([',', ' '])
                .filter(|server| !server.is_empty())
                .map(str::to_owned)
                .collect(),
            port: said(PORT).parse().unwrap_or(0),
            is_over_tcp: said(PROTO_TCP) == "yes",
            wants_a_name: matches!(said(CONNECTION_TYPE).as_str(), "password" | "password-tls"),
            username: said(USERNAME),
            keeps_the_password: flags & (NOT_SAVED | NOT_NEEDED) == 0,
            kept: kept.clone(),
        })
    }

    pub(crate) async fn saved_over(
        &self,
        connection: &Connection,
        change: &OpenVpnChange,
    ) -> Result<Self, NotDone> {
        const TO_DISK: u32 = 1;
        const STORED: &str = "0";
        const NOT_SAVED: &str = "2";

        let mut settings = settings_at(connection, &self.kept).await?;
        let secrets = secrets_at(connection, &self.kept).await?;
        let nothing = Said::new();

        let mut kept_secrets: Words =
            taken(secrets.get(VPN).unwrap_or(&nothing), SECRETS).unwrap_or_default();
        let about = settings.entry(CONNECTION.to_owned()).or_default();

        put(about, "id", change.name.as_str())?;

        let vpn = settings.entry(VPN.to_owned()).or_default();
        let mut data: Words = taken(vpn, DATA).unwrap_or_default();

        let mut says = |key: &str, value: Option<String>| match value {
            Some(value) => {
                data.insert(key.to_owned(), value);
            }

            None => {
                data.remove(key);
            }
        };

        says(REMOTE, Some(change.servers.join(", ")));
        says(PORT, (change.port > 0).then(|| change.port.to_string()));
        says(PROTO_TCP, change.is_over_tcp.then(|| "yes".to_owned()));

        if self.wants_a_name {
            says(
                USERNAME,
                Some(change.username.clone()).filter(|name| !name.is_empty()),
            );
        }

        match &change.password {
            PasswordChange::AsItIs => {}

            PasswordChange::Becomes(password) => {
                says(PASSWORD_FLAGS, Some(STORED.to_owned()));
                kept_secrets.insert(PASSWORD.to_owned(), password.reveal().to_owned());
            }

            PasswordChange::AskedEachTime => {
                says(PASSWORD_FLAGS, Some(NOT_SAVED.to_owned()));
                kept_secrets.remove(PASSWORD);
            }
        }

        put(vpn, DATA, data)?;

        if !kept_secrets.is_empty() {
            put(vpn, SECRETS, kept_secrets)?;
        }

        let nothing: HashMap<&str, Variant<'_>> = HashMap::new();

        answered::<_, HashMap<String, OwnedVariant>>(
            connection,
            (MANAGER, self.kept.as_str(), KEPT),
            "Update2",
            &(&settings, TO_DISK, nothing),
        )
        .await?;
        drop(settings);

        Self::read_over(connection, &self.kept).await
    }
}

impl Tunnel {
    pub fn read_openvpn(self, told: impl FnOnce(Result<KeptOpenVpn, NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                KeptOpenVpn::read_over(&connection, self.kept()).await
            }));
        });
    }
}

async fn settings_at(connection: &Connection, kept: &OwnedObjectPath) -> Result<Settings, NotDone> {
    answered(
        connection,
        (MANAGER, kept.as_str(), KEPT),
        "GetSettings",
        &(),
    )
    .await?
    .ok_or(NotDone::NoService)
}

async fn secrets_at(connection: &Connection, kept: &OwnedObjectPath) -> Result<Settings, NotDone> {
    answered(
        connection,
        (MANAGER, kept.as_str(), KEPT),
        "GetSecrets",
        &(VPN,),
    )
    .await?
    .ok_or(NotDone::NoService)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use vde_core::Secret;
    use zbus::{Connection, OwnedObjectPath, block_on};

    use super::{KeptOpenVpn, OpenVpnChange, PasswordChange, Words};
    use crate::{
        around::tests::{Done, openvpn_tunnel, reached},
        said::taken,
    };

    fn read(client: &Connection, path: &OwnedObjectPath) -> KeptOpenVpn {
        block_on(KeptOpenVpn::read_over(client, path)).unwrap()
    }

    fn unchanged(read: &KeptOpenVpn) -> OpenVpnChange {
        OpenVpnChange {
            name: read.name.clone(),
            servers: read.servers.clone(),
            port: read.port,
            is_over_tcp: read.is_over_tcp,
            username: read.username.clone(),
            password: PasswordChange::AsItIs,
        }
    }

    #[test]
    fn a_tunnel_is_read_and_saved_with_what_was_not_changed_and_its_password() {
        let done = Done::default();
        let (client, server, ..) = reached(&done);

        let path = openvpn_tunnel(&server, &done);
        let before = read(&client, &path);

        assert_eq!(
            before,
            KeptOpenVpn {
                name: "Work".to_owned(),
                servers: vec!["one.example.com".to_owned(), "two.example.com".to_owned()],
                port: 443,
                is_over_tcp: true,
                wants_a_name: true,
                username: "nora".to_owned(),
                keeps_the_password: true,
                kept: path.clone(),
            }
        );

        let mut change = unchanged(&before);

        change.name = "Office".to_owned();
        change.servers = vec!["three.example.com".to_owned()];
        change.port = 0;
        change.is_over_tcp = false;

        let after = block_on(before.saved_over(&client, &change)).unwrap();

        assert_eq!(
            (after.name.as_str(), after.port, after.is_over_tcp),
            ("Office", 0, false)
        );
        assert_eq!(after.servers, ["three.example.com"]);

        let (sent, _) = done.updated.lock()[0].clone();
        let data: Words = taken(&sent["vpn"], "data").unwrap();
        let secrets: Words = taken(&sent["vpn"], "secrets").unwrap();

        assert_eq!(data["ca"], "/a/ca.pem");
        assert!(!data.contains_key("port") && !data.contains_key("proto-tcp"));
        assert_eq!(secrets["password"], "kept secret");
    }

    #[test]
    fn a_password_is_replaced_or_asked_for_each_time() {
        let done = Done::default();
        let (client, server, ..) = reached(&done);

        let path = openvpn_tunnel(&server, &done);
        let before = read(&client, &path);
        let mut change = unchanged(&before);

        change.password = PasswordChange::Becomes(Secret::of("new one"));

        let replaced = block_on(before.saved_over(&client, &change)).unwrap();
        let (sent, _) = done.updated.lock()[0].clone();
        let secrets: Words = taken(&sent["vpn"], "secrets").unwrap();

        assert!(replaced.keeps_the_password);
        assert_eq!(secrets["password"], "new one");

        change.password = PasswordChange::AskedEachTime;

        let asked = block_on(replaced.saved_over(&client, &change)).unwrap();
        let (sent, _) = done.updated.lock()[1].clone();
        let secrets: Option<HashMap<String, String>> = taken(&sent["vpn"], "secrets");

        assert!(!asked.keeps_the_password);
        assert_eq!(secrets, None);
    }
}
