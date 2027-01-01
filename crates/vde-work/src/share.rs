use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io,
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    time::Duration,
};

use rustix::{
    fd::{AsFd, OwnedFd},
    fs::{CWD, FlockOperation, flock},
    mount::{
        FsMountFlags, FsOpenFlags, MountAttrFlags, MoveMountFlags, UnmountFlags, fsconfig_create,
        fsconfig_set_flag, fsconfig_set_string, fsmount, fsopen, move_mount, unmount,
    },
};
use serde::{Deserialize, Serialize};
use vde_core::Secret;

use crate::{
    copying::is_a_name,
    error::{Error, Result},
    mounts::{MOUNTED, Mounts},
};

const SHARES: &str = "/run/vde/shares";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ToJoin {
    pub host: String,
    pub share: String,
    pub domain: String,
    pub name: String,
    #[serde(with = "over_the_pipe")]
    pub password: Secret,
    pub group: u32,
}

mod over_the_pipe {
    use serde::{Deserialize, Deserializer, Serializer};
    use vde_core::Secret;

    pub fn serialize<S: Serializer>(secret: &Secret, into: S) -> Result<S::Ok, S::Error> {
        into.serialize_str(secret.reveal())
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Secret, D::Error> {
        String::deserialize(from).map(Secret::new)
    }
}

impl ToJoin {
    fn at(&self, person: u32) -> Result<PathBuf> {
        for name in [&self.host, &self.share] {
            let is_odd = name.contains(['\\', ',']) || name.chars().any(char::is_control);

            if is_odd || !is_a_name(OsStr::new(name)) {
                return Err(Error::NotAName { name: name.into() });
            }
        }

        Ok(of_the_person(person).join(&self.host).join(&self.share))
    }

    pub(crate) fn join(&self) -> Result<PathBuf> {
        let person = the_person_who_asks()?;
        let at = self.at(person)?;
        let refused = |source| Error::NotJoined {
            host: self.host.clone(),
            share: self.share.clone(),
            source,
        };

        self.finds_room(&at, person, &what_is_mounted()?)?;

        let share = self.opened_for(person).map_err(refused)?;
        let _alone = alone_with_the_shares_of(person)?;

        self.finds_room(&at, person, &what_is_mounted()?)?;
        make_folders(&at)?;

        let mounted = move_mount(
            share.as_fd(),
            "",
            CWD,
            &at,
            MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH,
        );

        if mounted.is_err() {
            clear_away(&at, person);
        }

        mounted.map_err(|errno| refused(errno.into()))?;
        Ok(at)
    }

    fn finds_room(&self, at: &Path, person: u32, mounts: &Mounts) -> Result<()> {
        const MOST: usize = 64;

        let of_the_person = of_the_person(person);

        if mounts
            .below(&of_the_person)
            .any(|mounted| mounted.starts_with(at))
        {
            return Err(Error::AlreadyJoined {
                host: self.host.clone(),
                share: self.share.clone(),
            });
        }

        if mounts.below(&of_the_person).count() >= MOST {
            return Err(Error::TooManyShares { most: MOST });
        }

        Ok(())
    }

    fn opened_for(&self, person: u32) -> io::Result<OwnedFd> {
        const PORT: u16 = 445;

        let bare = self.host.trim_matches(['[', ']']);
        let found: Vec<SocketAddr> = (bare, PORT).to_socket_addrs()?.collect();
        let address = to_mount_from(&found).ok_or(io::ErrorKind::HostUnreachable)?;
        let source = format!("//{}/{}", self.host, self.share);
        let kind = fsopen("smb3", FsOpenFlags::FSOPEN_CLOEXEC)?;
        let set = |key: &str, value: &str| fsconfig_set_string(kind.as_fd(), key, value);

        set("source", &source)?;
        set("ip", &said_to_the_kernel(address))?;
        set("uid", &person.to_string())?;
        set("gid", &self.group.to_string())?;
        set("file_mode", "0600")?;
        set("dir_mode", "0700")?;
        set("iocharset", "utf8")?;
        set("echo_interval", "10")?;

        for flag in ["forceuid", "forcegid", "soft"] {
            fsconfig_set_flag(kind.as_fd(), flag)?;
        }

        set("user", &self.name)?;
        set("pass", self.password.reveal())?;

        if !self.domain.is_empty() {
            set("domain", &self.domain)?;
        }

        fsconfig_create(kind.as_fd())?;

        Ok(fsmount(
            kind.as_fd(),
            FsMountFlags::FSMOUNT_CLOEXEC,
            MountAttrFlags::MOUNT_ATTR_NOSUID | MountAttrFlags::MOUNT_ATTR_NODEV,
        )?)
    }
}

fn to_mount_from(found: &[SocketAddr]) -> Option<SocketAddr> {
    const LONGEST: Duration = Duration::from_secs(3);

    let first = *found.first()?;

    if found.len() == 1 {
        return Some(first);
    }

    found
        .iter()
        .copied()
        .find(|address| TcpStream::connect_timeout(address, LONGEST).is_ok())
        .or(Some(first))
}

fn said_to_the_kernel(address: SocketAddr) -> String {
    match address {
        SocketAddr::V6(address) if address.scope_id() != 0 => {
            format!("{}%{}", address.ip(), address.scope_id())
        }

        address => address.ip().to_string(),
    }
}

pub fn is_a_joined_share(path: &Path) -> bool {
    let person = rustix::process::getuid().as_raw();

    is_a_share_of(path, person)
}

pub(crate) fn part_with(path: &Path) -> Result<()> {
    let person = the_person_who_asks()?;

    if !is_a_share_of(path, person) {
        return Err(Error::NotAShare {
            path: path.to_path_buf(),
        });
    }

    unmount(path, UnmountFlags::NOFOLLOW).map_err(|source| Error::NotParted {
        path: path.to_path_buf(),
        source: source.into(),
    })?;

    if let Ok(_alone) = alone_with_the_shares_of(person) {
        clear_away(path, person);
    }

    Ok(())
}

fn of_the_person(person: u32) -> PathBuf {
    Path::new(SHARES).join(person.to_string())
}

fn is_a_share_of(path: &Path, person: u32) -> bool {
    path.strip_prefix(of_the_person(person)).is_ok_and(|below| {
        let names: Vec<&OsStr> = below.iter().collect();

        names.len() == 2 && names.iter().all(|name| is_a_name(name))
    })
}

fn the_person_who_asks() -> Result<u32> {
    env::var("PKEXEC_UID")
        .ok()
        .and_then(|person| person.parse().ok())
        .ok_or(Error::NobodyAsks)
}

fn what_is_mounted() -> Result<Mounts> {
    let table = fs::read(MOUNTED).map_err(|source| Error::read(Path::new(MOUNTED), source))?;

    Ok(Mounts::read(&String::from_utf8_lossy(&table)))
}

fn alone_with_the_shares_of(person: u32) -> Result<File> {
    let folder = of_the_person(person);

    make_folders(&folder)?;

    let held = File::open(&folder).map_err(|source| Error::read(&folder, source))?;

    flock(&held, FlockOperation::LockExclusive)
        .map_err(|errno| Error::read(&folder, errno.into()))?;
    Ok(held)
}

fn make_folders(at: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(at)
        .map_err(|source| Error::written(at, source))
}

fn clear_away(at: &Path, person: u32) {
    let of_the_person = of_the_person(person);

    for folder in at.ancestors().take_while(|folder| *folder != of_the_person) {
        if fs::remove_dir(folder).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpListener},
        path::{Path, PathBuf},
    };

    use vde_core::Secret;

    use super::{ToJoin, is_a_share_of, said_to_the_kernel, to_mount_from};
    use crate::{Error, mounts::Mounts};

    fn to_join(host: &str, share: &str) -> ToJoin {
        ToJoin {
            host: host.to_owned(),
            share: share.to_owned(),
            domain: String::new(),
            name: String::new(),
            password: Secret::default(),
            group: 7,
        }
    }

    #[test]
    fn debug_of_a_share_to_join_says_nothing_of_its_password() {
        let to_join = ToJoin {
            password: Secret::of("hunter2"),
            ..to_join("box", "Music")
        };
        let shown = format!("{to_join:?}");

        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains('7') || shown.contains("group: 7"));
        assert!(shown.contains("password: Secret"));
    }

    #[test]
    fn a_share_is_mounted_from_the_next_address_where_the_first_does_not_answer() {
        let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listening.local_addr().unwrap().port();
        let answers = listening.local_addr().unwrap();
        let silent = |last| SocketAddr::from(([127, 0, 0, last], port));

        assert_eq!(
            to_mount_from(&[silent(2), answers, silent(3)]),
            Some(answers)
        );
        assert_eq!(to_mount_from(&[silent(2), silent(3)]), Some(silent(2)));
        assert_eq!(to_mount_from(&[silent(2)]), Some(silent(2)));
        assert_eq!(to_mount_from(&[]), None);
    }

    #[test]
    fn an_address_of_one_wire_alone_keeps_the_name_of_the_wire() {
        let near = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
        let on_the_second = SocketAddr::V6(SocketAddrV6::new(near, 445, 0, 2));

        assert_eq!(said_to_the_kernel(on_the_second), "fe80::1%2");
        assert_eq!(
            said_to_the_kernel(SocketAddr::from((Ipv4Addr::LOCALHOST, 445))),
            "127.0.0.1"
        );
    }

    #[test]
    fn a_share_lands_in_a_folder_of_the_one_who_asks() {
        let at = to_join("box", "My Music").at(7).unwrap();

        assert_eq!(at, PathBuf::from("/run/vde/shares/7/box/My Music"));
        assert!(is_a_share_of(&at, 7));
        assert!(!is_a_share_of(&at, 8));
    }

    fn mounted_at(places: impl IntoIterator<Item = String>) -> Mounts {
        let table: String = places
            .into_iter()
            .map(|at| format!("50 22 0:44 / {at} rw - smb3 //box/a rw\n"))
            .collect();

        Mounts::read(&table)
    }

    #[test]
    fn a_share_is_not_mounted_over_one_that_is_there() {
        let to_join = to_join("box", "My Music");
        let finds_room = |person: u32, mounted: &str| {
            let at = to_join.at(person).unwrap();

            to_join.finds_room(&at, person, &mounted_at([mounted.to_owned()]))
        };

        for taken in [
            "/run/vde/shares/7/box/My\\040Music",
            "/run/vde/shares/7/box/My\\040Music/deeper",
        ] {
            assert!(matches!(
                finds_room(7, taken),
                Err(Error::AlreadyJoined { .. })
            ));
            assert!(finds_room(8, taken).is_ok());
        }

        assert!(finds_room(7, "/run/vde/shares/7/box/My").is_ok());
    }

    #[test]
    fn each_person_has_only_so_many_shares() {
        let to_join = to_join("box", "one more");
        let finds_room = |person: u32, count: u32| {
            let at = to_join.at(person).unwrap();
            let mounts =
                mounted_at((0..count).map(|number| format!("/run/vde/shares/7/box/{number}")));

            to_join.finds_room(&at, person, &mounts)
        };

        assert!(finds_room(7, 63).is_ok());
        assert!(matches!(
            finds_room(7, 64),
            Err(Error::TooManyShares { most: 64 })
        ));
        assert!(finds_room(8, 64).is_ok());
    }

    #[test]
    fn nothing_but_a_share_can_be_named() {
        for (host, share) in [
            ("..", "a"),
            ("box", ".."),
            ("box", ""),
            ("box", "a/b"),
            ("", "a"),
            ("box", "a\nb"),
        ] {
            let at = to_join(host, share).at(7);

            assert!(matches!(at, Err(Error::NotAName { .. })), "{host} {share}");
        }
    }

    #[test]
    fn nothing_but_a_share_can_be_parted_with() {
        for path in [
            "/",
            "/home",
            "/run/vde/shares/7",
            "/run/vde/shares/7/box",
            "/run/vde/shares/7/../../../../home",
            "/run/vde/shares/7/box/..",
            "/run/vde/shares/7/box/a/b",
        ] {
            assert!(!is_a_share_of(Path::new(path), 7), "{path}");
        }
    }
}
