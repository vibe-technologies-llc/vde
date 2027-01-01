use vde_core::Secret;
use vde_secrets_client::{Attributes, Client, Result};

use crate::words;

const SCHEMA: (&str, &str) = ("xdg:schema", "org.gnome.keyring.NetworkPassword");
const PROTOCOL: (&str, &str) = ("protocol", "https");
const OURS: (&str, &str) = ("application", "vde-fetch");
const SERVER: &str = "server";
const USER: &str = "user";

pub fn sign_in_of(host: &str) -> Option<vde_fetching::SignIn> {
    match found(host) {
        Ok(found) => found.map(|(user, password)| vde_fetching::SignIn::Password {
            user,
            password: vde_fetching::Secret::new(password.reveal()),
        }),

        Err(error) => {
            eprintln!("vde-fetch: the keyring was not asked: {error}");
            None
        }
    }
}

pub fn keeps(host: &str, user: &str, password: &Secret) {
    let mut attributes = of_the_host(host);

    attributes.insert(USER.to_owned(), user.to_owned());

    let kept = Client::here()
        .and_then(|keyring| keyring.keeps(words::kept_password(host, user), attributes, password));

    if let Err(error) = kept {
        eprintln!("vde-fetch: the sign-in was not kept: {error}");
    }
}

pub fn forgets(host: &str) {
    let forgotten = Client::here().and_then(|keyring| {
        for item in keyring.found(&of_the_host(host))? {
            keyring.forgets(&item)?;
        }

        Ok(())
    });

    if let Err(error) = forgotten {
        eprintln!("vde-fetch: the wrong sign-in was not forgotten: {error}");
    }
}

fn found(host: &str) -> Result<Option<(String, Secret)>> {
    let keyring = Client::here()?;
    let Some(item) = keyring.found(&of_the_host(host))?.into_iter().next() else {
        return Ok(None);
    };

    let user = keyring
        .attributes_of(&item)?
        .remove(USER)
        .unwrap_or_default();

    Ok(Some((user, keyring.value_of(&item)?)))
}

fn of_the_host(host: &str) -> Attributes {
    [SCHEMA, PROTOCOL, OURS, (SERVER, host)]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}
