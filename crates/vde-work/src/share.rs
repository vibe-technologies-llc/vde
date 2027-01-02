use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    time::Duration,
};

use rustix::{
    fd::{AsFd, OwnedFd},
    fs::{CWD, FlockOperation, Mode, OFlags, flock, mkdirat, openat},
    io::Errno,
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
const NFS_PORT: u16 = 2049;
const NFS_PREFIX: &str = "nfs:";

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum NfsVersion {
    #[default]
    Auto,
    V4_2,
    V4_1,
    V4_0,
    V3,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ToJoinNfs {
    pub host: String,
    pub export: String,
    pub port: Option<u16>,
    pub mount_port: Option<u16>,
    pub version: NfsVersion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NfsMountPlan {
    fs_type: &'static str,
    strings: Vec<(&'static str, String)>,
    flags: Vec<&'static str>,
    attrs: MountAttrFlags,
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

        finds_room(&self.host, &self.share, &at, person, &what_is_mounted()?)?;

        let share = self.opened_for(person).map_err(refused)?;
        let _alone = alone_with_the_shares_of(person)?;

        finds_room(&self.host, &self.share, &at, person, &what_is_mounted()?)?;

        let target = prepare_mount_target(person, &self.host, &self.share)?;
        let mounted = move_mount(
            share.as_fd(),
            "",
            target.as_fd(),
            "",
            MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH | MoveMountFlags::MOVE_MOUNT_T_EMPTY_PATH,
        );

        if mounted.is_err() {
            clear_away(&at, person);
        }

        mounted.map_err(|errno| refused(errno.into()))?;
        Ok(at)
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

impl ToJoinNfs {
    fn checked(&self) -> Result<(String, String)> {
        checked_nfs_host(&self.host)?;
        checked_nfs_export(&self.export)?;

        if self.port == Some(0) || self.mount_port == Some(0) {
            return Err(Error::NotAPort);
        }

        let host_dir = format!("{NFS_PREFIX}{}", self.host.trim_matches(['[', ']']));
        let share_dir = export_folder_name(&self.export);

        if !is_a_name(OsStr::new(&host_dir)) || !is_a_name(OsStr::new(&share_dir)) {
            return Err(Error::NotAnExport {
                export: self.export.clone(),
            });
        }

        Ok((host_dir, share_dir))
    }

    #[cfg(test)]
    fn at(&self, person: u32) -> Result<PathBuf> {
        let (host_dir, share_dir) = self.checked()?;

        Ok(of_the_person(person).join(host_dir).join(share_dir))
    }

    pub(crate) fn join(&self) -> Result<PathBuf> {
        let person = the_person_who_asks()?;
        let (host_dir, share_dir) = self.checked()?;

        let at = of_the_person(person).join(&host_dir).join(&share_dir);
        let refused = |source| Error::NotJoined {
            host: self.host.clone(),
            share: self.export.clone(),
            source,
        };

        finds_room(&self.host, &self.export, &at, person, &what_is_mounted()?)?;

        let share = self.opened().map_err(refused)?;
        let _alone = alone_with_the_shares_of(person)?;

        finds_room(&self.host, &self.export, &at, person, &what_is_mounted()?)?;

        let target = prepare_mount_target(person, &host_dir, &share_dir)?;
        let mounted = move_mount(
            share.as_fd(),
            "",
            target.as_fd(),
            "",
            MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH | MoveMountFlags::MOVE_MOUNT_T_EMPTY_PATH,
        );

        if mounted.is_err() {
            clear_away(&at, person);
        }

        mounted.map_err(|errno| refused(errno.into()))?;
        Ok(at)
    }

    fn opened(&self) -> io::Result<OwnedFd> {
        let bare = self.host.trim_matches(['[', ']']);
        let port = self.port.unwrap_or(NFS_PORT);

        let found: Vec<SocketAddr> = (bare, port).to_socket_addrs()?.collect();
        let address = to_mount_from(&found).ok_or(io::ErrorKind::HostUnreachable)?;
        let client = client_address_for(address);
        let versions: &[NfsVersion] = match self.version {
            NfsVersion::Auto => &[
                NfsVersion::V4_2,
                NfsVersion::V4_1,
                NfsVersion::V4_0,
                NfsVersion::V3,
            ],
            _ => std::slice::from_ref(&self.version),
        };

        let mut last_error = None;
        let mut jump_to_v3 = false;

        for &version in versions {
            if jump_to_v3 && version != NfsVersion::V3 {
                continue;
            }

            let plan = NfsMountPlan::for_version(self, version, address, client);

            match plan.open() {
                Ok(fd) => return Ok(fd),

                Err(error) => {
                    let is_v4 = matches!(
                        version,
                        NfsVersion::V4_2 | NfsVersion::V4_1 | NfsVersion::V4_0
                    );

                    if self.version != NfsVersion::Auto || !is_v4 {
                        return Err(error);
                    }

                    if is_version_unsupported(&error) {
                        last_error = Some(error);
                        continue;
                    }

                    if should_try_v3(&error) {
                        jump_to_v3 = true;
                        last_error = Some(error);
                        continue;
                    }

                    return Err(error);
                }
            }
        }

        Err(last_error.unwrap_or_else(|| io::Error::from(io::ErrorKind::Unsupported)))
    }
}

impl NfsMountPlan {
    fn for_version(
        to_join: &ToJoinNfs,
        version: NfsVersion,
        server: SocketAddr,
        client: IpAddr,
    ) -> Self {
        let bare = to_join.host.trim_matches(['[', ']']);
        let source = if bare.contains(':') {
            format!("[{bare}]:{}", to_join.export)
        } else {
            format!("{bare}:{}", to_join.export)
        };
        let addr = said_to_the_kernel(server);
        let proto = if server.is_ipv6() { "tcp6" } else { "tcp" };
        let attrs = MountAttrFlags::MOUNT_ATTR_NOSUID | MountAttrFlags::MOUNT_ATTR_NODEV;

        match version {
            NfsVersion::V4_2 | NfsVersion::V4_1 | NfsVersion::V4_0 | NfsVersion::Auto => {
                let vers = match version {
                    NfsVersion::V4_1 => "4.1",
                    NfsVersion::V4_0 => "4.0",
                    NfsVersion::V4_2 | NfsVersion::Auto => "4.2",
                    NfsVersion::V3 => unreachable!(),
                };
                let mut strings = vec![
                    ("source", source),
                    ("addr", addr),
                    ("clientaddr", client.to_string()),
                    ("vers", vers.to_owned()),
                    ("proto", proto.to_owned()),
                    ("sec", "sys".to_owned()),
                    ("timeo", "50".to_owned()),
                    ("retrans", "2".to_owned()),
                ];

                if let Some(port) = to_join.port {
                    strings.push(("port", port.to_string()));
                }

                Self {
                    fs_type: "nfs4",
                    strings,
                    flags: vec!["soft"],
                    attrs,
                }
            }

            NfsVersion::V3 => {
                let mut strings = vec![
                    ("source", source),
                    ("addr", addr.clone()),
                    ("vers", "3".to_owned()),
                    ("proto", proto.to_owned()),
                    ("sec", "sys".to_owned()),
                    ("timeo", "50".to_owned()),
                    ("retrans", "2".to_owned()),
                    ("mountproto", proto.to_owned()),
                    ("mountvers", "3".to_owned()),
                    ("mountaddr", addr),
                ];

                if let Some(port) = to_join.port {
                    strings.push(("port", port.to_string()));
                }

                if let Some(mount_port) = to_join.mount_port {
                    strings.push(("mountport", mount_port.to_string()));
                }

                Self {
                    fs_type: "nfs",
                    strings,
                    flags: vec!["soft", "nolock"],
                    attrs,
                }
            }
        }
    }

    fn open(&self) -> io::Result<OwnedFd> {
        let kind = fsopen(self.fs_type, FsOpenFlags::FSOPEN_CLOEXEC)?;

        for (key, value) in &self.strings {
            fsconfig_set_string(kind.as_fd(), *key, value)?;
        }

        for flag in &self.flags {
            fsconfig_set_flag(kind.as_fd(), *flag)?;
        }

        fsconfig_create(kind.as_fd())?;
        Ok(fsmount(
            kind.as_fd(),
            FsMountFlags::FSMOUNT_CLOEXEC,
            self.attrs,
        )?)
    }
}

fn checked_nfs_host(host: &str) -> Result<()> {
    let bare = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host);
    let refused = || Error::NotAName { name: host.into() };

    if bare.is_empty()
        || bare.len() > 255
        || host.contains([',', '\\', '/', '\0', ';', '='])
        || host
            .chars()
            .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return Err(refused());
    }

    if bare.parse::<Ipv6Addr>().is_ok() {
        return Ok(());
    }

    if bare.starts_with(['.', '-'])
        || bare.contains("..")
        || !bare
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || ".-_".contains(letter))
    {
        return Err(refused());
    }

    Ok(())
}

fn checked_nfs_export(export: &str) -> Result<()> {
    let refused = || Error::NotAnExport {
        export: export.to_owned(),
    };

    if export.is_empty()
        || export.len() > 1024
        || !export.starts_with('/')
        || export.contains([',', '\\', '\0'])
        || export
            .chars()
            .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return Err(refused());
    }

    if export == "/" {
        return Ok(());
    }

    if export.ends_with('/') {
        return Err(refused());
    }

    for segment in export[1..].split('/') {
        if segment.is_empty() || matches!(segment, "." | "..") {
            return Err(refused());
        }
    }

    Ok(())
}

fn export_folder_name(export: &str) -> String {
    const MAX_PREFIX: usize = 200;

    if export == "/" {
        return "root".to_owned();
    }

    let trimmed = &export[1..];

    if !trimmed.contains('/')
        && !trimmed.contains('~')
        && trimmed != "root"
        && trimmed.len() <= MAX_PREFIX
    {
        return trimmed.to_owned();
    }

    let digest = blake3::hash(export.as_bytes());
    let mut suffix = String::with_capacity(16);

    for byte in &digest.as_bytes()[..8] {
        use std::fmt::Write;

        let _ = write!(suffix, "{byte:02x}");
    }

    let tail = trimmed
        .rsplit('/')
        .next()
        .unwrap_or("export")
        .replace('~', "");
    let mut prefix = String::new();

    for letter in tail.chars() {
        if prefix.len() + letter.len_utf8() > MAX_PREFIX {
            break;
        }

        prefix.push(letter);
    }

    if prefix.is_empty() {
        format!("export~{suffix}")
    } else {
        format!("{prefix}~{suffix}")
    }
}

fn is_version_unsupported(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::PROTONOSUPPORT | Errno::OPNOTSUPP | Errno::INVAL)
    )
}

fn should_try_v3(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::NOENT | Errno::ACCESS | Errno::CONNREFUSED)
    )
}

fn client_address_for(server: SocketAddr) -> IpAddr {
    let any: SocketAddr = match server {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };

    UdpSocket::bind(any)
        .and_then(|socket| {
            socket.connect(server)?;
            socket.local_addr()
        })
        .map_or_else(|_| any.ip(), |local| local.ip())
}

fn finds_room(host: &str, share: &str, at: &Path, person: u32, mounts: &Mounts) -> Result<()> {
    const MOST: usize = 64;

    let of_the_person = of_the_person(person);

    if mounts
        .below(&of_the_person)
        .any(|mounted| mounted.starts_with(at))
    {
        return Err(Error::AlreadyJoined {
            host: host.to_owned(),
            share: share.to_owned(),
        });
    }

    if mounts.below(&of_the_person).count() >= MOST {
        return Err(Error::TooManyShares { most: MOST });
    }

    Ok(())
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
    let fd = open_person_dir(person)?;

    flock(&fd, FlockOperation::LockExclusive)
        .map_err(|errno| Error::read(&folder, errno.into()))?;
    Ok(File::from(fd))
}

fn open_person_dir(person: u32) -> Result<OwnedFd> {
    let root = Path::new(SHARES);
    let person_path = of_the_person(person);

    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(root)
        .map_err(|source| Error::written(root, source))?;

    let root_fd = openat(
        CWD,
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| Error::read(root, errno.into()))?;

    let person_name = person.to_string();
    let dir_mode = Mode::from_raw_mode(0o755);

    match mkdirat(root_fd.as_fd(), &person_name, dir_mode) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(errno) => return Err(Error::written(&person_path, errno.into())),
    }

    let person_fd = openat(
        root_fd.as_fd(),
        &person_name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| Error::read(&person_path, errno.into()))?;

    Ok(person_fd)
}

fn prepare_mount_target(person: u32, host_dir: &str, share_dir: &str) -> Result<OwnedFd> {
    let person_path = of_the_person(person);
    let host_path = person_path.join(host_dir);
    let share_path = host_path.join(share_dir);
    let person_fd = open_person_dir(person)?;

    match mkdirat(person_fd.as_fd(), host_dir, Mode::from_raw_mode(0o755)) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(errno) => return Err(Error::written(&host_path, errno.into())),
    }

    let host_fd = openat(
        person_fd.as_fd(),
        host_dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| Error::read(&host_path, errno.into()))?;

    match mkdirat(host_fd.as_fd(), share_dir, Mode::from_raw_mode(0o755)) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(errno) => return Err(Error::written(&share_path, errno.into())),
    }

    openat(
        host_fd.as_fd(),
        share_dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| Error::read(&share_path, errno.into()))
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
        net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpListener},
        path::{Path, PathBuf},
    };

    use rustix::mount::MountAttrFlags;
    use vde_core::Secret;

    use super::{
        NfsMountPlan, NfsVersion, ToJoin, ToJoinNfs, export_folder_name, finds_room, is_a_share_of,
        said_to_the_kernel, to_mount_from,
    };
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

    fn to_join_nfs(host: &str, export: &str) -> ToJoinNfs {
        ToJoinNfs {
            host: host.to_owned(),
            export: export.to_owned(),
            port: None,
            mount_port: None,
            version: NfsVersion::Auto,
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

    #[test]
    fn an_nfs_share_lands_under_its_own_host_folder_and_never_collides() {
        let music = to_join_nfs("nas", "/music").at(7).unwrap();
        let root = to_join_nfs("nas", "/").at(7).unwrap();
        let slash_root = to_join_nfs("nas", "/root").at(7).unwrap();
        let deep = to_join_nfs("nas", "/srv/music").at(7).unwrap();
        let long = to_join_nfs("nas", &format!("/{}", "a".repeat(500)))
            .at(7)
            .unwrap();

        assert_eq!(music, PathBuf::from("/run/vde/shares/7/nfs:nas/music"));
        assert_eq!(root, PathBuf::from("/run/vde/shares/7/nfs:nas/root"));
        assert_ne!(root, slash_root);
        assert_ne!(music, deep);
        assert!(long.file_name().unwrap().len() <= 255);

        for path in [&music, &root, &slash_root, &deep, &long] {
            assert!(is_a_share_of(path, 7), "{}", path.display());
            assert!(!is_a_share_of(path, 8), "{}", path.display());
        }

        assert_ne!(export_folder_name("/a/b"), export_folder_name("/c/b"));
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
        let check = |person: u32, mounted: &str| {
            let at = to_join.at(person).unwrap();

            finds_room(
                &to_join.host,
                &to_join.share,
                &at,
                person,
                &mounted_at([mounted.to_owned()]),
            )
        };

        for taken in [
            "/run/vde/shares/7/box/My\\040Music",
            "/run/vde/shares/7/box/My\\040Music/deeper",
        ] {
            assert!(matches!(check(7, taken), Err(Error::AlreadyJoined { .. })));
            assert!(check(8, taken).is_ok());
        }

        assert!(check(7, "/run/vde/shares/7/box/My").is_ok());
    }

    #[test]
    fn each_person_has_only_so_many_shares() {
        let to_join = to_join("box", "one more");
        let check = |person: u32, count: u32| {
            let at = to_join.at(person).unwrap();
            let mounts =
                mounted_at((0..count).map(|number| format!("/run/vde/shares/7/box/{number}")));

            finds_room(&to_join.host, &to_join.share, &at, person, &mounts)
        };

        assert!(check(7, 63).is_ok());
        assert!(matches!(
            check(7, 64),
            Err(Error::TooManyShares { most: 64 })
        ));
        assert!(check(8, 64).is_ok());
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
    fn nothing_that_could_slip_into_an_nfs_mount_is_accepted() {
        for bad_host in [
            "",
            "..",
            ".nas",
            "-o",
            "nas,sec=none",
            "nas bad",
            "nas\nsec=none",
            "nas\rsec=none",
            "nas\tbad",
            "nas\0bad",
            "nas/share",
            "nas\\share",
            "nas;id",
            "nas=1",
            &"a".repeat(256),
        ] {
            let result = to_join_nfs(bad_host, "/srv").at(7);

            assert!(
                matches!(result, Err(Error::NotAName { .. })),
                "host {bad_host:?} gave {result:?}"
            );
        }

        for bad_export in [
            "",
            "srv/music",
            "/srv/music/",
            "/srv//music",
            "/srv/../etc",
            "/..",
            "/.",
            "/srv/./a",
            "/srv,suid",
            "/srv dev",
            "/srv\nsuid",
            "/srv\rsuid",
            "/srv\tsuid",
            "/srv\0suid",
            "/srv\\bad",
            &format!("/{}", "a".repeat(1025)),
        ] {
            let result = to_join_nfs("nas", bad_export).at(7);

            assert!(
                matches!(result, Err(Error::NotAnExport { .. })),
                "export {bad_export:?} gave {result:?}"
            );
        }

        let zero_port = ToJoinNfs {
            port: Some(0),
            ..to_join_nfs("nas", "/srv")
        };
        let zero_mount_port = ToJoinNfs {
            mount_port: Some(0),
            ..to_join_nfs("nas", "/srv")
        };

        assert!(matches!(zero_port.at(7), Err(Error::NotAPort)));
        assert!(matches!(zero_mount_port.at(7), Err(Error::NotAPort)));
    }

    #[test]
    fn options_reaching_the_kernel_are_exact_for_v4_2_v4_0_and_v3() {
        let server_v4 = SocketAddr::from(([10, 0, 0, 2], 2049));
        let client_v4 = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let attrs = MountAttrFlags::MOUNT_ATTR_NOSUID | MountAttrFlags::MOUNT_ATTR_NODEV;

        let v4_2 = NfsMountPlan::for_version(
            &to_join_nfs("nas", "/srv/music"),
            NfsVersion::V4_2,
            server_v4,
            client_v4,
        );

        assert_eq!(v4_2.fs_type, "nfs4");
        assert_eq!(v4_2.attrs, attrs);
        assert_eq!(v4_2.flags, ["soft"]);
        assert_eq!(
            v4_2.strings,
            [
                ("source", "nas:/srv/music".to_owned()),
                ("addr", "10.0.0.2".to_owned()),
                ("clientaddr", "10.0.0.1".to_owned()),
                ("vers", "4.2".to_owned()),
                ("proto", "tcp".to_owned()),
                ("sec", "sys".to_owned()),
                ("timeo", "50".to_owned()),
                ("retrans", "2".to_owned()),
            ]
        );

        let v4_0 = NfsMountPlan::for_version(
            &ToJoinNfs {
                port: Some(12049),
                ..to_join_nfs("nas", "/")
            },
            NfsVersion::V4_0,
            server_v4,
            client_v4,
        );

        assert_eq!(v4_0.fs_type, "nfs4");
        assert_eq!(v4_0.attrs, attrs);
        assert_eq!(v4_0.flags, ["soft"]);
        assert_eq!(
            v4_0.strings,
            [
                ("source", "nas:/".to_owned()),
                ("addr", "10.0.0.2".to_owned()),
                ("clientaddr", "10.0.0.1".to_owned()),
                ("vers", "4.0".to_owned()),
                ("proto", "tcp".to_owned()),
                ("sec", "sys".to_owned()),
                ("timeo", "50".to_owned()),
                ("retrans", "2".to_owned()),
                ("port", "12049".to_owned()),
            ]
        );

        let v3 = NfsMountPlan::for_version(
            &ToJoinNfs {
                mount_port: Some(20048),
                ..to_join_nfs("nas", "/srv/music")
            },
            NfsVersion::V3,
            server_v4,
            client_v4,
        );

        assert_eq!(v3.fs_type, "nfs");
        assert_eq!(v3.attrs, attrs);
        assert_eq!(v3.flags, ["soft", "nolock"]);
        assert_eq!(
            v3.strings,
            [
                ("source", "nas:/srv/music".to_owned()),
                ("addr", "10.0.0.2".to_owned()),
                ("vers", "3".to_owned()),
                ("proto", "tcp".to_owned()),
                ("sec", "sys".to_owned()),
                ("timeo", "50".to_owned()),
                ("retrans", "2".to_owned()),
                ("mountproto", "tcp".to_owned()),
                ("mountvers", "3".to_owned()),
                ("mountaddr", "10.0.0.2".to_owned()),
                ("mountport", "20048".to_owned()),
            ]
        );

        let server_v6 = SocketAddr::V6(SocketAddrV6::new(
            Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 2),
            2049,
            0,
            0,
        ));
        let client_v6 = IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1));

        let v3_ipv6 = NfsMountPlan::for_version(
            &to_join_nfs("fd00::2", "/srv/music"),
            NfsVersion::V3,
            server_v6,
            client_v6,
        );

        assert!(
            v3_ipv6
                .strings
                .contains(&("source", "[fd00::2]:/srv/music".to_owned()))
        );
        assert!(v3_ipv6.strings.contains(&("addr", "fd00::2".to_owned())));
        assert!(v3_ipv6.strings.contains(&("proto", "tcp6".to_owned())));
        assert!(v3_ipv6.strings.contains(&("mountproto", "tcp6".to_owned())));
    }

    #[test]
    fn nothing_but_a_share_can_be_parted_with() {
        for path in [
            "/",
            "/home",
            "/run/vde/shares/7",
            "/run/vde/shares/7/box",
            "/run/vde/shares/7/nfs:box",
            "/run/vde/shares/7/../../../../home",
            "/run/vde/shares/7/box/..",
            "/run/vde/shares/7/box/a/b",
            "/run/vde/shares/7/nfs:box/music/sub",
        ] {
            assert!(!is_a_share_of(Path::new(path), 7), "{path}");
        }
    }

    #[cfg(feature = "machine-of-its-own")]
    #[test]
    fn an_nfs_share_is_mounted_and_unmounted_in_a_vm() {
        use std::{
            env, fs,
            os::unix::fs::MetadataExt,
            process::{Command, Stdio},
        };

        use crate::helper::{hear, say_secret};

        let cmdline = fs::read_to_string("/proc/cmdline").unwrap();

        assert!(
            cmdline
                .split_ascii_whitespace()
                .any(|word| word == "vde.machine-of-its-own"),
            "this mounts a real NFS share and is only run in a virtual machine"
        );

        let helper = env::var("VDE_HELPER").unwrap();
        let run_errand = |to_join: ToJoinNfs| {
            let mut child = Command::new(&helper)
                .args(["shares", "en"])
                .env("PKEXEC_UID", "1000")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();

            let mut stdin = child.stdin.take().unwrap();
            let mut stdout = child.stdout.take().unwrap();

            say_secret(&mut stdin, &crate::helper::Errand::JoinNfs(to_join)).unwrap();
            drop(stdin);

            let answer: std::result::Result<PathBuf, crate::Trouble> = hear(&mut stdout).unwrap();

            assert!(child.wait().unwrap().success());
            answer
        };

        let mounted = run_errand(ToJoinNfs {
            host: "127.0.0.1".to_owned(),
            export: "/".to_owned(),
            port: None,
            mount_port: Some(20048),
            version: NfsVersion::Auto,
        })
        .unwrap();

        assert_eq!(
            fs::read_to_string(mounted.join("hello.txt")).unwrap(),
            "hello over nfs\n"
        );

        let person_dir = fs::metadata("/run/vde/shares/1000").unwrap();

        assert_eq!(person_dir.uid(), 0);
        assert_eq!(person_dir.mode() & 0o777, 0o755);

        let mut child = Command::new(&helper)
            .args(["shares", "en"])
            .env("PKEXEC_UID", "1000")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = child.stdout.take().unwrap();

        say_secret(
            &mut stdin,
            &crate::helper::Errand::PartWith(mounted.clone()),
        )
        .unwrap();
        drop(stdin);

        let parted: std::result::Result<PathBuf, crate::Trouble> = hear(&mut stdout).unwrap();

        assert!(child.wait().unwrap().success());
        assert_eq!(parted.unwrap(), mounted);
    }
}
