use std::{
    collections::BTreeSet,
    env, fs,
    io::{Read, Write},
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Stdio},
};

use vde_work::{MouseAddress, MouseDone, MouseErrand, MouseSlot, MouseTrouble};

const WALLS: &str = "/usr/bin/bwrap";
const POLICY: &str = include_str!("../../../packaging/vde.policy");

const RAW_HIDPP_DESC: [u8; 16] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x02, 0xa1, 0x01, 0xc0,
];
const RAW_KEYBOARD_DESC: [u8; 7] = [0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0xc0];
const RAW_MOUSE_DESC: [u8; 7] = [0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0xc0];

fn asked_in_sandbox(
    sysfs_hidraw: &Path,
    dev_dir: &Path,
    errand: &MouseErrand,
) -> (Result<MouseDone, MouseTrouble>, String) {
    let mut helper = Command::new(WALLS)
        .args(["--unshare-all", "--die-with-parent", "--uid", "0"])
        .args(["--ro-bind", "/", "/", "--proc", "/proc"])
        .args(["--tmpfs", "/dev"])
        .args(["--tmpfs", "/sys", "--dir", "/sys/class"])
        .arg("--ro-bind")
        .args([sysfs_hidraw, Path::new("/sys/class/hidraw")])
        .arg("--bind")
        .args([dev_dir, Path::new("/dev")])
        .args([env!("CARGO_BIN_EXE_vde-helper"), "mice", "en"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let bytes = postcard::to_stdvec(errand).unwrap();
    let mut asks = helper.stdin.take().unwrap();
    let mut answer = Vec::new();
    let mut stderr = String::new();

    asks.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
    asks.write_all(&bytes).unwrap();
    drop(asks);

    helper
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut answer)
        .unwrap();
    helper
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();

    assert!(helper.wait().unwrap().success());

    (postcard::from_bytes(&answer[8..]).unwrap(), stderr)
}

#[test]
fn the_mice_helper_refuses_paths_keyboards_symlinks_and_non_character_nodes_and_prints_nothing() {
    if !Path::new(WALLS).exists() {
        println!("no bubblewrap is installed here");
        return;
    }

    let root = env::temp_dir().join(format!("vde-helper-mice-{}", std::process::id()));
    let sysfs = root.join("hidraw");
    let dev = root.join("dev");

    let _ = fs::remove_dir_all(&root);

    fs::create_dir_all(&dev).unwrap();

    let add_sysfs = |node: &str, vid: u16, pid: u16, name: &str, desc: &[u8]| {
        let dir = sysfs.join(node);

        fs::create_dir_all(dir.join("device")).unwrap();
        fs::write(dir.join("dev"), "240:0\n").unwrap();
        fs::write(
            dir.join("device/uevent"),
            format!(
                "HID_ID=0003:{vid:08X}:{pid:08X}\nHID_NAME={name}\nHID_PHYS=usb-{node}/input0\n"
            ),
        )
        .unwrap();
        fs::write(dir.join("device/report_descriptor"), desc).unwrap();
    };

    add_sysfs("hidraw0", 0x046d, 0xc094, "Fake HID++", &RAW_HIDPP_DESC);
    add_sysfs("hidraw1", 0x046d, 0xc332, "Keyboard", &RAW_KEYBOARD_DESC);
    add_sysfs("hidraw2", 0x1b1c, 0x1b94, "Other Mouse", &RAW_MOUSE_DESC);
    add_sysfs("hidraw3", 0x046d, 0xc094, "Symlink HID++", &RAW_HIDPP_DESC);
    add_sysfs("hidraw4", 0x1532, 0x00ff, "Unlisted Razer", &RAW_MOUSE_DESC);

    fs::write(dev.join("hidraw0"), b"not a char device").unwrap();
    symlink(dev.join("hidraw0"), dev.join("hidraw3")).unwrap();

    let ask = |errand: &MouseErrand| {
        let (done, stderr) = asked_in_sandbox(&sysfs, &dev, errand);

        assert!(stderr.is_empty(), "helper printed to stderr: {stderr}");
        done
    };

    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "../etc/passwd".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::NotADevice)
    );
    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "event0".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::NotADevice)
    );
    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "hidraw1".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::NotAMouse)
    );
    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "hidraw2".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::NotSupported)
    );
    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "hidraw0".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::NotADevice)
    );
    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "hidraw3".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::Io)
    );

    assert_eq!(
        ask(&MouseErrand::Read {
            target: MouseAddress {
                node: "hidraw4".to_owned(),
                slot: MouseSlot::Direct,
            },
        }),
        Err(MouseTrouble::NotSupported)
    );

    let listed = ask(&MouseErrand::List).unwrap();

    assert!(matches!(listed, MouseDone::Listed(items) if items.len() == 2));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_polkit_policy_is_well_formed_and_only_the_active_seat_may_change_mice() {
    let document = roxmltree::Document::parse_with_options(
        POLICY,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .expect("valid polkit XML");
    let root = document.root_element();

    assert_eq!(root.tag_name().name(), "policyconfig");

    let mut ids = BTreeSet::new();
    let mut argv1s = BTreeSet::new();
    let mut saw_mice = false;

    for action in root
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "action")
    {
        let id = action.attribute("id").expect("action id");

        assert!(ids.insert(id), "duplicate action id {id}");

        let path = action
            .children()
            .find(|node| {
                node.tag_name().name() == "annotate"
                    && node.attribute("key") == Some("org.freedesktop.policykit.exec.path")
            })
            .and_then(|node| node.text())
            .expect("exec.path");

        assert_eq!(path, "/usr/lib/vde/vde-helper");

        let argv1 = action
            .children()
            .find(|node| {
                node.tag_name().name() == "annotate"
                    && node.attribute("key") == Some("org.freedesktop.policykit.exec.argv1")
            })
            .and_then(|node| node.text())
            .expect("exec.argv1");

        assert!(argv1s.insert(argv1), "duplicate argv1 {argv1}");

        let defaults = action
            .children()
            .find(|node| node.tag_name().name() == "defaults")
            .expect("defaults");
        let default_of = |tag: &str| {
            defaults
                .children()
                .find(|node| node.tag_name().name() == tag)
                .and_then(|node| node.text())
                .expect(tag)
        };

        for tag in ["allow_any", "allow_inactive", "allow_active"] {
            let value = default_of(tag);

            assert!(
                matches!(
                    value,
                    "no" | "auth_self"
                        | "auth_admin"
                        | "auth_self_keep"
                        | "auth_admin_keep"
                        | "yes"
                ),
                "unexpected polkit default {value} for {id}/{tag}"
            );
        }

        if id == "vde.helper.mice" {
            saw_mice = true;

            assert_eq!(argv1, "mice");
            assert_eq!(default_of("allow_any"), "no");
            assert_eq!(default_of("allow_inactive"), "no");
            assert_eq!(default_of("allow_active"), "yes");
        }
    }

    assert!(saw_mice, "missing vde.helper.mice action");
}
