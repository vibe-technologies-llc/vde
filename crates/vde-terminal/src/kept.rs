use std::{
    ffi::OsStr,
    fmt::Write as _,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Read, Write as _},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    str::SplitWhitespace,
};

use vde_toolkit::{GridFit, widgets::SplitShape};

use crate::errand::{in_hex, out_of_hex};

const HEADING: &str = "vde terminal windows 1";
const NOTHING: &str = "-";
const DEEPEST: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Leaf {
    pub number: u64,
    pub folder: Option<PathBuf>,
    pub fit: Option<GridFit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeptTab<L = Leaf> {
    pub name: Option<String>,
    pub focused: usize,
    pub is_filled: bool,
    pub split: SplitShape<L>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeptWindow<L = Leaf> {
    pub focused: usize,
    pub tabs: Vec<KeptTab<L>>,
}

impl<L> Default for KeptWindow<L> {
    fn default() -> Self {
        Self {
            focused: 0,
            tabs: Vec::new(),
        }
    }
}

impl<L> KeptWindow<L> {
    pub fn seen_at_once(&self) -> Vec<&L> {
        let Some(tab) = self.tabs.get(self.focused).or_else(|| self.tabs.last()) else {
            return Vec::new();
        };
        let mut leaves = Vec::new();

        gather(&tab.split, &mut leaves);

        if tab.is_filled {
            leaves = leaves.get(tab.focused).copied().into_iter().collect();
        }

        leaves
    }

    pub fn leaves(&self) -> Vec<&L> {
        let mut leaves = Vec::new();

        self.tabs
            .iter()
            .for_each(|tab| gather(&tab.split, &mut leaves));
        leaves
    }

    pub fn with_each<K>(self, done: &mut impl FnMut(L) -> K) -> KeptWindow<K> {
        KeptWindow {
            focused: self.focused,
            tabs: self
                .tabs
                .into_iter()
                .map(|tab| KeptTab {
                    name: tab.name,
                    focused: tab.focused,
                    is_filled: tab.is_filled,
                    split: each(tab.split, done),
                })
                .collect(),
        }
    }
}

pub fn written(windows: &[KeptWindow]) -> String {
    let mut text = format!("{HEADING}\n");

    for window in windows {
        line(&mut text, format_args!("window {}", window.focused));

        for tab in &window.tabs {
            line(
                &mut text,
                format_args!(
                    "tab {} {} {}",
                    tab.focused,
                    u8::from(tab.is_filled),
                    hex_or_nothing(tab.name.as_ref().map(OsStr::new))
                ),
            );
            write_split(&tab.split, &mut text);
        }
    }

    text
}

pub fn understood(text: &str) -> Option<Vec<KeptWindow>> {
    let mut lines = text.lines().map(str::split_whitespace).peekable();
    let mut windows = Vec::new();

    if text.lines().next()? != HEADING {
        return None;
    }

    lines.next();

    while let Some(mut words) = lines.next() {
        match words.next()? {
            "window" => windows.push(KeptWindow {
                focused: number(&mut words)?,
                tabs: Vec::new(),
            }),

            "tab" => {
                let focused = number(&mut words)?;
                let is_filled = words.next()? == "1";
                let name = value(&mut words)?.map(|name| name.to_string_lossy().into_owned());

                windows.last_mut()?.tabs.push(KeptTab {
                    name,
                    focused,
                    is_filled,
                    split: read_split(&mut lines, 0)?,
                });
            }

            _ => return None,
        }
    }

    windows.retain(|window: &KeptWindow| !window.tabs.is_empty());
    Some(windows)
}

pub fn read_private(path: &Path) -> io::Result<String> {
    const LARGEST: u64 = 1 << 20;

    let mut text = String::new();

    fs::File::open(path)?
        .take(LARGEST)
        .read_to_string(&mut text)?;
    Ok(text)
}

pub fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let beside = path.with_extension("new");

    if let Some(folder) = path.parent() {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }

    remove(&beside)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&beside)?
        .write_all(text.as_bytes())?;
    fs::rename(&beside, path)
}

pub fn remove(path: &Path) -> io::Result<()> {
    fs::remove_file(path).or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(error)
        }
    })
}

fn gather<'a, L>(split: &'a SplitShape<L>, into: &mut Vec<&'a L>) {
    match split {
        SplitShape::One(leaf) => into.push(leaf),
        SplitShape::Two { both, .. } => both.iter().for_each(|part| gather(part, into)),
    }
}

fn each<L, K>(split: SplitShape<L>, done: &mut impl FnMut(L) -> K) -> SplitShape<K> {
    match split {
        SplitShape::One(leaf) => SplitShape::One(done(leaf)),

        SplitShape::Two {
            is_across,
            share,
            both,
        } => SplitShape::Two {
            is_across,
            share,
            both: Box::new(both.map(|part| each(part, done))),
        },
    }
}

fn line(text: &mut String, words: std::fmt::Arguments<'_>) {
    let written = writeln!(text, "{words}");

    debug_assert!(written.is_ok());
}

fn hex_or_nothing(value: Option<&OsStr>) -> String {
    value
        .filter(|value| !value.is_empty())
        .map_or_else(|| NOTHING.to_owned(), in_hex)
}

fn write_split(split: &SplitShape<Leaf>, text: &mut String) {
    match split {
        SplitShape::One(leaf) => {
            let folder = leaf.folder.as_ref().map(|folder| folder.as_os_str());

            line(
                text,
                format_args!(
                    "pane {} {}{}",
                    leaf.number,
                    hex_or_nothing(folder),
                    leaf.fit
                        .map(|fit| format!(" {}", fit_told(fit)))
                        .unwrap_or_default()
                ),
            );
        }

        SplitShape::Two {
            is_across,
            share,
            both,
        } => {
            let way = if *is_across { "across" } else { "down" };

            line(text, format_args!("{way} {share}"));
            both.iter().for_each(|part| write_split(part, text));
        }
    }
}

fn read_split<'a>(
    lines: &mut impl Iterator<Item = SplitWhitespace<'a>>,
    depth: usize,
) -> Option<SplitShape<Leaf>> {
    let mut words = lines.next().filter(|_| depth < DEEPEST)?;

    let kind = words.next()?;

    if kind == "pane" {
        return Some(SplitShape::One(Leaf {
            number: words.next()?.parse().ok()?,
            folder: value(&mut words)?.map(PathBuf::from),
            fit: fit_in(&mut words),
        }));
    }

    if !matches!(kind, "across" | "down") {
        return None;
    }

    let share = words.next()?.parse().ok()?;

    let first = read_split(lines, depth + 1)?;
    let second = read_split(lines, depth + 1)?;

    Some(SplitShape::Two {
        is_across: kind == "across",
        share,
        both: Box::new([first, second]),
    })
}

pub fn fit_told(
    GridFit {
        columns,
        rows,
        cell: (wide, tall),
    }: GridFit,
) -> String {
    format!("{columns} {rows} {wide} {tall}")
}

pub fn fit_in(words: &mut SplitWhitespace<'_>) -> Option<GridFit> {
    let mut side = || words.next()?.parse::<u16>().ok().filter(|side| *side > 0);

    Some(GridFit {
        columns: side()?,
        rows: side()?,
        cell: (side()?.into(), side()?.into()),
    })
}

fn number(words: &mut SplitWhitespace<'_>) -> Option<usize> {
    words.next()?.parse().ok()
}

fn value(words: &mut SplitWhitespace<'_>) -> Option<Option<std::ffi::OsString>> {
    match words.next()? {
        NOTHING => Some(None),
        word => out_of_hex(word).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vde_toolkit::{GridFit, widgets::SplitShape};

    use super::{KeptTab, KeptWindow, Leaf, understood, written};

    fn leaf(number: u64, folder: Option<&str>) -> SplitShape<Leaf> {
        SplitShape::One(Leaf {
            number,
            folder: folder.map(PathBuf::from),
            fit: (number % 2 == 1).then_some(GridFit {
                columns: 80,
                rows: 24,
                cell: (8, 17),
            }),
        })
    }

    #[test]
    fn what_is_written_is_understood_as_it_was() {
        let windows = vec![
            KeptWindow {
                focused: 1,
                tabs: vec![
                    KeptTab {
                        name: Some("my tab\n".to_owned()),
                        focused: 0,
                        is_filled: false,
                        split: leaf(0, None),
                    },
                    KeptTab {
                        name: None,
                        focused: 2,
                        is_filled: true,
                        split: SplitShape::Two {
                            is_across: true,
                            share: 0.3,
                            both: Box::new([
                                leaf(4, Some("/a b/ü")),
                                SplitShape::Two {
                                    is_across: false,
                                    share: 0.5,
                                    both: Box::new([leaf(5, Some("/")), leaf(9, None)]),
                                },
                            ]),
                        },
                    },
                ],
            },
            KeptWindow {
                focused: 0,
                tabs: vec![KeptTab {
                    name: None,
                    focused: 0,
                    is_filled: false,
                    split: leaf(7, Some("/tmp")),
                }],
            },
        ];

        assert_eq!(understood(&written(&windows)), Some(windows));
    }

    #[test]
    fn a_pane_kept_without_its_size_is_still_understood() {
        let text = "vde terminal windows 1\nwindow 0\ntab 0 0 -\npane 2 -\n";

        let windows = understood(text).unwrap();

        assert_eq!(windows[0].seen_at_once()[0].fit, None);
    }

    #[test]
    fn only_the_panes_in_front_are_seen_at_once() {
        let two = |is_filled, numbers: [u64; 2]| KeptTab {
            name: None,
            focused: 1,
            is_filled,
            split: SplitShape::Two {
                is_across: true,
                share: 0.5,
                both: Box::new(numbers.map(|number| leaf(number, None))),
            },
        };
        let seen = |focused| -> Vec<u64> {
            let window = KeptWindow {
                focused,
                tabs: vec![two(false, [0, 1]), two(true, [2, 3])],
            };

            window
                .seen_at_once()
                .iter()
                .map(|leaf| leaf.number)
                .collect()
        };

        assert_eq!(seen(0), [0, 1]);
        assert_eq!(seen(1), [3]);
    }

    #[test]
    fn what_is_cut_off_or_of_another_kind_is_not_guessed() {
        let endless = format!(
            "vde terminal windows 1\nwindow 0\ntab 0 0 -\n{}",
            "down 0.5\n".repeat(100_000)
        );

        for text in [
            "",
            "vde terminal windows 2\n",
            "vde terminal windows 1\ntab 0 0 -\npane 1 -\n",
            "vde terminal windows 1\nwindow 0\ntab 0 0 -\nacross 0.5\npane 1 -\n",
            "vde terminal windows 1\nwindow 0\ntab 0 0 -\npane 1 2f6\n",
            &endless,
        ] {
            assert_eq!(understood(text), None, "{}", &text[..text.len().min(80)]);
        }
    }
}
