use std::{
    cmp::Reverse,
    ffi::OsString,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::count::{DiskSpace, Folded, Node, Snapshot};

pub const GB: u64 = 1_000_000_000;
const WORDS: [&str; 16] = [
    "2026",
    "2025",
    "2024",
    "Exports",
    "Raw",
    "Assets",
    "Scans",
    "Cache",
    "Old",
    "Shared",
    "Textures",
    "Sound",
    "Drafts",
    "Originals",
    "Prints",
    "Data",
];

pub struct Chance(u64);

impl Chance {
    pub const fn new() -> Self {
        Self(7)
    }

    fn next(&mut self) -> f64 {
        self.0 = (self.0 * 9301 + 49297) % 233_280;
        self.0 as f64 / 233_280.0
    }
}

pub fn folder(name: &str, gigabytes: f64, children: Vec<Node>) -> Node {
    Node {
        name: OsString::from(name),
        shown: name.to_owned(),
        bytes: (gigabytes * GB as f64) as u64,
        items: 12,
        changed: two_days_ago(),
        is_folder: true,
        children,
        ..Node::default()
    }
}

pub fn file(name: &str, gigabytes: f64) -> Node {
    Node {
        items: 1,
        is_folder: false,
        ..folder(name, gigabytes, Vec::new())
    }
}

fn two_days_ago() -> i64 {
    const TWO_DAYS: u64 = 2 * 24 * 3600 + 600;

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            since.as_secs().saturating_sub(TWO_DAYS).cast_signed()
        })
}

pub fn filled(mut node: Node, depth: usize, chance: &mut Chance) -> Node {
    const LEAST: f64 = 0.15;

    if !node.is_folder {
        return node;
    }

    let whole = node.bytes as f64 / GB as f64;

    if node.children.is_empty() && depth > 0 && whole > LEAST {
        let mut left = whole * (0.72 + chance.next() * 0.28);
        let many = 2 + (chance.next() * 4.0) as usize;

        for place in 0..many {
            if left <= whole * 0.04 {
                break;
            }

            let size = if place + 1 == many {
                left
            } else {
                left * (0.35 + chance.next() * 0.35)
            };
            let name = WORDS[(chance.next() * WORDS.len() as f64) as usize];
            let name = if node.children.iter().any(|child| child.shown == name) {
                format!("{name} {place}")
            } else {
                name.to_owned()
            };

            node.children.push(if chance.next() < 0.34 {
                file(&name, size)
            } else {
                folder(&name, size, Vec::new())
            });
            left -= size;
        }
    }

    node.children = node
        .children
        .into_iter()
        .map(|child| filled(child, depth.saturating_sub(1), chance))
        .collect();
    node.children.sort_by_key(|child| Reverse(child.bytes));

    let within: u64 = node
        .children
        .iter()
        .map(|child| child.items + u64::from(child.is_folder))
        .sum();

    node.items = node.items.max(within);
    node.rank_children();
    node
}

fn counted(root: Node, items: u64) -> Snapshot {
    Snapshot {
        root_path: PathBuf::from("/home/person"),
        root: Node {
            items,
            ..filled(root, 5, &mut Chance::new())
        },
        space: Some(DiskSpace {
            free: 482 * GB,
            whole: 1000 * GB,
        }),
        is_done: true,
        ..Snapshot::default()
    }
}

fn smaller(count: u64, gigabytes: f64) -> Folded {
    Folded {
        count,
        bytes: (gigabytes * GB as f64) as u64,
        items: count,
    }
}

pub fn home() -> Snapshot {
    let videos = folder(
        "Videos",
        118.0,
        vec![
            folder(
                "Harbour film",
                62.0,
                vec![
                    folder("Exports", 31.0, vec![file("harbour-film-4k.mov", 19.4)]),
                    folder(
                        "Footage",
                        22.0,
                        vec![
                            folder("Day 2", 9.0, Vec::new()),
                            folder("Day 1", 8.0, Vec::new()),
                        ],
                    ),
                    folder("Proxy", 6.0, Vec::new()),
                ],
            ),
            folder(
                "Trip north",
                34.0,
                vec![
                    folder("Camera A", 19.0, Vec::new()),
                    folder("Drone", 11.0, Vec::new()),
                ],
            ),
            folder("Archive", 14.0, Vec::new()),
            file("talk-at-the-pier.mkv", 8.0),
        ],
    );
    let projects = folder(
        "Projects",
        59.0,
        vec![
            folder(
                "harbour-site",
                31.0,
                vec![folder(
                    "target",
                    28.0,
                    vec![
                        folder("release", 15.0, Vec::new()),
                        folder("debug", 11.0, Vec::new()),
                    ],
                )],
            ),
            folder("tide-tables", 15.0, Vec::new()),
            folder("lighthouse", 9.0, Vec::new()),
        ],
    );
    let games = Node {
        items: 12_713,
        ..folder(
            "Games",
            42.0,
            vec![
                folder("Nordic", 26.0, vec![folder("Assets", 20.0, Vec::new())]),
                folder("Chess", 9.0, Vec::new()),
                folder("Saves", 5.0, Vec::new()),
            ],
        )
    };
    let photos = folder(
        "Photos",
        22.0,
        vec![
            folder("2026", 11.0, Vec::new()),
            folder("2025", 6.0, Vec::new()),
            folder("Scans", 4.0, Vec::new()),
        ],
    );
    let downloads = folder(
        "Downloads",
        12.0,
        vec![
            file("aurora-44-live.iso", 6.4),
            file("maps-northport.zip", 2.8),
        ],
    );

    let root = folder(
        "Home",
        264.3,
        vec![
            videos,
            projects,
            games,
            photos,
            downloads,
            folder("Caches", 8.1, Vec::new()),
        ],
    );

    counted(
        Node {
            folded: smaller(9, 3.2),
            ..root
        },
        124_810,
    )
}

pub fn full_home() -> Snapshot {
    let root = folder(
        "Home",
        412.0,
        vec![
            folder(
                "Norðurljós – Ljósmyndasafn og kvikmyndir 2019–2026",
                131.0,
                vec![
                    folder(
                        "Óklippt efni frá Vestfjörðum",
                        70.0,
                        vec![folder("Myndavél A", 40.0, Vec::new())],
                    ),
                    folder("Útflutningur", 38.0, Vec::new()),
                ],
            ),
            folder(
                "Заметки о путешествиях и морских картах",
                74.0,
                vec![
                    folder("Северное море", 41.0, Vec::new()),
                    folder("Карты", 20.0, Vec::new()),
                ],
            ),
            folder(
                "Backup of the old laptop, do not delete before March",
                61.0,
                vec![folder("Users", 48.0, Vec::new())],
            ),
            folder("Videos", 44.0, Vec::new()),
            folder("Projects", 31.0, Vec::new()),
            folder("Games", 22.0, Vec::new()),
            folder("写真と動画のバックアップ", 14.0, Vec::new()),
            folder("Photos", 9.4, Vec::new()),
            file(
                "harbour-film-final-version-4k-60fps-graded-reviewed.mov",
                8.2,
            ),
            folder("Downloads", 6.1, Vec::new()),
            folder("Caches", 4.4, Vec::new()),
            folder("Mail", 2.1, Vec::new()),
            folder("Documents", 1.9, Vec::new()),
            folder("Music", 1.6, Vec::new()),
            folder("Fonts and templates for the association", 0.9, Vec::new()),
        ],
    );

    counted(
        Node {
            folded: smaller(31, 0.4),
            ..root
        },
        318_204,
    )
}

pub fn half_counted_home() -> Snapshot {
    const SO_FAR: [(&str, u64); 5] = [
        ("Videos", 68),
        ("Projects", 41),
        ("Photos", 20),
        ("Downloads", 14),
        ("Games", 18),
    ];

    let mut snapshot = home();

    let root = &mut snapshot.root;

    root.children = SO_FAR
        .into_iter()
        .map(|(name, gigabytes)| {
            let whole = root
                .children
                .iter()
                .find(|child| child.shown == name)
                .unwrap();
            let bytes = gigabytes * GB;

            shrunk(whole, bytes as f64 / whole.bytes as f64)
        })
        .collect();

    let games = root.children.last_mut().unwrap();

    games.is_scanning = true;
    games.children.clear();
    root.bytes = 161 * GB;
    root.folded = Folded::default();
    root.is_scanning = true;
    root.rank_children();
    snapshot.scanning_at = Some(PathBuf::from("Games/Nordic/Assets"));
    snapshot.is_done = false;
    snapshot
}

fn shrunk(node: &Node, by: f64) -> Node {
    Node {
        bytes: (node.bytes as f64 * by).round() as u64,
        children: node
            .children
            .iter()
            .map(|child| shrunk(child, by))
            .collect(),
        ..node.clone()
    }
}

pub fn empty_home() -> Snapshot {
    Snapshot {
        root: folder("Empty folder", 0.0, Vec::new()),
        root_path: PathBuf::from("/home/person/Empty folder"),
        ..home()
    }
}

pub fn with_an_empty_folder() -> Snapshot {
    let mut snapshot = home();

    snapshot
        .root
        .children
        .push(folder("Nothing", 0.0, Vec::new()));
    snapshot
}

pub fn a_large_tree() -> Snapshot {
    grown(&[24, 16, 8, 4, 2])
}

pub fn many_parts() -> Snapshot {
    grown(&[9, 7, 5, 4, 3])
}

fn grown(below: &[u64]) -> Snapshot {
    fn tree(name: String, bytes: u64, below: &[u64]) -> Node {
        let mut children = Vec::new();
        let mut items = 1;

        if let Some((many, deeper)) = below.split_first() {
            let whole: u64 = (1..=*many).map(|one| one + 4).sum();

            for place in 0..*many {
                let child = tree(
                    format!("{name} {place}"),
                    bytes * (many - place + 4) / whole,
                    deeper,
                );

                items += child.items;
                children.push(child);
            }
        }

        let mut node = Node {
            name: OsString::from(&name),
            shown: name,
            bytes,
            items,
            is_folder: !below.is_empty(),
            children,
            ..Node::default()
        };

        node.rank_children();
        node
    }

    Snapshot {
        root: tree("F".to_owned(), 900 * GB, below),
        ..home()
    }
}
