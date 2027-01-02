use std::{collections::BTreeMap, future::poll_fn, num::NonZero, pin::Pin, thread, time::Duration};

use futures_core::Stream;
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedObjectPath, block_on, message::Type,
};

use crate::{address::Address, computer::Computer};

const SHARES: &str = "_smb._tcp";
const NFS: &str = "_nfs._tcp";
const FILES_OVER_SSH: &str = "_sftp-ssh._tcp";
const AVAHI: &str = "org.freedesktop.Avahi";
const SERVER: &str = "org.freedesktop.Avahi.Server";
const BROWSER: &str = "org.freedesktop.Avahi.ServiceBrowser";
const ANY: i32 = -1;
const IPV4: i32 = 0;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Neighbour {
    pub name: String,
    pub address: String,
    pub shares: bool,
    pub nfs_port: Option<u16>,
    pub ssh_port: Option<u16>,
}

#[derive(Debug)]
pub struct Neighbours;

type Around = BTreeMap<(String, i32, i32, String), (String, u16)>;
type Found = (i32, i32, String, String, String, u32);
type Resolved = (
    i32,
    i32,
    String,
    String,
    String,
    String,
    i32,
    String,
    u16,
    Vec<Vec<u8>>,
    u32,
);

impl Neighbour {
    pub fn computer(&self) -> Option<Computer> {
        Computer::announced(&self.address, self.ssh_port?)
    }

    pub fn nfs_address(&self) -> Option<Address> {
        let port = self.nfs_port?;

        Some(Address::of_nfs_host(&self.address, Some(port)))
    }
}

impl Neighbours {
    pub fn watched(told: impl Fn(Vec<Neighbour>) -> bool + Send + 'static) {
        thread::spawn(move || {
            const FIRST: Duration = Duration::from_secs(10);
            const LAST: Duration = Duration::from_secs(600);

            let mut waits = FIRST;

            loop {
                match block_on(look_around(&told)) {
                    Ok(false) => return,
                    Ok(true) => waits = FIRST,
                    Err(_) => {}
                }

                if !told(Vec::new()) {
                    return;
                }

                thread::sleep(waits);
                waits = (waits * 2).min(LAST);
            }
        });
    }
}

async fn look_around(told: &impl Fn(Vec<Neighbour>) -> bool) -> zbus::Result<bool> {
    const MOST_AT_ONCE: Option<NonZero<usize>> = NonZero::new(1024);

    let connection = Connection::system().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(AVAHI)
        .interface(BROWSER)
        .build()?;

    let mut heard = MessageStream::for_match_rule(rule, &connection, MOST_AT_ONCE).await?;
    let mut around = Around::new();

    for kind in [SHARES, NFS, FILES_OVER_SSH] {
        let _: OwnedObjectPath = connection
            .call_method(
                Some(AVAHI),
                "/",
                Some(SERVER),
                "ServiceBrowserNew",
                &(ANY, IPV4, kind, "", 0_u32),
            )
            .await?
            .body()
            .deserialize()?;
    }

    loop {
        let message: Message =
            match poll_fn(|context| Pin::new(&mut heard).poll_next(context)).await {
                Some(message) => message?,
                None => return Ok(true),
            };
        let header = message.header();

        let has_changed = match header.member().map(|member| member.to_string()).as_deref() {
            Some("ItemNew") => {
                let found: Found = message.body().deserialize()?;
                let place = resolved(&connection, &found).await;

                place.is_ok_and(|place| {
                    around
                        .insert((found.2, found.0, found.1, found.3), place)
                        .is_none()
                })
            }

            Some("ItemRemove") => {
                let gone: Found = message.body().deserialize()?;

                around.remove(&(gone.2, gone.0, gone.1, gone.3)).is_some()
            }

            Some("Failure") => return Ok(true),
            _ => false,
        };

        if has_changed && !told(listed(&around)) {
            return Ok(false);
        }
    }
}

async fn resolved(connection: &Connection, found: &Found) -> zbus::Result<(String, u16)> {
    let (interface, protocol, name, kind, domain, _) = found;

    let answer: Resolved = connection
        .call_method(
            Some(AVAHI),
            "/",
            Some(SERVER),
            "ResolveService",
            &(*interface, *protocol, name, kind, domain, IPV4, 0_u32),
        )
        .await?
        .body()
        .deserialize()?;

    Ok((answer.7, answer.8))
}

fn listed(around: &Around) -> Vec<Neighbour> {
    let mut all: Vec<Neighbour> = Vec::new();

    for ((name, .., kind), (address, port)) in around {
        let is_the_same = all.last().is_some_and(|last| last.name == *name);

        if !is_the_same {
            all.push(Neighbour {
                name: name.clone(),
                address: address.clone(),
                shares: false,
                nfs_port: None,
                ssh_port: None,
            });
        }

        let Some(neighbour) = all.last_mut() else {
            continue;
        };

        if kind == SHARES && !neighbour.shares {
            neighbour.shares = true;
            neighbour.address.clone_from(address);
        } else if kind == NFS {
            if !neighbour.shares && neighbour.nfs_port.is_none() {
                neighbour.address.clone_from(address);
            }

            neighbour.nfs_port.get_or_insert(*port);
        } else if kind == FILES_OVER_SSH {
            neighbour.ssh_port.get_or_insert(*port);
        }
    }

    all
}

#[cfg(test)]
mod tests {
    use super::{Around, FILES_OVER_SSH, NFS, Neighbour, SHARES, listed};
    use crate::{Address, Computer};

    fn heard(
        name: &str,
        wire: i32,
        kind: &str,
        address: &str,
        port: u16,
    ) -> ((String, i32, i32, String), (String, u16)) {
        (
            (name.to_owned(), wire, 0, kind.to_owned()),
            (address.to_owned(), port),
        )
    }

    fn neighbour(
        name: &str,
        address: &str,
        shares: bool,
        nfs_port: Option<u16>,
        ssh_port: Option<u16>,
    ) -> Neighbour {
        Neighbour {
            name: name.to_owned(),
            address: address.to_owned(),
            shares,
            nfs_port,
            ssh_port,
        }
    }

    #[test]
    fn a_neighbour_heard_on_several_wires_is_told_of_once() {
        let around: Around = [
            heard("nas", 2, SHARES, "10.0.0.2", 445),
            heard("nas", 3, SHARES, "10.0.1.2", 445),
            heard("tower", 2, SHARES, "10.0.0.3", 445),
        ]
        .into();

        assert_eq!(
            listed(&around),
            [
                neighbour("nas", "10.0.0.2", true, None, None),
                neighbour("tower", "10.0.0.3", true, None, None),
            ]
        );
    }

    #[test]
    fn a_computer_that_offers_shares_and_files_over_ssh_is_one() {
        let around: Around = [
            heard("nas", 2, FILES_OVER_SSH, "10.0.1.2", 22),
            heard("nas", 3, SHARES, "10.0.0.2", 445),
            heard("pi", 2, FILES_OVER_SSH, "10.0.0.4", 2022),
        ]
        .into();
        let all = listed(&around);

        assert_eq!(
            all,
            [
                neighbour("nas", "10.0.0.2", true, None, Some(22)),
                neighbour("pi", "10.0.0.4", false, None, Some(2022)),
            ]
        );
        assert_eq!(all[1].computer(), Computer::read("sftp://10.0.0.4:2022"));
        assert_eq!(all[0].computer(), Computer::read("sftp://10.0.0.2"));
    }

    #[test]
    fn a_computer_that_offers_smb_and_nfs_is_shown_once_with_both() {
        let around: Around = [
            heard("nas", 2, NFS, "10.0.0.2", 2049),
            heard("nas", 2, SHARES, "10.0.0.2", 445),
            heard("nas", 2, FILES_OVER_SSH, "10.0.0.2", 22),
            heard("storage", 2, NFS, "10.0.0.5", 12049),
        ]
        .into();
        let all = listed(&around);

        assert_eq!(
            all,
            [
                neighbour("nas", "10.0.0.2", true, Some(2049), Some(22)),
                neighbour("storage", "10.0.0.5", false, Some(12049), None),
            ]
        );
        assert_eq!(all[0].nfs_address(), Address::read("nfs://10.0.0.2"));
        assert_eq!(all[1].nfs_address(), Address::read("nfs://10.0.0.5:12049"));
    }
}
