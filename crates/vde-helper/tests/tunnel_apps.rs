use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, Ipv6Addr},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use vde_work::{
    MOST_MATCH_V4, MOST_MATCH_V6, SteerMode, TUNNEL_APP_MARK, TUNNEL_APPS_PROTOCOL_VERSION,
    TunnelAppsAction, TunnelAppsOutcome, TunnelAppsRequest, TunnelAppsRule, TunnelAppsTrouble,
};

const WALLS: &str = "/usr/bin/bwrap";

fn ask_access(
    etc_vde: &Path,
    run_vde: &Path,
    bpf_root: &Path,
    pkexec_uid: Option<&str>,
    allow: bool,
) -> Result<(), TunnelAppsTrouble> {
    let mut cmd = Command::new(WALLS);

    cmd.args([
        "--unshare-all",
        "--die-with-parent",
        "--uid",
        "0",
        "--gid",
        "0",
    ])
    .args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
    .args(["--tmpfs", "/etc", "--dir", "/etc/vde"])
    .arg("--bind")
    .args([etc_vde, Path::new("/etc/vde")])
    .args(["--tmpfs", "/run", "--dir", "/run/vde/tunnel-apps"])
    .arg("--bind")
    .args([run_vde, Path::new("/run/vde/tunnel-apps")])
    .args(["--tmpfs", "/sys/fs", "--dir", "/sys/fs/bpf"])
    .arg("--bind")
    .args([bpf_root, Path::new("/sys/fs/bpf")])
    .args([env!("CARGO_BIN_EXE_vde-helper"), "tunnel-apps-access", "en"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped());

    if let Some(uid) = pkexec_uid {
        cmd.env("PKEXEC_UID", uid);
    } else {
        cmd.env_remove("PKEXEC_UID");
    }

    let mut helper = cmd.spawn().unwrap();
    let bytes = postcard::to_stdvec(&allow).unwrap();
    let mut asks = helper.stdin.take().unwrap();
    let mut answer = Vec::new();

    asks.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
    asks.write_all(&bytes).unwrap();
    drop(asks);
    helper
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut answer)
        .unwrap();

    assert!(helper.wait().unwrap().success());

    postcard::from_bytes(&answer[8..]).unwrap()
}

fn ask_steer(
    etc_vde: &Path,
    run_vde: &Path,
    bpf_root: &Path,
    cgroup_root: &Path,
    pkexec_uid: Option<&str>,
    request: &TunnelAppsRequest,
) -> Result<TunnelAppsOutcome, TunnelAppsTrouble> {
    let mut cmd = Command::new(WALLS);

    cmd.args([
        "--unshare-all",
        "--die-with-parent",
        "--uid",
        "0",
        "--gid",
        "0",
    ])
    .args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
    .args(["--tmpfs", "/etc", "--dir", "/etc/vde"])
    .arg("--bind")
    .args([etc_vde, Path::new("/etc/vde")])
    .args(["--tmpfs", "/run", "--dir", "/run/vde/tunnel-apps"])
    .arg("--bind")
    .args([run_vde, Path::new("/run/vde/tunnel-apps")])
    .args([
        "--tmpfs",
        "/sys/fs",
        "--dir",
        "/sys/fs/cgroup",
        "--dir",
        "/sys/fs/bpf",
    ])
    .arg("--bind")
    .args([cgroup_root, Path::new("/sys/fs/cgroup")])
    .arg("--bind")
    .args([bpf_root, Path::new("/sys/fs/bpf")])
    .args([env!("CARGO_BIN_EXE_vde-helper"), "tunnel-apps", "en"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped());

    if let Some(uid) = pkexec_uid {
        cmd.env("PKEXEC_UID", uid);
    } else {
        cmd.env_remove("PKEXEC_UID");
    }

    let mut helper = cmd.spawn().unwrap();
    let bytes = postcard::to_stdvec(request).unwrap();
    let mut asks = helper.stdin.take().unwrap();
    let mut answer = Vec::new();

    asks.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
    asks.write_all(&bytes).unwrap();
    drop(asks);
    helper
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut answer)
        .unwrap();

    assert!(helper.wait().unwrap().success());

    postcard::from_bytes(&answer[8..]).unwrap()
}

fn rule(cgroup: &str) -> TunnelAppsRule {
    TunnelAppsRule {
        tunnel_uuid: "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11".to_owned(),
        mode: SteerMode::Only,
        cgroup: PathBuf::from(cgroup),
        mark: TUNNEL_APP_MARK,
        target_v4: Some(Ipv4Addr::new(10, 8, 0, 1)),
        target_v6: Some("fd08::1".parse::<Ipv6Addr>().unwrap()),
        match_v4: Vec::new(),
        match_v6: Vec::new(),
    }
}

#[test]
fn the_helper_refuses_strangers_escapes_symlinks_long_lists_and_unknown_versions() {
    if !Path::new(WALLS).exists() {
        println!("no bubblewrap is installed here");
        return;
    }

    let base = PathBuf::from(format!("/tmp/vde-helper-ta-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let etc_vde = base.join("etc-vde");
    let run_vde = base.join("run-vde");
    let bpf_root = base.join("bpf");
    let cgroup = base.join("cgroup");
    let own = cgroup.join("user.slice/user-1000.slice");
    let app = own.join("user@1000.service/app.slice/app-vde_tunnel.slice");
    let other = cgroup.join("user.slice/user-1001.slice/user@1001.service/app.slice");

    fs::create_dir_all(&etc_vde).unwrap();
    fs::create_dir_all(&run_vde).unwrap();
    fs::create_dir_all(&bpf_root).unwrap();
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(&other).unwrap();
    symlink(&other, own.join("sneaky")).unwrap();

    let req = |action| TunnelAppsRequest {
        version: TUNNEL_APPS_PROTOCOL_VERSION,
        action,
    };

    assert_eq!(
        ask_access(&etc_vde, &run_vde, &bpf_root, None, true),
        Err(TunnelAppsTrouble::NobodyAsks)
    );
    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_tunnel.slice"
            )))
        ),
        Err(TunnelAppsTrouble::NotTurnedOn)
    );

    let fake_pin = bpf_root.join("vde/tunnel-apps/uid-1000/g-1");
    let fake_state = run_vde.join("1000/state");

    fs::create_dir_all(&fake_pin).unwrap();
    fs::write(fake_pin.join("config"), b"x").unwrap();
    fs::create_dir_all(fake_state.parent().unwrap()).unwrap();
    fs::write(&fake_state, b"version=1\n").unwrap();

    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Clear)
        ),
        Ok(TunnelAppsOutcome::Cleared)
    );
    assert!(!fake_state.exists());
    assert!(!bpf_root.join("vde/tunnel-apps/uid-1000").exists());

    ask_access(&etc_vde, &run_vde, &bpf_root, Some("1000"), true).unwrap();

    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1001"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1001.slice/user@1001.service/app.slice"
            )))
        ),
        Err(TunnelAppsTrouble::NotTurnedOn)
    );
    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &TunnelAppsRequest {
                version: 99,
                action: TunnelAppsAction::Clear,
            }
        ),
        Err(TunnelAppsTrouble::UnknownVersion(99))
    );
    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1001.slice/user@1001.service/app.slice"
            )))
        ),
        Err(TunnelAppsTrouble::CgroupOutsideSlice)
    );
    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1000.slice/../user-1001.slice"
            )))
        ),
        Err(TunnelAppsTrouble::BadCgroup)
    );
    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1000.slice/sneaky"
            )))
        ),
        Err(TunnelAppsTrouble::CgroupHasSymlink)
    );
    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice/gone.slice"
            )))
        ),
        Err(TunnelAppsTrouble::CgroupGone)
    );

    let mut too_many = rule(
        "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_tunnel.slice",
    );

    too_many.match_v4 = vec![Ipv4Addr::new(10, 8, 0, 1); MOST_MATCH_V4 + 1];

    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(too_many))
        ),
        Err(TunnelAppsTrouble::TooManyServers)
    );

    let mut too_many6 = rule(
        "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_tunnel.slice",
    );

    too_many6.match_v6 = vec!["fd08::1".parse().unwrap(); MOST_MATCH_V6 + 1];

    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(too_many6))
        ),
        Err(TunnelAppsTrouble::TooManyServers)
    );

    assert_eq!(
        ask_steer(
            &etc_vde,
            &run_vde,
            &bpf_root,
            &cgroup,
            Some("1000"),
            &req(TunnelAppsAction::Apply(rule(
                "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice/app-vde_tunnel.slice"
            )))
        ),
        Err(TunnelAppsTrouble::CgroupNotCgroup2)
    );

    fs::create_dir_all(&fake_pin).unwrap();
    fs::write(fake_pin.join("config"), b"x").unwrap();
    fs::create_dir_all(fake_state.parent().unwrap()).unwrap();
    fs::write(&fake_state, b"version=1\n").unwrap();

    ask_access(&etc_vde, &run_vde, &bpf_root, Some("1000"), false).unwrap();

    assert!(!fake_state.exists());
    assert!(!bpf_root.join("vde/tunnel-apps/uid-1000").exists());
    assert!(!etc_vde.join("tunnel-apps").exists());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn polkit_policy_declares_both_tunnel_apps_actions_with_strict_defaults() {
    let xml = include_str!("../../../packaging/vde.policy");
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .unwrap();
    let action = |id: &str| {
        doc.descendants()
            .find(|node| node.has_tag_name("action") && node.attribute("id") == Some(id))
            .unwrap()
    };

    fn text_of<'a>(node: roxmltree::Node<'a, 'a>, tag: &str) -> &'a str {
        node.descendants()
            .find(|child| child.has_tag_name(tag))
            .and_then(|child| child.text())
            .unwrap()
    }

    let access = action("vde.helper.tunnel-apps-access");

    assert_eq!(text_of(access, "allow_any"), "auth_admin");
    assert_eq!(text_of(access, "allow_inactive"), "auth_admin");
    assert_eq!(text_of(access, "allow_active"), "auth_admin");

    let steer = action("vde.helper.tunnel-apps");

    assert_eq!(text_of(steer, "allow_any"), "no");
    assert_eq!(text_of(steer, "allow_inactive"), "no");
    assert_eq!(text_of(steer, "allow_active"), "yes");
}
