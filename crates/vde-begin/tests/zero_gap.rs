use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn unique_marker(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();

    env::temp_dir().join(format!(
        "vde-begin-nogap-{label}-{}-{nanos}",
        std::process::id()
    ))
}

#[test]
fn held_child_never_execs_before_release_and_never_runs_if_killed_on_refusal() {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_vde-begin"));

    let released_marker = unique_marker("released");
    let mut child = Command::new(&bin)
        .args([
            "--once-told",
            "/usr/bin/touch",
            released_marker.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();

    thread::sleep(Duration::from_millis(120));

    assert!(
        !released_marker.exists(),
        "child executed target command before stdin gate was released"
    );

    drop(child.stdin.take());

    assert!(child.wait().unwrap().success());
    assert!(released_marker.exists());

    let _ = fs::remove_file(&released_marker);

    let refused_marker = unique_marker("refused");
    let mut blocked = Command::new(&bin)
        .args([
            "--once-told",
            "/usr/bin/touch",
            refused_marker.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();

    thread::sleep(Duration::from_millis(120));

    assert!(!refused_marker.exists());

    let _ = blocked.kill();
    let _ = blocked.wait();

    assert!(
        !refused_marker.exists(),
        "refused child executed target command despite being killed before release"
    );
}
