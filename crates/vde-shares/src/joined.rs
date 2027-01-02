use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Seek},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    thread,
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
};

use crate::{
    address::ShareKind,
    afar::{SUBTYPE, folder_of_the_computers},
    computer::{Computer, PhoneAddress},
};

pub(crate) const MOUNTED: &str = "/proc/self/mountinfo";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joined {
    Share {
        kind: ShareKind,
        host: String,
        share: String,
        at: PathBuf,
    },
    Computer {
        computer: Computer,
        at: PathBuf,
    },
    Phone {
        phone: PhoneAddress,
        at: PathBuf,
    },
}

impl Joined {
    pub fn at(&self) -> &Path {
        match self {
            Self::Share { at, .. } | Self::Computer { at, .. } | Self::Phone { at, .. } => at,
        }
    }

    pub fn now() -> Vec<Self> {
        let table = fs::read_to_string(MOUNTED).unwrap_or_default();

        in_the_table(&table, folder_of_the_computers().as_deref())
    }

    pub fn watched(told: impl Fn(Vec<Self>) -> bool + Send + 'static) {
        thread::spawn(move || {
            let _ = follow(&told);
        });
    }
}

fn follow(told: &impl Fn(Vec<Joined>) -> bool) -> io::Result<()> {
    let mut table = File::open(MOUNTED)?;
    let mut known = None;

    loop {
        let mut text = String::new();

        table.rewind()?;
        table.read_to_string(&mut text)?;

        let joined = Some(in_the_table(&text, folder_of_the_computers().as_deref()));

        if known != joined && !told(joined.clone().unwrap_or_default()) {
            return Ok(());
        }

        known = joined;

        let mut polled = [PollFd::new(&table, PollFlags::PRI | PollFlags::ERR)];

        while let Err(error) = poll(&mut polled, None) {
            if error != Errno::INTR {
                return Err(error.into());
            }
        }
    }
}

fn in_the_table(text: &str, computers: Option<&Path>) -> Vec<Joined> {
    text.lines()
        .filter_map(|line| {
            let (place, kind) = line.split_once(" - ")?;
            let mut kind = kind.split(' ');

            let format = kind.next()?;
            let source = plain(kind.next()?).to_string_lossy().into_owned();
            let at = PathBuf::from(plain(place.split(' ').nth(4)?));

            if format.strip_prefix("fuse.") == Some(SUBTYPE) {
                let is_ours = computers.is_some_and(|folder| at.starts_with(folder));

                if !is_ours {
                    return None;
                }

                if let Some(phone) = PhoneAddress::read(&source) {
                    return Some(Joined::Phone { phone, at });
                }

                return Computer::read(&source).map(|computer| Joined::Computer { computer, at });
            }

            let share_kind = match format {
                "cifs" | "smb3" => ShareKind::Smb,
                "nfs" | "nfs4" => ShareKind::Nfs,
                _ => return None,
            };

            let (host, share) = match share_kind {
                ShareKind::Smb => {
                    let (host, share) = source.strip_prefix("//")?.split_once('/')?;

                    (host.to_owned(), share.to_owned())
                }

                ShareKind::Nfs => {
                    let (host, path) = source.split_once(":/")?;
                    let host = host.trim_matches(['[', ']']).to_owned();
                    let path = path.trim_end_matches('/');
                    let share = if path.is_empty() {
                        "/".to_owned()
                    } else {
                        format!("/{path}")
                    };

                    (host, share)
                }
            };

            Some(Joined::Share {
                kind: share_kind,
                host,
                share,
                at,
            })
        })
        .collect()
}

pub(crate) fn plain(escaped: &str) -> OsString {
    let mut bytes = Vec::with_capacity(escaped.len());
    let mut left = escaped.as_bytes();

    while let Some((first, after)) = left.split_first() {
        let number = (*first == b'\\')
            .then(|| std::str::from_utf8(after.get(..3)?).ok())
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());

        bytes.push(number.unwrap_or(*first));
        left = if number.is_some() { &after[3..] } else { after };
    }

    OsString::from_vec(bytes)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Joined, in_the_table};
    use crate::{Computer, PhoneAddress, ShareKind};

    #[test]
    fn shares_are_found_among_what_is_mounted() {
        let text = "36 35 98:0 / / rw,noatime shared:1 - ext4 /dev/root rw\n\
                    90 36 0:50 / /run/My\\040Music rw,nosuid - cifs //box/My\\040Music rw\n\
                    91 36 0:51 / /srv rw - nfs4 other:/srv/all rw\n\
                    92 36 0:52 / /mnt/root rw - nfs4 [fd00::1]:/ rw\n";
        let share = |kind, host: &str, share: &str, at: &str| Joined::Share {
            kind,
            host: host.to_owned(),
            share: share.to_owned(),
            at: PathBuf::from(at),
        };

        assert_eq!(
            in_the_table(text, None),
            [
                share(ShareKind::Smb, "box", "My Music", "/run/My Music"),
                share(ShareKind::Nfs, "other", "/srv/all", "/srv"),
                share(ShareKind::Nfs, "fd00::1", "/", "/mnt/root"),
            ]
        );
    }

    #[test]
    fn another_computer_is_one_only_where_this_person_mounts_them() {
        let text = "92 36 0:52 / /run/user/7/vde/afar/ada@box:2222 rw,nosuid,nodev - fuse.vde-afar sftp://ada@box:2222 rw\n\
                    93 36 0:53 / /tmp/elsewhere rw - fuse.vde-afar sftp://box rw\n\
                    94 36 0:54 / /run/user/7/vde/afar/sshfs rw - fuse.sshfs box: rw\n\
                    95 36 0:55 / /run/user/7/vde/afar/odd rw - fuse.vde-afar -oProxyCommand=sh rw\n\
                    96 36 0:56 / /run/user/7/vde/afar/phone-abababababababababababababababababababababababababababababababab rw - fuse.vde-afar phone://abababababababababababababababababababababababababababababababab rw\n";

        assert_eq!(
            in_the_table(text, Some(Path::new("/run/user/7/vde/afar"))),
            [
                Joined::Computer {
                    computer: Computer::read("sftp://ada@box:2222").unwrap(),
                    at: PathBuf::from("/run/user/7/vde/afar/ada@box:2222"),
                },
                Joined::Phone {
                    phone: PhoneAddress([0xab; 32]),
                    at: PathBuf::from(
                        "/run/user/7/vde/afar/phone-abababababababababababababababababababababababababababababababab"
                    ),
                },
            ]
        );
    }
}
