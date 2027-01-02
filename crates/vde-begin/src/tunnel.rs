use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, FileType, Mode, OFlags, ResolveFlags, fstat, openat2},
    process::getuid,
};
use vde_config::{Settings, TunnelAppsMode, Vpn, normalize_app_id};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, block_on};

pub const APP_SLICE: &str = "app.slice";
pub const SLICE_DIRECT: &str = "app-vde_direct.slice";
pub const SLICE_TUNNEL: &str = "app-vde_tunnel.slice";
const STATE_ROOT: &str = "/run/vde/tunnel-apps";
const PROTOCOL_VERSION: u16 = 1;
const MOST_STATE_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Usual,
    Direct,
    MustUseTunnel,
    Refuse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedState {
    pub tunnel: String,
    pub mode: String,
    pub cgroup: PathBuf,
    pub inode: u64,
}

impl Placement {
    pub const fn slice(self) -> &'static str {
        match self {
            Self::Direct => SLICE_DIRECT,
            Self::MustUseTunnel => SLICE_TUNNEL,
            Self::Usual | Self::Refuse => APP_SLICE,
        }
    }
}

pub fn placement_for(id: &str) -> Placement {
    let vpn = Settings::load().unwrap_or_default().vpn;

    decide_placement(
        id,
        &vpn,
        Path::new(STATE_ROOT),
        getuid().as_raw(),
        true,
        is_tunnel_active_in_nm,
    )
}

pub fn decide_placement(
    id: &str,
    vpn: &Vpn,
    state_root: &Path,
    uid: u32,
    require_root_owner: bool,
    is_tunnel_active: impl Fn(&str) -> bool,
) -> Placement {
    let Some(app_id) = normalize_app_id(id) else {
        return Placement::Usual;
    };

    if vpn.tunnels.is_empty() {
        return Placement::Usual;
    }

    let state = read_verified_state(state_root, uid, require_root_owner);

    for (uuid, rule) in &vpn.tunnels {
        if rule.mode != TunnelAppsMode::Only || !rule.contains_app(&app_id) {
            continue;
        }

        if state
            .as_ref()
            .is_some_and(|live| live.mode == "only" && live.tunnel == *uuid)
        {
            return Placement::MustUseTunnel;
        }

        if is_tunnel_active(uuid) {
            return Placement::Refuse;
        }
    }

    for (uuid, rule) in &vpn.tunnels {
        if rule.mode != TunnelAppsMode::Except || !rule.contains_app(&app_id) {
            continue;
        }

        if state
            .as_ref()
            .is_some_and(|live| live.mode == "except" && live.tunnel == *uuid)
        {
            return Placement::Direct;
        }
    }

    Placement::Usual
}

pub fn read_verified_state(
    state_root: &Path,
    uid: u32,
    require_root_owner: bool,
) -> Option<VerifiedState> {
    let path = state_root.join(uid.to_string()).join("state");
    let fd = openat2(
        CWD,
        &path,
        OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .ok()?;
    let stat = fstat(&fd).ok()?;

    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return None;
    }

    if require_root_owner && stat.st_uid != 0 {
        return None;
    }

    let mut raw = String::new();
    let file = File::from(fd);

    file.take(MOST_STATE_BYTES).read_to_string(&mut raw).ok()?;

    let parsed = parse_state(&raw)?;

    if !cgroup_matches_inode(&parsed.cgroup, parsed.inode) {
        return None;
    }

    Some(parsed)
}

fn parse_state(raw: &str) -> Option<VerifiedState> {
    let mut version = None;
    let mut tunnel = None;
    let mut mode = None;
    let mut cgroup = None;
    let mut inode = None;

    for line in raw.lines() {
        let (key, value) = line.split_once('=')?;

        match key {
            "version" => version = value.parse::<u16>().ok(),
            "tunnel" => tunnel = Some(value.to_owned()),
            "mode" => mode = Some(value.to_owned()),
            "cgroup" => cgroup = Some(PathBuf::from(value)),
            "inode" => inode = value.parse::<u64>().ok(),
            _ => {}
        }
    }

    if version != Some(PROTOCOL_VERSION) {
        return None;
    }

    Some(VerifiedState {
        tunnel: tunnel?,
        mode: mode?,
        cgroup: cgroup?,
        inode: inode?,
    })
}

fn cgroup_matches_inode(cgroup: &Path, expected_inode: u64) -> bool {
    let Ok(fd) = openat2(
        CWD,
        cgroup,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    ) else {
        return false;
    };
    let Ok(stat) = fstat(&fd) else {
        return false;
    };

    stat.st_nlink > 0 && stat.st_ino == expected_inode
}

fn is_tunnel_active_in_nm(uuid: &str) -> bool {
    block_on(active_in_nm(uuid)).unwrap_or(false)
}

async fn active_in_nm(uuid: &str) -> zbus::Result<bool> {
    const MANAGER: &str = "org.freedesktop.NetworkManager";
    const MANAGER_AT: &str = "/org/freedesktop/NetworkManager";
    const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
    const KEPT: &str = "org.freedesktop.NetworkManager.Settings.Connection";
    const PROPS: &str = "org.freedesktop.DBus.Properties";
    const ACTIVATED: u32 = 2;

    let bus = Connection::system().await?;
    let active_paths: OwnedVariant = bus
        .call_method(
            Some(MANAGER),
            MANAGER_AT,
            Some(PROPS),
            "Get",
            &(MANAGER, "ActiveConnections"),
        )
        .await?
        .body()
        .deserialize()?;
    let active_paths: Vec<OwnedObjectPath> = Vec::try_from(active_paths).unwrap_or_default();

    for active in active_paths {
        let props: HashMap<String, OwnedVariant> = match bus
            .call_method(Some(MANAGER), &*active, Some(PROPS), "GetAll", &(ACTIVE,))
            .await
        {
            Ok(reply) => reply.body().deserialize().unwrap_or_default(),
            Err(_) => continue,
        };
        let state = props
            .get("State")
            .and_then(|value| u32::try_from(value.clone()).ok())
            .unwrap_or(u32::MAX);

        if state > ACTIVATED {
            continue;
        }

        if props
            .get("Uuid")
            .and_then(|value| String::try_from(value.clone()).ok())
            .is_some_and(|active_uuid| active_uuid == uuid)
        {
            return Ok(true);
        }

        let Some(kept) = props
            .get("Connection")
            .and_then(|value| OwnedObjectPath::try_from(value.clone()).ok())
        else {
            continue;
        };
        let settings: HashMap<String, HashMap<String, OwnedVariant>> = match bus
            .call_method(Some(MANAGER), &*kept, Some(KEPT), "GetSettings", &())
            .await
        {
            Ok(reply) => reply.body().deserialize().unwrap_or_default(),
            Err(_) => continue,
        };
        let blocks_this = settings
            .get("user")
            .and_then(|user| user.get("data"))
            .and_then(|data| HashMap::<String, String>::try_from(data.clone()).ok())
            .is_some_and(|data| {
                data.get("vde.blocks-for")
                    .is_some_and(|target| target == uuid)
            });

        if blocks_this {
            return Ok(true);
        }
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        env, fs,
        os::unix::fs::{MetadataExt, symlink},
        path::Path,
        process,
    };

    use vde_config::{TunnelApps, TunnelAppsMode, Vpn};

    use super::{Placement, decide_placement};

    fn write_state(state_root: &Path, uid: u32, uuid: &str, mode: &str, cgroup: &Path, ino: u64) {
        let dir = state_root.join(uid.to_string());

        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("state"),
            format!(
                "version=1\ntunnel={uuid}\nmode={mode}\ncgroup={}\ninode={ino}\nmark=22086\n",
                cgroup.display()
            ),
        )
        .unwrap();
    }

    #[test]
    fn only_mode_uses_tunnel_slice_when_rule_stands_and_refuses_when_missing_or_stale() {
        let base = env::temp_dir().join(format!("vde-begin-only-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        let state_root = base.join("state");
        let slice_dir = base.join("app-vde_tunnel.slice");

        fs::create_dir_all(&slice_dir).unwrap();

        let ino = fs::metadata(&slice_dir).unwrap().ino();
        let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
        let vpn = Vpn {
            trusted: Vec::new(),
            tunnels: BTreeMap::from([(
                uuid.to_owned(),
                TunnelApps {
                    mode: TunnelAppsMode::Only,
                    apps: vec!["org.mozilla.firefox".to_owned()],
                },
            )]),
        };

        assert_eq!(
            decide_placement(
                "org.mozilla.firefox",
                &vpn,
                &state_root,
                1000,
                false,
                |_| true
            ),
            Placement::Refuse
        );
        assert_eq!(
            decide_placement(
                "org.mozilla.firefox",
                &vpn,
                &state_root,
                1000,
                false,
                |_| false
            ),
            Placement::Usual
        );
        assert_eq!(
            decide_placement("org.gnome.Geary", &vpn, &state_root, 1000, false, |_| true),
            Placement::Usual
        );

        write_state(&state_root, 1000, uuid, "only", &slice_dir, ino);

        assert_eq!(
            decide_placement(
                "org.mozilla.firefox.desktop",
                &vpn,
                &state_root,
                1000,
                false,
                |_| { true }
            ),
            Placement::MustUseTunnel
        );
        assert_eq!(
            decide_placement("org.mozilla.firefox", &vpn, &state_root, 1000, true, |_| {
                true
            }),
            Placement::Refuse
        );

        write_state(&state_root, 1000, uuid, "only", &slice_dir, ino + 1);

        assert_eq!(
            decide_placement(
                "org.mozilla.firefox",
                &vpn,
                &state_root,
                1000,
                false,
                |_| true
            ),
            Placement::Refuse
        );

        let link = base.join("link-slice");

        symlink(&slice_dir, &link).unwrap();
        write_state(&state_root, 1000, uuid, "only", &link, ino);

        assert_eq!(
            decide_placement(
                "org.mozilla.firefox",
                &vpn,
                &state_root,
                1000,
                false,
                |_| true
            ),
            Placement::Refuse
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn except_mode_uses_direct_slice_when_rule_stands_and_falls_back_into_tunnel_otherwise() {
        let base = env::temp_dir().join(format!("vde-begin-except-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        let state_root = base.join("state");
        let slice_dir = base.join("app-vde_direct.slice");

        fs::create_dir_all(&slice_dir).unwrap();

        let ino = fs::metadata(&slice_dir).unwrap().ino();
        let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
        let vpn = Vpn {
            trusted: Vec::new(),
            tunnels: BTreeMap::from([(
                uuid.to_owned(),
                TunnelApps {
                    mode: TunnelAppsMode::Except,
                    apps: vec!["org.mozilla.firefox".to_owned()],
                },
            )]),
        };

        assert_eq!(
            decide_placement(
                "org.mozilla.firefox",
                &vpn,
                &state_root,
                1000,
                false,
                |_| true
            ),
            Placement::Usual
        );

        write_state(&state_root, 1000, uuid, "except", &slice_dir, ino);

        assert_eq!(
            decide_placement(
                "org.mozilla.firefox",
                &vpn,
                &state_root,
                1000,
                false,
                |_| true
            ),
            Placement::Direct
        );

        let _ = fs::remove_dir_all(&base);
    }
}
