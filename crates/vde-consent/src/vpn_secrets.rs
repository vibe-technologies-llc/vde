use vde_core::Secret;
use vde_secrets_client::{Attributes, Client, Error};
use vde_status::{KeepsVpnSecrets, KeyringStayedClosed, VpnSecret};

use crate::words;

const UUID: &str = "connection-uuid";
const SETTING: (&str, &str) = ("setting-name", "vpn");

pub struct InTheKeyring;

impl KeepsVpnSecrets for InTheKeyring {
    fn kept(
        &self,
        secret: &VpnSecret,
        may_ask: bool,
    ) -> Result<Option<Secret>, KeyringStayedClosed> {
        found(secret, may_ask).map_err(|error| {
            eprintln!("vde-consent: the keyring gives no password of a VPN: {error}");
            KeyringStayedClosed
        })
    }

    fn keeps(&self, secret: &VpnSecret, value: &Secret) {
        let label = words::vpn_password_of(&secret.tunnel);
        let kept =
            Client::here().and_then(|client| client.keeps(label, attributes_of(secret), value));

        if let Err(error) = kept {
            eprintln!("vde-consent: the password of a VPN is not kept: {error}");
        }
    }

    fn forgets(&self, uuid: &str) {
        if let Err(error) = forgotten(uuid) {
            eprintln!("vde-consent: the passwords of a VPN are not forgotten: {error}");
        }
    }
}

fn found(secret: &VpnSecret, may_ask: bool) -> Result<Option<Secret>, Error> {
    let client = Client::here()?;
    let wanted = attributes_of(secret);

    let items = if may_ask {
        client.found(&wanted)?
    } else {
        client.found_open(&wanted)?
    };

    items
        .first()
        .map(|item| client.value_of(item))
        .transpose()
        .map(|value| value.filter(|value| !value.is_empty()))
}

fn forgotten(uuid: &str) -> Result<(), Error> {
    let client = Client::here()?;
    let of_the_tunnel = attributes([SETTING, (UUID, uuid)]);

    client
        .found(&of_the_tunnel)?
        .iter()
        .try_for_each(|item| client.forgets(item))
}

fn attributes_of(secret: &VpnSecret) -> Attributes {
    const SCHEMA: (&str, &str) = ("xdg:schema", "org.freedesktop.NetworkManager.Connection");

    attributes([
        SCHEMA,
        SETTING,
        (UUID, &secret.uuid),
        ("setting-key", &secret.key),
    ])
}

fn attributes<const MANY: usize>(told: [(&str, &str); MANY]) -> Attributes {
    told.into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_status::VpnSecret;

    use super::attributes_of;

    #[test]
    fn a_password_is_kept_where_other_desktops_look_for_it() {
        let mut named: Vec<(String, String)> = attributes_of(&VpnSecret {
            uuid: "6f0c1c55".to_owned(),
            tunnel: "Office".to_owned(),
            key: "password".to_owned(),
        })
        .into_iter()
        .collect();

        named.sort_unstable();

        assert_eq!(
            named,
            [
                ("connection-uuid", "6f0c1c55"),
                ("setting-key", "password"),
                ("setting-name", "vpn"),
                ("xdg:schema", "org.freedesktop.NetworkManager.Connection"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
        );
    }
}
