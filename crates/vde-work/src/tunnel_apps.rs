use std::{
    env,
    fs::{self, DirBuilder, File},
    io::{self, Read, Write},
    net::{Ipv4Addr, Ipv6Addr},
    os::{
        fd::OwnedFd,
        unix::fs::{DirBuilderExt, PermissionsExt},
    },
    path::{Component, Path, PathBuf},
};

use rustix::{
    fs::{CWD, FileType, Mode, OFlags, ResolveFlags, fstat, fstatfs, openat2},
    io::Errno,
    process::getuid,
};
use serde::{Deserialize, Serialize};

use crate::{
    error::Result,
    helper::{asked_once, hear_up_to, say},
    whole::{gone, written_whole},
};

pub const PROTOCOL_VERSION: u16 = 1;
pub const SLICE_DIRECT: &str = "app-vde_direct.slice";
pub const SLICE_TUNNEL: &str = "app-vde_tunnel.slice";
pub const BYPASS_MARK: u32 = 0x5645;
pub const TUNNEL_APP_MARK: u32 = 0x5646;
pub const MIN_APP_MARK: u32 = 0x5645;
pub const MAX_APP_MARK: u32 = 0x56ff;
pub const MOST_MATCH_V4: usize = 4;
pub const MOST_MATCH_V6: usize = 3;
pub const MOST_CGROUP_PATH_BYTES: usize = 512;
pub const MOST_UUID_BYTES: usize = 64;
pub const ALLOWED_IN: &str = "/etc/vde/tunnel-apps";
pub const STATE_ROOT: &str = "/run/vde/tunnel-apps";
pub const BPF_PIN_ROOT: &str = "/sys/fs/bpf/vde/tunnel-apps";
pub const CGROUP_ROOT: &str = "/sys/fs/cgroup";

const MOST_REQUEST_BYTES: u64 = 64 * 1024;
const CGROUP2_SUPER_MAGIC: i64 = 0x6367_7270;
const DISMISSED: i32 = 126;
const REFUSED: i32 = 127;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SteerMode {
    Except,
    Only,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TunnelAppsRule {
    pub tunnel_uuid: String,
    pub mode: SteerMode,
    pub cgroup: PathBuf,
    pub mark: u32,
    pub target_v4: Option<Ipv4Addr>,
    pub target_v6: Option<Ipv6Addr>,
    pub match_v4: Vec<Ipv4Addr>,
    pub match_v6: Vec<Ipv6Addr>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum TunnelAppsAction {
    Apply(TunnelAppsRule),
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TunnelAppsRequest {
    pub version: u16,
    pub action: TunnelAppsAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum TunnelAppsOutcome {
    Applied { cgroup_ino: u64 },
    Cleared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum TunnelAppsTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("pkexec did not say who asks")]
    NobodyAsks,
    #[error("it was not turned on for the person who asks")]
    NotTurnedOn,
    #[error("it could not be noted who may ask")]
    NotKept,
    #[error("unknown protocol version {0}")]
    UnknownVersion(u16),
    #[error("the tunnel identifier is not valid")]
    BadUuid,
    #[error("the packet mark {0:#x} is not valid")]
    BadMark(u32),
    #[error("a DNS address is not valid")]
    BadAddress,
    #[error("too many DNS servers were given")]
    TooManyServers,
    #[error("the cgroup path is not valid")]
    BadCgroup,
    #[error("the cgroup lies outside the asking user's slice")]
    CgroupOutsideSlice,
    #[error("the cgroup path contains a symbolic link")]
    CgroupHasSymlink,
    #[error("the path is not on cgroup2")]
    CgroupNotCgroup2,
    #[error("the cgroup disappeared")]
    CgroupGone,
    #[error("the kernel refused the eBPF programs")]
    KernelRefused,
    #[error("the state file could not be written")]
    StateNotWritten,
}

#[derive(Debug)]
pub struct ValidatedRule {
    pub person: u32,
    pub rule: TunnelAppsRule,
    pub cgroup_fd: OwnedFd,
    pub cgroup_dev: u64,
    pub cgroup_ino: u64,
    pub slice_base: PathBuf,
    pub relative: PathBuf,
}

#[derive(Debug)]
pub enum ValidatedAction {
    Apply(ValidatedRule),
    Clear { person: u32 },
}

impl SteerMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Except => "except",
            Self::Only => "only",
        }
    }

    pub const fn slice_name(self) -> &'static str {
        match self {
            Self::Except => SLICE_DIRECT,
            Self::Only => SLICE_TUNNEL,
        }
    }
}

pub fn slice_cgroup_path(person: u32, slice: &str) -> PathBuf {
    PathBuf::from(format!(
        "{CGROUP_ROOT}/user.slice/user-{person}.slice/user@{person}.service/app.slice/{slice}"
    ))
}

pub fn state_file_path(state_root: &Path, person: u32) -> PathBuf {
    state_root.join(person.to_string()).join("state")
}

pub fn pin_dir_path(pin_root: &Path, person: u32) -> PathBuf {
    pin_root.join(format!("uid-{person}"))
}

pub fn may_steer_tunnel_apps() -> bool {
    !cfg!(test) && is_allowed_in(Path::new(ALLOWED_IN), getuid().as_raw())
}

pub fn allow_tunnel_apps(is_allowed: bool) -> std::result::Result<(), TunnelAppsTrouble> {
    match asked_once("tunnel-apps-access", is_allowed) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(TunnelAppsTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(TunnelAppsTrouble::NotAllowed),
        _ => Err(TunnelAppsTrouble::NoHelper),
    }
}

pub fn apply_tunnel_apps(
    rule: TunnelAppsRule,
) -> std::result::Result<TunnelAppsOutcome, TunnelAppsTrouble> {
    ask_tunnel_apps(TunnelAppsRequest {
        version: PROTOCOL_VERSION,
        action: TunnelAppsAction::Apply(rule),
    })
}

pub fn clear_tunnel_apps() -> std::result::Result<TunnelAppsOutcome, TunnelAppsTrouble> {
    ask_tunnel_apps(TunnelAppsRequest {
        version: PROTOCOL_VERSION,
        action: TunnelAppsAction::Clear,
    })
}

fn ask_tunnel_apps(
    request: TunnelAppsRequest,
) -> std::result::Result<TunnelAppsOutcome, TunnelAppsTrouble> {
    match asked_once("tunnel-apps", request) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(TunnelAppsTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(TunnelAppsTrouble::NotAllowed),
        _ => Err(TunnelAppsTrouble::NoHelper),
    }
}

pub fn serve_tunnel_apps_access(
    mut from: impl Read,
    mut into: impl Write,
    on_revoke: impl FnOnce(u32) -> std::result::Result<(), TunnelAppsTrouble>,
) -> Result<()> {
    let is_allowed: bool = hear_up_to(&mut from, MOST_REQUEST_BYTES)?;
    let done = the_person_who_asks().and_then(|person| {
        is_noted_in(Path::new(ALLOWED_IN), person, is_allowed)
            .map_err(|_| TunnelAppsTrouble::NotKept)?;

        if !is_allowed {
            on_revoke(person)?;
        }

        Ok(())
    });

    say(&mut into, &done)
}

pub fn serve_tunnel_apps(
    mut from: impl Read,
    mut into: impl Write,
    carry_out: impl FnOnce(ValidatedAction) -> std::result::Result<TunnelAppsOutcome, TunnelAppsTrouble>,
) -> Result<()> {
    serve_tunnel_apps_in(
        &mut from,
        &mut into,
        Path::new(ALLOWED_IN),
        Path::new(CGROUP_ROOT),
        true,
        carry_out,
    )
}

pub fn serve_tunnel_apps_in(
    from: &mut impl Read,
    into: &mut impl Write,
    allowed_file: &Path,
    cgroup_root: &Path,
    require_cgroup2: bool,
    carry_out: impl FnOnce(ValidatedAction) -> std::result::Result<TunnelAppsOutcome, TunnelAppsTrouble>,
) -> Result<()> {
    let request: TunnelAppsRequest = hear_up_to(from, MOST_REQUEST_BYTES)?;
    let done = the_person_who_asks().and_then(|person| {
        if request.version != PROTOCOL_VERSION {
            return Err(TunnelAppsTrouble::UnknownVersion(request.version));
        }

        if matches!(request.action, TunnelAppsAction::Apply(_))
            && !is_allowed_in(allowed_file, person)
        {
            return Err(TunnelAppsTrouble::NotTurnedOn);
        }

        let validated = validate_request(&request, person, cgroup_root, require_cgroup2)?;

        carry_out(validated)
    });

    say(into, &done)
}

pub fn validate_request(
    request: &TunnelAppsRequest,
    person: u32,
    cgroup_root: &Path,
    require_cgroup2: bool,
) -> std::result::Result<ValidatedAction, TunnelAppsTrouble> {
    if request.version != PROTOCOL_VERSION {
        return Err(TunnelAppsTrouble::UnknownVersion(request.version));
    }

    match &request.action {
        TunnelAppsAction::Clear => Ok(ValidatedAction::Clear { person }),

        TunnelAppsAction::Apply(rule) => {
            validate_rule_fields(rule)?;

            let (slice_base, relative, cgroup_fd, cgroup_dev, cgroup_ino) =
                open_validated_cgroup(&rule.cgroup, person, cgroup_root, require_cgroup2)?;

            Ok(ValidatedAction::Apply(ValidatedRule {
                person,
                rule: rule.clone(),
                cgroup_fd,
                cgroup_dev,
                cgroup_ino,
                slice_base,
                relative,
            }))
        }
    }
}

pub fn verify_cgroup_still_present(
    validated: &ValidatedRule,
) -> std::result::Result<(), TunnelAppsTrouble> {
    let live = fstat(&validated.cgroup_fd).map_err(|_| TunnelAppsTrouble::CgroupGone)?;

    if live.st_nlink == 0 {
        return Err(TunnelAppsTrouble::CgroupGone);
    }

    let slice_fd = openat2(
        CWD,
        &validated.slice_base,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .map_err(|_| TunnelAppsTrouble::CgroupGone)?;
    let reopened = openat2(
        &slice_fd,
        &validated.relative,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
    )
    .map_err(|_| TunnelAppsTrouble::CgroupGone)?;
    let again = fstat(&reopened).map_err(|_| TunnelAppsTrouble::CgroupGone)?;

    if again.st_dev != validated.cgroup_dev
        || again.st_ino != validated.cgroup_ino
        || again.st_nlink == 0
    {
        return Err(TunnelAppsTrouble::CgroupGone);
    }

    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateRecord {
    pub inode: u64,
    pub generation: String,
}

pub fn read_state_file(state_root: &Path, person: u32) -> Option<StateRecord> {
    let raw = fs::read_to_string(state_file_path(state_root, person)).ok()?;
    let mut version = None;
    let mut inode = None;
    let mut generation = None;

    for line in raw.lines() {
        let (key, value) = line.split_once('=')?;

        match key {
            "version" => version = value.parse::<u16>().ok(),
            "inode" => inode = value.parse::<u64>().ok(),
            "gen" => generation = Some(value.to_owned()),
            _ => {}
        }
    }

    if version != Some(PROTOCOL_VERSION) {
        return None;
    }

    let generation = generation?;

    if generation.is_empty()
        || !generation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return None;
    }

    Some(StateRecord {
        inode: inode?,
        generation,
    })
}

pub fn write_state_file(
    state_root: &Path,
    validated: &ValidatedRule,
    generation: &str,
) -> std::result::Result<(), TunnelAppsTrouble> {
    const DIR_MODE: u32 = 0o755;

    let path = state_file_path(state_root, validated.person);
    let parent = path.parent().ok_or(TunnelAppsTrouble::StateNotWritten)?;

    ensure_dir(state_root, DIR_MODE).map_err(|_| TunnelAppsTrouble::StateNotWritten)?;
    ensure_dir(parent, DIR_MODE).map_err(|_| TunnelAppsTrouble::StateNotWritten)?;

    let body = format!(
        "version={PROTOCOL_VERSION}\ntunnel={}\nmode={}\ncgroup={}\ninode={}\nmark={}\ngen={generation}\n",
        validated.rule.tunnel_uuid,
        validated.rule.mode.as_str(),
        validated.rule.cgroup.display(),
        validated.cgroup_ino,
        validated.rule.mark,
    );

    written_whole(&path, &body).map_err(|_| TunnelAppsTrouble::StateNotWritten)
}

pub fn remove_state_file(
    state_root: &Path,
    person: u32,
) -> std::result::Result<(), TunnelAppsTrouble> {
    let path = state_file_path(state_root, person);

    gone(&path).map_err(|_| TunnelAppsTrouble::StateNotWritten)?;

    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir(parent);
    }

    Ok(())
}

fn ensure_dir(path: &Path, mode: u32) -> io::Result<()> {
    if !path.is_dir() {
        DirBuilder::new().recursive(true).mode(mode).create(path)?;
    }

    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

fn validate_rule_fields(rule: &TunnelAppsRule) -> std::result::Result<(), TunnelAppsTrouble> {
    if rule.tunnel_uuid.is_empty()
        || rule.tunnel_uuid.len() > MOST_UUID_BYTES
        || !rule
            .tunnel_uuid
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(TunnelAppsTrouble::BadUuid);
    }

    if !(MIN_APP_MARK..=MAX_APP_MARK).contains(&rule.mark) {
        return Err(TunnelAppsTrouble::BadMark(rule.mark));
    }

    if rule.match_v4.len() > MOST_MATCH_V4 || rule.match_v6.len() > MOST_MATCH_V6 {
        return Err(TunnelAppsTrouble::TooManyServers);
    }

    for ip in rule.target_v4.iter().chain(&rule.match_v4) {
        if ip.is_unspecified() || ip.is_multicast() {
            return Err(TunnelAppsTrouble::BadAddress);
        }
    }

    for ip in rule.target_v6.iter().chain(&rule.match_v6) {
        if ip.is_unspecified() || ip.is_multicast() {
            return Err(TunnelAppsTrouble::BadAddress);
        }
    }

    Ok(())
}

fn open_validated_cgroup(
    cgroup: &Path,
    person: u32,
    cgroup_root: &Path,
    require_cgroup2: bool,
) -> std::result::Result<(PathBuf, PathBuf, OwnedFd, u64, u64), TunnelAppsTrouble> {
    let raw = cgroup.to_str().ok_or(TunnelAppsTrouble::BadCgroup)?;

    if raw.is_empty()
        || raw.len() > MOST_CGROUP_PATH_BYTES
        || !raw.starts_with('/')
        || raw.bytes().any(|byte| byte == 0 || byte.is_ascii_control())
    {
        return Err(TunnelAppsTrouble::BadCgroup);
    }

    for component in cgroup.components() {
        match component {
            Component::RootDir | Component::Normal(_) => {}

            Component::ParentDir | Component::CurDir | Component::Prefix(_) => {
                return Err(TunnelAppsTrouble::BadCgroup);
            }
        }
    }

    if raw.split('/').skip(1).any(str::is_empty) {
        return Err(TunnelAppsTrouble::BadCgroup);
    }

    let slice_base = cgroup_root
        .join("user.slice")
        .join(format!("user-{person}.slice"));
    let relative = cgroup
        .strip_prefix(&slice_base)
        .map_err(|_| TunnelAppsTrouble::CgroupOutsideSlice)?;

    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(TunnelAppsTrouble::CgroupOutsideSlice);
    }

    let slice_fd = openat2(
        CWD,
        &slice_base,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .map_err(map_open_error)?;
    let cgroup_fd = openat2(
        &slice_fd,
        relative,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
    )
    .map_err(map_open_error)?;

    let stat = fstat(&cgroup_fd).map_err(|_| TunnelAppsTrouble::CgroupGone)?;

    if stat.st_nlink == 0 {
        return Err(TunnelAppsTrouble::CgroupGone);
    }

    if FileType::from_raw_mode(stat.st_mode) != FileType::Directory {
        return Err(TunnelAppsTrouble::BadCgroup);
    }

    if require_cgroup2 {
        let fs = fstatfs(&cgroup_fd).map_err(|_| TunnelAppsTrouble::CgroupNotCgroup2)?;

        if fs.f_type != CGROUP2_SUPER_MAGIC {
            return Err(TunnelAppsTrouble::CgroupNotCgroup2);
        }
    }

    Ok((
        slice_base,
        relative.to_path_buf(),
        cgroup_fd,
        stat.st_dev,
        stat.st_ino,
    ))
}

fn map_open_error(errno: Errno) -> TunnelAppsTrouble {
    match errno {
        Errno::LOOP => TunnelAppsTrouble::CgroupHasSymlink,
        Errno::XDEV => TunnelAppsTrouble::CgroupOutsideSlice,
        Errno::NOENT => TunnelAppsTrouble::CgroupGone,
        _ => TunnelAppsTrouble::BadCgroup,
    }
}

fn the_person_who_asks() -> std::result::Result<u32, TunnelAppsTrouble> {
    env::var("PKEXEC_UID")
        .ok()
        .and_then(|person| person.parse().ok())
        .ok_or(TunnelAppsTrouble::NobodyAsks)
}

fn allowed_in(path: &Path) -> Vec<u32> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.parse().ok())
        .collect()
}

fn is_allowed_in(path: &Path, person: u32) -> bool {
    allowed_in(path).contains(&person)
}

fn is_noted_in(path: &Path, person: u32, is_allowed: bool) -> io::Result<()> {
    const ENTERED_BY_ALL: u32 = 0o755;

    let mut all = allowed_in(path);

    all.retain(|one| *one != person);

    if is_allowed {
        all.push(person);
    }

    if all.is_empty() {
        return gone(path);
    }

    let folder = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);

    if !folder.is_dir() {
        DirBuilder::new()
            .recursive(true)
            .mode(ENTERED_BY_ALL)
            .create(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(ENTERED_BY_ALL))?;
    }

    let text: String = all.iter().map(|person| format!("{person}\n")).collect();

    written_whole(path, &text)
}

pub fn cgroup_file_of(fd: &OwnedFd) -> File {
    fd.try_clone().expect("dup cgroup fd").into()
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        net::{Ipv4Addr, Ipv6Addr},
        os::unix::fs::symlink,
        path::PathBuf,
    };

    use super::{
        BYPASS_MARK, MOST_CGROUP_PATH_BYTES, MOST_MATCH_V4, MOST_MATCH_V6, PROTOCOL_VERSION,
        SteerMode, TUNNEL_APP_MARK, TunnelAppsAction, TunnelAppsRequest, TunnelAppsRule,
        TunnelAppsTrouble, ValidatedAction, is_allowed_in, is_noted_in, remove_state_file,
        state_file_path, validate_request, verify_cgroup_still_present, write_state_file,
    };
    use crate::scratch::Scratch;

    fn valid_rule(cgroup: PathBuf) -> TunnelAppsRule {
        TunnelAppsRule {
            tunnel_uuid: "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11".to_owned(),
            mode: SteerMode::Only,
            cgroup,
            mark: TUNNEL_APP_MARK,
            target_v4: Some(Ipv4Addr::new(10, 8, 0, 1)),
            target_v6: Some("fd08::1".parse::<Ipv6Addr>().unwrap()),
            match_v4: vec![Ipv4Addr::new(192, 168, 77, 1)],
            match_v6: vec!["2001:db8:77::1".parse::<Ipv6Addr>().unwrap()],
        }
    }

    fn apply_req(rule: TunnelAppsRule) -> TunnelAppsRequest {
        TunnelAppsRequest {
            version: PROTOCOL_VERSION,
            action: TunnelAppsAction::Apply(rule),
        }
    }

    #[test]
    fn unknown_protocol_version_is_refused() {
        let scratch = Scratch::new("ta-ver");
        let root = scratch.at("cgroup");
        let req = TunnelAppsRequest {
            version: PROTOCOL_VERSION + 1,
            action: TunnelAppsAction::Clear,
        };

        assert_eq!(
            validate_request(&req, 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::UnknownVersion(PROTOCOL_VERSION + 1)
        );
    }

    #[test]
    fn cgroups_outside_the_askers_slice_dotdot_and_symlinks_are_refused() {
        let scratch = Scratch::new("ta-cg");
        let root = fs::canonicalize(scratch.at(".")).unwrap().join("cgroup");
        let own_slice = root.join("user.slice/user-1000.slice");
        let app_slice = own_slice.join("user@1000.service/app.slice/app-vde_tunnel.slice");
        let other_slice = root.join("user.slice/user-1001.slice/user@1001.service/app.slice");
        let system_slice = root.join("system.slice/foo.service");

        fs::create_dir_all(&app_slice).unwrap();
        fs::create_dir_all(&other_slice).unwrap();
        fs::create_dir_all(&system_slice).unwrap();
        symlink(&other_slice, own_slice.join("link-out")).unwrap();
        symlink(&app_slice, own_slice.join("link-in")).unwrap();

        assert!(matches!(
            validate_request(
                &apply_req(valid_rule(app_slice.clone())),
                1000,
                &root,
                false
            ),
            Ok(ValidatedAction::Apply(_))
        ));
        assert_eq!(
            validate_request(
                &apply_req(valid_rule(other_slice.clone())),
                1000,
                &root,
                false
            )
            .unwrap_err(),
            TunnelAppsTrouble::CgroupOutsideSlice
        );
        assert_eq!(
            validate_request(&apply_req(valid_rule(system_slice)), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::CgroupOutsideSlice
        );
        assert_eq!(
            validate_request(
                &apply_req(valid_rule(own_slice.clone())),
                1000,
                &root,
                false
            )
            .unwrap_err(),
            TunnelAppsTrouble::CgroupOutsideSlice
        );
        assert_eq!(
            validate_request(
                &apply_req(valid_rule(own_slice.join("../user-1001.slice"))),
                1000,
                &root,
                false
            )
            .unwrap_err(),
            TunnelAppsTrouble::BadCgroup
        );
        assert_eq!(
            validate_request(
                &apply_req(valid_rule(own_slice.join("link-out"))),
                1000,
                &root,
                false
            )
            .unwrap_err(),
            TunnelAppsTrouble::CgroupHasSymlink
        );
        assert_eq!(
            validate_request(
                &apply_req(valid_rule(own_slice.join("link-in"))),
                1000,
                &root,
                false
            )
            .unwrap_err(),
            TunnelAppsTrouble::CgroupHasSymlink
        );
        assert_eq!(
            validate_request(&apply_req(valid_rule(app_slice.clone())), 1000, &root, true)
                .unwrap_err(),
            TunnelAppsTrouble::CgroupNotCgroup2
        );
    }

    #[test]
    fn a_cgroup_that_vanishes_meanwhile_is_detected_and_refused() {
        let scratch = Scratch::new("ta-gone");
        let root = fs::canonicalize(scratch.at(".")).unwrap().join("cgroup");
        let app_slice = root
            .join("user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_tunnel.slice");

        fs::create_dir_all(&app_slice).unwrap();

        let ValidatedAction::Apply(validated) = validate_request(
            &apply_req(valid_rule(app_slice.clone())),
            1000,
            &root,
            false,
        )
        .unwrap() else {
            panic!("expected apply");
        };

        verify_cgroup_still_present(&validated).unwrap();

        fs::remove_dir(&app_slice).unwrap();

        assert_eq!(
            verify_cgroup_still_present(&validated).unwrap_err(),
            TunnelAppsTrouble::CgroupGone
        );

        fs::create_dir(&app_slice).unwrap();

        assert_eq!(
            verify_cgroup_still_present(&validated).unwrap_err(),
            TunnelAppsTrouble::CgroupGone
        );
    }

    #[test]
    fn overly_long_lists_bad_marks_bad_uuids_and_bad_addresses_are_refused() {
        let scratch = Scratch::new("ta-fields");
        let root = fs::canonicalize(scratch.at(".")).unwrap().join("cgroup");
        let app_slice = root
            .join("user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_direct.slice");

        fs::create_dir_all(&app_slice).unwrap();

        let mut too_many_v4 = valid_rule(app_slice.clone());

        too_many_v4.match_v4 = vec![Ipv4Addr::new(10, 8, 0, 1); MOST_MATCH_V4 + 1];

        assert_eq!(
            validate_request(&apply_req(too_many_v4), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::TooManyServers
        );

        let mut too_many_v6 = valid_rule(app_slice.clone());

        too_many_v6.match_v6 = vec!["fd08::1".parse().unwrap(); MOST_MATCH_V6 + 1];

        assert_eq!(
            validate_request(&apply_req(too_many_v6), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::TooManyServers
        );

        let mut bad_mark = valid_rule(app_slice.clone());

        bad_mark.mark = 0;

        assert_eq!(
            validate_request(&apply_req(bad_mark), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::BadMark(0)
        );

        let mut bad_uuid = valid_rule(app_slice.clone());

        bad_uuid.tunnel_uuid = "../etc/passwd".to_owned();

        assert_eq!(
            validate_request(&apply_req(bad_uuid), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::BadUuid
        );

        let mut bad_ip = valid_rule(app_slice.clone());

        bad_ip.target_v4 = Some(Ipv4Addr::UNSPECIFIED);

        assert_eq!(
            validate_request(&apply_req(bad_ip), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::BadAddress
        );

        let mut too_long_path = valid_rule(app_slice.join("a".repeat(MOST_CGROUP_PATH_BYTES + 1)));

        too_long_path.mark = BYPASS_MARK;

        assert_eq!(
            validate_request(&apply_req(too_long_path), 1000, &root, false).unwrap_err(),
            TunnelAppsTrouble::BadCgroup
        );
    }

    #[test]
    fn allowed_users_and_state_files_are_written_and_cleaned_up() {
        let scratch = Scratch::new("ta-state");
        let allowed = scratch.at("etc/tunnel-apps");
        let state_root = scratch.at("run/tunnel-apps");
        let root = fs::canonicalize(scratch.at(".")).unwrap().join("cgroup");
        let app_slice = root
            .join("user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_tunnel.slice");

        fs::create_dir_all(&app_slice).unwrap();

        assert!(!is_allowed_in(&allowed, 1000));

        is_noted_in(&allowed, 1000, true).unwrap();

        assert!(is_allowed_in(&allowed, 1000));
        assert!(!is_allowed_in(&allowed, 1001));

        let ValidatedAction::Apply(validated) =
            validate_request(&apply_req(valid_rule(app_slice)), 1000, &root, false).unwrap()
        else {
            panic!("expected apply");
        };

        write_state_file(&state_root, &validated, "g-1").unwrap();

        let text = fs::read_to_string(state_file_path(&state_root, 1000)).unwrap();

        assert!(text.contains("mode=only\n"));
        assert!(text.contains(&format!("inode={}\n", validated.cgroup_ino)));
        assert!(text.contains("gen=g-1\n"));

        let parsed = super::read_state_file(&state_root, 1000).unwrap();

        assert_eq!(parsed.inode, validated.cgroup_ino);
        assert_eq!(parsed.generation, "g-1");

        remove_state_file(&state_root, 1000).unwrap();

        assert!(!state_file_path(&state_root, 1000).exists());

        is_noted_in(&allowed, 1000, false).unwrap();

        assert!(!allowed.exists());
    }
}
