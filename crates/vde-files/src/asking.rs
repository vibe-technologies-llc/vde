use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    thread,
};

use jiff::ZonedDateTime;
use vde_core::Picture;
use vde_dates::Dates;
use vde_programs::FOLDER;
use vde_toolkit::{
    Answer, Answered, Area, Desk, Dialog, Element, Emblem, Ground, Item, Leaf, Room, Text, Tone,
    spaced,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};
use vde_work::{Clash, name_of};

use crate::{
    doing::Deed,
    files::{Files, Message},
    telling::when,
    view::icon,
    words,
};

const SHOWN: usize = 5;
const WIDE: f32 = 460.0;

#[derive(Clone, Debug)]
pub struct Doomed {
    pub asked: String,
    pub about: &'static str,
    pub title: &'static str,
    pub answer: &'static str,
    pub paths: Vec<PathBuf>,
    pub starts: Deed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    size: u64,
    changed: i64,
    is_folder: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compared {
    pub new: Version,
    pub existing: Version,
}

struct Side<'a> {
    name: &'a str,
    version: Version,
    is_newer: bool,
}

impl Version {
    fn of(path: &Path) -> Option<Self> {
        let told = fs::symlink_metadata(path).ok()?;

        Some(Self {
            size: told.size(),
            changed: told.mtime(),
            is_folder: told.is_dir(),
        })
    }

    pub const fn is_folder(self) -> bool {
        self.is_folder
    }

    fn told(self, now: &ZonedDateTime, dates: &Dates) -> String {
        let when = when(self.changed, now, dates);

        if self.is_folder {
            when
        } else {
            format!("{} · {when}", sized(self.size))
        }
    }
}

impl Compared {
    fn of(new: &Path, existing: &Path) -> Option<Self> {
        Some(Self {
            new: Version::of(new)?,
            existing: Version::of(existing)?,
        })
    }
}

impl Files {
    pub fn asks_before(&mut self, doomed: Doomed, desk: &mut Desk<Message>) {
        desk.answer_a_press();
        self.doing.doomed = Some(doomed);
    }

    pub fn compares(&self, new: PathBuf, existing: PathBuf, desk: &Desk<Message>) {
        let post = desk.post();

        thread::spawn(move || {
            Compared::of(&new, &existing)
                .is_some_and(|both| post.send(Message::Do(Deed::Compared(existing, both))))
        });
    }

    fn picture_of_one(&self, path: &Path, is_folder: bool, side: u32) -> Option<Picture> {
        let kind = if is_folder {
            FOLDER.to_owned()
        } else {
            self.kind_of(path)
        };

        icon(&self.pictures, &kind, side)
    }

    fn row_of_one_doomed(&self, path: &Path) -> Element<Message> {
        const SIDE: u32 = 20;

        let listed = self.shown().listing.folder.entries.iter().find(|entry| {
            Some(entry.name.as_os_str()) == path.file_name()
                && path.parent() == Some(self.shown().path())
        });
        let is_folder = listed.is_some_and(|entry| entry.is_folder);
        let size = listed
            .filter(|entry| !entry.is_folder)
            .map(|entry| sized(entry.size))
            .unwrap_or_default();

        Element::Item(Item {
            icon: None,
            picture: self.picture_of_one(path, is_folder, SIDE),
            text: listed.map_or_else(|| name_of(path), |entry| entry.shown.clone()),
            tone: Tone::Plain,
            about: size,
            is_chosen: false,
            means: None,
            menu: None,
        })
    }
}

pub fn dialog(files: &Files) -> Option<Dialog<Message>> {
    let doomed = files.doing.doomed.as_ref()?;
    let left = doomed.paths.len().saturating_sub(SHOWN);

    let rows: Vec<_> = doomed
        .paths
        .iter()
        .take(SHOWN)
        .map(|path| files.row_of_one_doomed(path))
        .chain((left > 0).then(|| and_more(left)))
        .collect();
    let body = spaced(vec![
        Element::asked(
            Emblem::Danger(Icon::Trash),
            doomed.asked.clone(),
            vec![doomed.about.to_owned()],
        ),
        card("doomed", rows),
    ]);

    Some(Dialog {
        title: doomed.title.to_owned(),
        icon: Icon::Trash,
        view: Answered::by(
            body,
            vec![
                Answer::quiet(common::cancel(), Message::Do(Deed::Spare)),
                Answer::deletes(doomed.answer, Message::Do(Deed::Doom)),
            ],
        )
        .into(),
        wide: WIDE,
        tall: 0.0,
        closed: Message::Do(Deed::Spare),
    })
}

pub fn clashing(files: &Files) -> Option<Leaf<Message>> {
    const SIDE: u32 = 32;
    const TALLEST: f32 = 560.0;

    let clashing = files.doing.clashing.as_ref()?;
    let there = &clashing.there;
    let decide = |clash| Message::Do(Deed::Decide(clash));

    let (asked, picture) = match there.as_slice() {
        [path] => (
            words::clashing_one(name_of(path)),
            files.picture_of_one(path, clashing.is_of_a_folder(), SIDE),
        ),

        several => (words::clashing_many(several.len() as u64), None),
    };
    let about = match there.as_slice() {
        [_] if clashing.is_of_a_folder() => words::clashing_about_a_folder(),
        [_] => words::clashing_about_a_file(),
        _ => words::clashing_about(),
    };
    let place = there
        .first()
        .and_then(|path| path.parent())
        .map(|folder| words::clashing_in(name_of(folder)));
    let emblem = picture.map_or(Emblem::Sign(Icon::Copy), Emblem::Picture);

    let head = Element::asked(
        emblem,
        asked,
        place.into_iter().chain([about.to_owned()]).collect(),
    );

    let below = match (there.as_slice(), &clashing.compared) {
        ([path], Some(compared)) => Some(files.both_versions(path, *compared)),
        ([_], None) => None,

        (several, _) => {
            let left = several.len().saturating_sub(SHOWN);

            Some(card(
                "clashing",
                several
                    .iter()
                    .take(SHOWN)
                    .map(|path| files.row_of_one_doomed(path))
                    .chain((left > 0).then(|| and_more(left)))
                    .collect(),
            ))
        }
    };

    Some(Leaf {
        view: Answered::by(
            spaced([head].into_iter().chain(below).collect()),
            vec![
                Answer::quiet(common::cancel(), Message::Do(Deed::NotNow)),
                Answer::quiet(
                    words::clashing_leave(there.len() as u64),
                    decide(Clash::Skip),
                ),
                Answer::quiet(words::clashing_keep_both(), decide(Clash::KeepBoth)),
                Answer::main(words::clashing_replace(), Some(decide(Clash::Replace))),
            ],
        )
        .into(),
        wide: WIDE,
        tallest: TALLEST,
    })
}

impl Files {
    fn both_versions(&self, path: &Path, compared: Compared) -> Element<Message> {
        const SIDE: u32 = 24;
        const TALL: f32 = 48.0;

        let now = ZonedDateTime::now();
        let Compared { new, existing } = compared;

        let sides = [
            Side {
                name: words::clashing_new(),
                version: new,
                is_newer: new.changed > existing.changed,
            },
            Side {
                name: words::clashing_existing(),
                version: existing,
                is_newer: existing.changed > new.changed,
            },
        ];
        let rows = sides
            .into_iter()
            .enumerate()
            .map(|(place, side)| {
                let picture = self
                    .picture_of_one(path, side.version.is_folder, SIDE)
                    .map(|picture| Element::Picture(picture, SIDE as f32));
                let told = Element::close(vec![
                    Element::text(side.name),
                    small(side.version.told(&now, &self.dates), Tone::Faint),
                ]);
                let newer = side
                    .is_newer
                    .then(|| small(words::clashing_newer().to_owned(), Tone::Accent));

                Element::from(Area {
                    around: (10.0, 4.0),
                    least: TALL,
                    ..Area::of(
                        format!("version {place}"),
                        Element::row(
                            picture
                                .into_iter()
                                .chain([told, Element::Spread])
                                .chain(newer)
                                .collect(),
                        ),
                    )
                })
            })
            .collect();

        card("versions", rows)
    }
}

fn card(key: &str, rows: Vec<Element<Message>>) -> Element<Message> {
    const AROUND: f32 = 4.0;

    Area {
        ground: Ground::Card,
        around: (AROUND, AROUND),
        ..Area::of(key, Element::Several(vde_toolkit::Way::Close, rows))
    }
    .into()
}

fn and_more(left: usize) -> Element<Message> {
    const BESIDE: f32 = 10.0;
    const BELOW: f32 = 6.0;

    Element::with_room(
        Room {
            before: BESIDE,
            after: BESIDE,
            above: 0.0,
            below: BELOW,
        },
        small(words::clashing_and_more(left as u64), Tone::Faint),
    )
}

fn small(text: String, tone: Tone) -> Element<Message> {
    Element::Text(Text {
        text,
        size: Size::Small,
        tone,
        is_bold: tone == Tone::Accent,
    })
}
