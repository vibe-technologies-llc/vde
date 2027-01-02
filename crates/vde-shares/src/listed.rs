use std::time::Duration;

use smb2::{ClientConfig, SmbClient};
use vde_core::Secret;

use crate::{
    address::ShareKind,
    error::{Error, Result},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Login {
    pub name: String,
    pub password: Secret,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub kind: ShareKind,
    pub name: String,
    pub about: String,
}

impl Login {
    pub fn of_a_guest() -> Self {
        Self {
            name: "Guest".to_owned(),
            password: Secret::default(),
        }
    }

    pub fn domain_and_name(&self) -> (&str, &str) {
        self.name.split_once('\\').unwrap_or(("", &self.name))
    }
}

pub fn shares_of(host: &str, login: &Login) -> Result<Vec<Share>> {
    let listed = smol::block_on(async {
        SmbClient::connect(meant(host, login))
            .await?
            .list_shares()
            .await
    });
    let mut shares: Vec<Share> = listed
        .map_err(|source| Error::told_by(host, None, source))?
        .into_iter()
        .map(|share| Share {
            kind: ShareKind::Smb,
            name: share.name,
            about: share.comment,
        })
        .collect();

    shares.sort_by_cached_key(|share| share.name.to_lowercase());
    Ok(shares)
}

pub fn try_the_door(host: &str, share: &str, login: &Login) -> Result<()> {
    let opened = smol::block_on(async {
        let mut client = SmbClient::connect(meant(host, login)).await?;

        let tree = client.connect_share(share).await?;

        client.disconnect_share(&tree).await
    });

    opened.map_err(|source| Error::told_by(host, Some(share), source))
}

pub(crate) fn meant(host: &str, login: &Login) -> ClientConfig {
    const PORT: u16 = 445;
    const LONGEST: Duration = Duration::from_secs(10);

    let (domain, name) = login.domain_and_name();
    let addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{PORT}")
    } else {
        format!("{host}:{PORT}")
    };

    ClientConfig {
        addr,
        timeout: LONGEST,
        username: name.to_owned(),
        password: login.password.reveal().to_owned(),
        domain: domain.to_owned(),
        response_timeout: Some(LONGEST),
        ..ClientConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;

    use super::{Login, shares_of};
    use crate::Error;

    #[test]
    fn a_name_may_say_which_domain_it_is_of_and_a_password_is_never_told() {
        let login = Login {
            name: r"WORK\someone".to_owned(),
            password: Secret::of("secret"),
        };

        assert_eq!(login.domain_and_name(), ("WORK", "someone"));
        assert!(!format!("{login:?}").contains("secret"));
    }

    #[test]
    fn a_host_that_shares_nothing_does_not_answer() {
        let listed = shares_of("127.0.0.77", &Login::default());

        assert!(matches!(listed, Err(Error::NoAnswer { .. })), "{listed:?}");
    }
}
