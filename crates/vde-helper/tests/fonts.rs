use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use vde_work::{
    FontClash, FontFileOutcome, FontToInstall, FontToRemove, FontsErrand, FontsTrouble,
};

const WALLS: &str = "/usr/bin/bwrap";

fn ttf_bytes(tag: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x00, 0x01, 0x00, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];

    bytes.extend_from_slice(tag);
    bytes
}

fn asked_as_root(
    fonts_root: &Path,
    errand: &FontsErrand,
) -> Result<Vec<FontFileOutcome>, FontsTrouble> {
    let mut helper = Command::new(WALLS)
        .args([
            "--unshare-all",
            "--die-with-parent",
            "--uid",
            "0",
            "--gid",
            "0",
        ])
        .args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
        .args([
            "--tmpfs",
            "/usr/local/share",
            "--dir",
            "/usr/local/share/fonts",
        ])
        .arg("--bind")
        .args([fonts_root, Path::new("/usr/local/share/fonts")])
        .args([env!("CARGO_BIN_EXE_vde-helper"), "fonts", "en"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let bytes = postcard::to_stdvec(errand).unwrap();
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

#[test]
fn the_helper_installs_and_removes_system_fonts_as_root_with_safe_modes() {
    if !Path::new(WALLS).exists() {
        println!("no bubblewrap is installed here");
        return;
    }

    let root = PathBuf::from(format!("/tmp/vde-helper-fonts-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    fs::create_dir_all(&root).unwrap();

    let payload = ttf_bytes(b"system-font");
    let installed = asked_as_root(
        &root,
        &FontsErrand::Install(vec![FontToInstall {
            family: "Harbor Sans".to_owned(),
            file_name: "Harbor.ttf".to_owned(),
            bytes: payload.clone(),
            clash: FontClash::Refuse,
        }]),
    );

    assert_eq!(
        installed,
        Ok(vec![FontFileOutcome::Installed {
            file_name: "Harbor.ttf".to_owned(),
            placed_name: "Harbor.ttf".to_owned(),
        }])
    );

    let family_dir = root.join("Harbor Sans");
    let font_file = family_dir.join("Harbor.ttf");
    let dir_meta = fs::metadata(&family_dir).unwrap();
    let file_meta = fs::metadata(&font_file).unwrap();

    assert_eq!(dir_meta.permissions().mode() & 0o777, 0o755);
    assert_eq!(file_meta.permissions().mode() & 0o777, 0o644);
    assert_eq!(fs::read(&font_file).unwrap(), payload);
    assert_eq!(file_meta.uid(), dir_meta.uid());

    let removed = asked_as_root(
        &root,
        &FontsErrand::Remove(vec![FontToRemove {
            family: "Harbor Sans".to_owned(),
            file_name: "Harbor.ttf".to_owned(),
        }]),
    );

    assert_eq!(
        removed,
        Ok(vec![FontFileOutcome::Removed {
            file_name: "Harbor.ttf".to_owned(),
        }])
    );
    assert!(!font_file.exists());
    assert!(!family_dir.exists());

    let _ = fs::remove_dir_all(&root);
}
