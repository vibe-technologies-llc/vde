use std::collections::BTreeSet;

use xtask::{
    layering::{Allowed, Stray, strays},
    manifests::Workspace,
};

use crate::{CORE_MANIFEST, ROOT_MANIFEST, VK_MANIFEST, sound, workspace};

const ALLOWED: Allowed<'static> = &[
    (
        "vde-compositor",
        &[
            "vde-aloud",
            "vde-color",
            "vde-config",
            "vde-core",
            "vde-dates",
            "vde-edid",
            "vde-input",
            "vde-kin",
            "vde-kms",
            "vde-nested",
            "vde-pace",
            "vde-protocol",
            "vde-render",
            "vde-seat",
            "vde-text",
            "vde-theme",
            "vde-vk",
            "vde-widgets",
            "vde-wm",
            "vde-words",
            "vde-words-build",
        ],
    ),
    ("vde-holds", &[]),
    ("vde-mice", &[]),
    ("vde-printing", &[]),
    (
        "vde-session",
        &["vde-config", "vde-core", "vde-greet", "vde-supervisor"],
    ),
    (
        "vde-x11",
        &[
            "vde-config",
            "vde-core",
            "vde-kin",
            "vde-protocol",
            "vde-seat",
        ],
    ),
    ("vde-pointers", &["vde-core", "vde-picture"]),
    (
        "vde-dm",
        &[
            "vde-core",
            "vde-fido",
            "vde-greet",
            "vde-kin",
            "vde-password",
            "vde-proof",
            "vde-vault",
        ],
    ),
    ("vde-seats", &["vde-core", "vde-greet", "vde-status"]),
    ("vde-password", &["vde-core"]),
    ("vde-proof", &["vde-password"]),
    ("vde-fido", &["vde-core", "vde-password", "vde-proof"]),
    (
        "vde-greeter",
        &[
            "vde-core",
            "vde-dates",
            "vde-greet",
            "vde-keys",
            "vde-password",
            "vde-picture",
            "vde-programs",
            "vde-proof",
            "vde-scenery",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-lock",
        &[
            "vde-config",
            "vde-core",
            "vde-dates",
            "vde-greet",
            "vde-keys",
            "vde-password",
            "vde-picture",
            "vde-scenery",
            "vde-status",
            "vde-toolkit",
            "vde-vault",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-panel",
        &[
            "vde-connections",
            "vde-core",
            "vde-dates",
            "vde-password",
            "vde-phones-client",
            "vde-picture",
            "vde-programs",
            "vde-search",
            "vde-start",
            "vde-status",
            "vde-taskbar",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-launcher",
        &[
            "vde-core",
            "vde-picture",
            "vde-programs",
            "vde-search",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-clipboard",
        &[
            "vde-core",
            "vde-emoji",
            "vde-picture",
            "vde-programs",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-connections",
        &[
            "vde-core",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-consent",
        &[
            "vde-core",
            "vde-password",
            "vde-picture",
            "vde-programs",
            "vde-proof",
            "vde-secrets-client",
            "vde-status",
            "vde-toolkit",
            "vde-vault",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-notifications",
        &[
            "vde-apart",
            "vde-core",
            "vde-dates",
            "vde-kin",
            "vde-picture",
            "vde-programs",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-wallpaper",
        &[
            "vde-core",
            "vde-greet",
            "vde-picture",
            "vde-scenery",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-keys",
        &["vde-core", "vde-toolkit", "vde-words", "vde-words-build"],
    ),
    (
        "vde-hands",
        &[
            "vde-core",
            "vde-keys",
            "vde-picture",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-afar",
        &[
            "vde-core",
            "vde-phones-client",
            "vde-sftp",
            "vde-shares",
            "vde-tether",
        ],
    ),
    ("vde-sftp", &[]),
    ("vde-secrets-client", &["vde-core", "vde-vault"]),
    (
        "vde-askpass",
        &[
            "vde-config",
            "vde-core",
            "vde-kin",
            "vde-secrets-client",
            "vde-vault",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-secrets",
        &[
            "vde-config",
            "vde-core",
            "vde-kin",
            "vde-programs",
            "vde-shares",
            "vde-vault",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    ("vde-stream", &["vde-core"]),
    (
        "vde-cast",
        &[
            "vde-color",
            "vde-core",
            "vde-protocol",
            "vde-render",
            "vde-stream",
            "vde-wayland",
        ],
    ),
    (
        "vde-film",
        &[
            "vde-color",
            "vde-core",
            "vde-filming",
            "vde-render",
            "vde-status",
            "vde-wayland",
        ],
    ),
    (
        "vde-filming",
        &["vde-coding", "vde-core", "vde-reel", "vde-status"],
    ),
    ("vde-coding", &["vde-core"]),
    ("vde-dates", &["vde-config", "vde-words"]),
    (
        "vde-start",
        &[
            "vde-config",
            "vde-core",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-taskbar",
        &[
            "vde-config",
            "vde-core",
            "vde-dates",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-scenery",
        &[
            "vde-core",
            "vde-picture",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-compress",
        &[
            "vde-core",
            "vde-programs",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-files",
        &[
            "vde-apart",
            "vde-compress",
            "vde-core",
            "vde-dates",
            "vde-phones-client",
            "vde-picture",
            "vde-programs",
            "vde-shares",
            "vde-sqlite",
            "vde-status",
            "vde-toolkit",
            "vde-vault",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    ("vde-wallets", &["vde-core", "vde-vault"]),
    (
        "vde-tasks",
        &[
            "vde-core",
            "vde-dates",
            "vde-load",
            "vde-picture",
            "vde-programs",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-weather",
        &[
            "vde-core",
            "vde-dates",
            "vde-fetching",
            "vde-picture",
            "vde-programs",
            "vde-sky",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-calculator",
        &[
            "vde-core",
            "vde-dates",
            "vde-picture",
            "vde-programs",
            "vde-sums",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-fonts",
        &[
            "vde-core",
            "vde-dates",
            "vde-faces",
            "vde-picture",
            "vde-programs",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-archive",
        &[
            "vde-apart",
            "vde-compress",
            "vde-core",
            "vde-dates",
            "vde-packing",
            "vde-picture",
            "vde-programs",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-asking",
        &["vde-core", "vde-fetching", "vde-words", "vde-words-build"],
    ),
    (
        "vde-services",
        &[
            "vde-asking",
            "vde-core",
            "vde-document",
            "vde-programs",
            "vde-secrets-client",
            "vde-syntax",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-fetch",
        &[
            "vde-asking",
            "vde-core",
            "vde-dates",
            "vde-document",
            "vde-fetching",
            "vde-picture",
            "vde-programs",
            "vde-secrets-client",
            "vde-services",
            "vde-sqlite",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-disks",
        &[
            "vde-core",
            "vde-dates",
            "vde-drives",
            "vde-picture",
            "vde-programs",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    ("vde-eye", &["vde-core", "vde-picture", "vde-stream"]),
    (
        "vde-camera",
        &[
            "vde-core",
            "vde-eye",
            "vde-filming",
            "vde-picture",
            "vde-programs",
            "vde-status",
            "vde-stream",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-space",
        &[
            "vde-core",
            "vde-picture",
            "vde-programs",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-keyring",
        &[
            "vde-core",
            "vde-dates",
            "vde-password",
            "vde-picture",
            "vde-programs",
            "vde-toolkit",
            "vde-vault",
            "vde-wallets",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-pdf",
        &[
            "vde-apart",
            "vde-core",
            "vde-dates",
            "vde-paged",
            "vde-picture",
            "vde-programs",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-portal",
        &[
            "vde-config",
            "vde-core",
            "vde-load",
            "vde-pads",
            "vde-programs",
            "vde-protocol",
            "vde-status",
            "vde-theme",
            "vde-wayland",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-shares",
        &[
            "vde-core",
            "vde-secrets-client",
            "vde-vault",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-shot",
        &[
            "vde-asking",
            "vde-core",
            "vde-picture",
            "vde-programs",
            "vde-services",
            "vde-status",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-view",
        &[
            "vde-core",
            "vde-dates",
            "vde-picture",
            "vde-programs",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-begin",
        &["vde-config", "vde-kin", "vde-words", "vde-words-build"],
    ),
    ("vde-bpf", &[]),
    ("vde-reel", &[]),
    ("vde-aloud", &[]),
    (
        "vde-helper",
        &[
            "vde-bpf",
            "vde-core",
            "vde-fido",
            "vde-mice",
            "vde-password",
            "vde-printing",
            "vde-proof",
            "vde-traffic",
            "vde-work",
        ],
    ),
    (
        "vde-work",
        &[
            "vde-apart",
            "vde-config",
            "vde-core",
            "vde-load",
            "vde-mice",
            "vde-packing",
            "vde-printing",
            "vde-programs",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-editor",
        &[
            "vde-core",
            "vde-dates",
            "vde-document",
            "vde-picture",
            "vde-programs",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-terminal",
        &[
            "vde-core",
            "vde-picture",
            "vde-programs",
            "vde-pty",
            "vde-status",
            "vde-toolkit",
            "vde-vt",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    ("vde-tether", &[]),
    ("vde-phones-client", &["vde-kin"]),
    (
        "vde-phones",
        &[
            "vde-config",
            "vde-core",
            "vde-kin",
            "vde-phones-client",
            "vde-picture",
            "vde-programs",
            "vde-protocol",
            "vde-tether",
            "vde-wayland",
            "vde-words",
            "vde-words-build",
        ],
    ),
    (
        "vde-settings",
        &[
            "vde-asking",
            "vde-color",
            "vde-config",
            "vde-connections",
            "vde-core",
            "vde-dates",
            "vde-edid",
            "vde-eye",
            "vde-input",
            "vde-mice",
            "vde-pads",
            "vde-password",
            "vde-phones-client",
            "vde-picture",
            "vde-printing",
            "vde-programs",
            "vde-scenery",
            "vde-services",
            "vde-start",
            "vde-status",
            "vde-stream",
            "vde-taskbar",
            "vde-theme",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-search",
        &[
            "vde-core",
            "vde-programs",
            "vde-status",
            "vde-sums",
            "vde-toolkit",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-toolkit",
        &[
            "vde-aloud",
            "vde-color",
            "vde-config",
            "vde-core",
            "vde-dates",
            "vde-document",
            "vde-pace",
            "vde-render",
            "vde-syntax",
            "vde-text",
            "vde-theme",
            "vde-wayland",
            "vde-widgets",
            "vde-words",
            "vde-words-build",
        ],
    ),
    ("vde-wayland", &["vde-color", "vde-core", "vde-protocol"]),
    (
        "vde-render",
        &[
            "vde-coding",
            "vde-color",
            "vde-core",
            "vde-text",
            "vde-vk",
            "vde-widgets",
        ],
    ),
    (
        "vde-config",
        &["vde-core", "vde-theme", "vde-words", "vde-words-build"],
    ),
    ("vde-document", &["vde-core"]),
    (
        "vde-syntax",
        &["vde-document", "vde-words", "vde-words-build"],
    ),
    ("vde-theme", &["vde-core", "vde-words", "vde-words-build"]),
    ("vde-text", &["vde-core"]),
    (
        "vde-faces",
        &[
            "vde-apart",
            "vde-core",
            "vde-packing",
            "vde-text",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    (
        "vde-widgets",
        &["vde-core", "vde-theme", "vde-words", "vde-words-build"],
    ),
    ("vde-wm", &["vde-core"]),
    ("vde-input", &["vde-core"]),
    ("vde-pads", &["vde-config"]),
    ("vde-kin", &[]),
    ("vde-load", &[]),
    ("vde-drives", &["vde-core", "vde-packing"]),
    ("vde-kms", &["vde-color", "vde-core"]),
    (
        "vde-nested",
        &["vde-color", "vde-core", "vde-input", "vde-kms"],
    ),
    ("vde-vk", &["vde-core"]),
    ("vde-vt-pictures", &["vde-core"]),
    ("vde-vt", &["vde-core", "vde-vt-pictures"]),
    ("vde-pty", &["vde-vt"]),
    ("vde-color", &[]),
    ("vde-buds", &[]),
    ("vde-edid", &[]),
    ("vde-pace", &[]),
    ("vde-packing", &["vde-apart", "vde-core"]),
    ("vde-paged", &["vde-apart", "vde-core"]),
    ("vde-apart", &["vde-core"]),
    ("vde-picture", &["vde-apart", "vde-color", "vde-core"]),
    ("vde-seat", &[]),
    ("vde-greet", &["vde-core"]),
    ("vde-vault", &["vde-core", "vde-kin"]),
    (
        "vde-programs",
        &[
            "vde-config",
            "vde-core",
            "vde-kin",
            "vde-pads",
            "vde-picture",
            "vde-theme",
            "vde-words",
            "vde-words-build",
        ],
    ),
    ("vde-protocol", &[]),
    (
        "vde-status",
        &[
            "vde-buds",
            "vde-config",
            "vde-core",
            "vde-dates",
            "vde-edid",
            "vde-fido",
            "vde-greet",
            "vde-password",
            "vde-stream",
            "vde-words",
            "vde-words-build",
            "vde-work",
        ],
    ),
    ("vde-fetching", &["vde-sftp"]),
    ("vde-sky", &["vde-fetching", "vde-words", "vde-words-build"]),
    ("vde-sqlite", &[]),
    ("vde-seeing", &[]),
    ("vde-keeping", &["vde-core", "vde-packing"]),
    ("vde-sums", &[]),
    ("vde-supervisor", &[]),
    ("vde-traffic", &["vde-bpf", "vde-load"]),
    ("vde-words", &["vde-words-build"]),
    ("vde-words-build", &[]),
    ("vde-core", &["vde-color"]),
    ("vde-emoji", &["vde-config", "vde-words"]),
    ("xtask", &["vde-emoji", "vde-words", "vde-words-build"]),
];
const SMALL: Allowed<'static> = &[("vde-core", &[]), ("vde-vk", &["vde-core"])];

#[test]
fn no_crate_reaches_one_the_graph_keeps_from_it() {
    let workspace = Workspace::read(&crate::root()).expect("the workspace's manifests");

    let found: Vec<String> = strays(&workspace, ALLOWED)
        .iter()
        .map(ToString::to_string)
        .collect();

    assert!(
        found.is_empty(),
        "the crate graph is broken:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_graph_reaches_only_crates_it_places() {
    let placed: Vec<&str> = ALLOWED.iter().map(|(placed, _)| *placed).collect();

    for (from, reachable) in ALLOWED {
        for to in *reachable {
            assert!(
                placed.contains(to),
                "{from} may reach {to}, which the graph does not place"
            );
            assert_ne!(from, to);
        }
    }
}

const PROCESSES: [&str; 41] = [
    "vde-afar",
    "vde-archive",
    "vde-askpass",
    "vde-begin",
    "vde-calculator",
    "vde-weather",
    "vde-camera",
    "vde-cast",
    "vde-clipboard",
    "vde-compositor",
    "vde-consent",
    "vde-disks",
    "vde-dm",
    "vde-editor",
    "vde-fetch",
    "vde-files",
    "vde-film",
    "vde-fonts",
    "vde-greeter",
    "vde-hands",
    "vde-helper",
    "vde-keyring",
    "vde-launcher",
    "vde-lock",
    "vde-notifications",
    "vde-panel",
    "vde-pdf",
    "vde-phones",
    "vde-pointers",
    "vde-portal",
    "vde-seats",
    "vde-secrets",
    "vde-session",
    "vde-settings",
    "vde-shot",
    "vde-space",
    "vde-tasks",
    "vde-terminal",
    "vde-view",
    "vde-wallpaper",
    "vde-x11",
];

fn reached_from(from: &str) -> BTreeSet<&'static str> {
    let mut reached = BTreeSet::new();
    let mut ahead = vec![from];

    while let Some(next) = ahead.pop() {
        let below = ALLOWED
            .iter()
            .find(|(placed, _)| *placed == next)
            .map_or(&[][..], |(_, below)| below);

        for to in below {
            if reached.insert(*to) {
                ahead.push(to);
            }
        }
    }

    reached
}

#[test]
fn no_process_of_the_desktop_is_built_into_another() {
    for (from, reachable) in ALLOWED {
        for process in PROCESSES {
            assert!(!reachable.contains(&process), "{from} reaches {process}");
        }
    }
}

#[test]
fn what_keeps_the_desktop_up_reaches_neither_the_gpu_nor_wayland_nor_the_toolkit() {
    for keeper in ["vde-session", "vde-dm"] {
        let reached = reached_from(keeper);

        for fragile in ["vde-vk", "vde-render", "vde-wayland", "vde-toolkit"] {
            assert!(!reached.contains(fragile), "{keeper} reaches {fragile}");
        }
    }
}

#[test]
fn a_compositor_built_as_usual_has_nothing_of_the_one_in_a_window() {
    let path = crate::root().join("crates/vde-compositor/Cargo.toml");
    let manifest = std::fs::read_to_string(path).expect("the compositor's manifest");

    assert!(manifest.contains("nested = [\"dep:vde-nested\"]"));
    assert!(manifest.contains("vde-nested = { workspace = true, optional = true }"));
    assert!(!manifest.contains("default = ["));
}

#[test]
fn the_compositor_never_reaches_the_toolkit() {
    assert!(!reached_from("vde-compositor").contains("vde-toolkit"));
}

#[test]
fn an_allowed_edge_and_a_crate_from_outside_both_pass() {
    assert_eq!(strays(&sound(), SMALL), []);
}

#[test]
fn an_edge_outside_the_graph_is_refused_whatever_table_declares_it() {
    let tables = [
        "dependencies",
        "dev-dependencies",
        "build-dependencies",
        "target.'cfg(unix)'.dependencies",
    ];

    for table in tables {
        let core = format!("{CORE_MANIFEST}\n[{table}]\nvde-vk.workspace = true\n")
            .replace("[dependencies]\nthiserror.workspace = true\n\n", "");

        assert_eq!(
            strays(&workspace(ROOT_MANIFEST, &core, VK_MANIFEST), SMALL),
            [Stray::Edge {
                from: "vde-core".to_owned(),
                to: "vde-vk".to_owned(),
            }],
            "{table}"
        );
    }
}

#[test]
fn a_member_the_graph_does_not_place_is_refused() {
    let without_vk: Allowed<'static> = &[("vde-core", &[])];

    assert_eq!(
        strays(&sound(), without_vk),
        [Stray::Unplanned {
            member: "vde-vk".to_owned(),
        }]
    );
}

#[test]
fn a_crate_the_graph_places_that_is_not_built_is_refused() {
    let with_one_more: Allowed<'static> = &[
        ("vde-core", &[]),
        ("vde-vk", &["vde-core"]),
        ("vde-win32", &[]),
    ];

    assert_eq!(
        strays(&sound(), with_one_more),
        [Stray::Unbuilt {
            planned: "vde-win32".to_owned(),
        }]
    );
}
