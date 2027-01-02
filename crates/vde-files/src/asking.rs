use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
};

use jiff::ZonedDateTime;
use vde_core::Picture;
use vde_programs::FOLDER;
use vde_toolkit::{
    Answer, Answered, Desk, Dialog, Drawn, Element, Emblem, Item, Leaf, OnTheFoot, Room, Text,
    Tone, spaced,
    widgets::{Icon, Rect, Size, Sketch},
};
use vde_words::{common, sized};
use vde_work::{Clash, is_far_away, name_of};

use crate::{
    doing::Deed,
    files::{Files, Message},
    previews::Source,
    telling::when,
    view::icon,
    words,
};

const SHOWN: usize = 5;
const LONGEST_PREVIEW: u32 = 512;
const WIDE: f32 = 440.0;

#[derive(Clone, Debug)]
pub struct Doomed {
    pub asked: String,
    pub about: &'static str,
    pub title: &'static str,
    pub answer: &'static str,
    pub paths: Vec<PathBuf>,
    pub starts: Deed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    size: u64,
    changed: i64,
    is_folder: bool,
    picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compared {
    pub new: Version,
    pub existing: Version,
}

struct Side<'a> {
    name: &'a str,
    version: &'a Version,
    is_newer: bool,
}

impl Version {
    fn of(path: &Path, seen_as: Option<Source>) -> Option<Self> {
        let told = fs::symlink_metadata(path).ok()?;
        let picture = seen_as
            .filter(|_| told.is_file())
            .and_then(|from| from.preview_of(path, told.mtime(), LONGEST_PREVIEW, is_far_away));

        Some(Self {
            size: told.size(),
            changed: told.mtime(),
            is_folder: told.is_dir(),
            picture,
        })
    }

    pub const fn is_folder(&self) -> bool {
        self.is_folder
    }
}

impl Compared {
    fn of(new: &Path, existing: &Path, seen_as: Option<Source>) -> Option<Self> {
        Some(Self {
            new: Version::of(new, seen_as)?,
            existing: Version::of(existing, seen_as)?,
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
        let seen_as = Source::of(&self.kind_of(&new));

        thread::spawn(move || {
            Compared::of(&new, &existing, seen_as)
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
        Element::named_in_the_question(rows),
    ]);

    Some(Dialog {
        title: doomed.title.to_owned(),
        icon: Icon::Trash,
        view: Answered::asking(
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
    let folder = there
        .first()
        .and_then(|path| path.parent())
        .map(name_of)
        .unwrap_or_default();

    let about = match there.as_slice() {
        [_] if clashing.is_of_a_folder() => vec![
            words::clashing_in(folder),
            words::clashing_about_a_folder().to_owned(),
        ],
        [_] => vec![words::clashing_about_a_file(folder)],
        _ => vec![
            words::clashing_in(folder),
            words::clashing_about().to_owned(),
        ],
    };
    let emblem = picture.map_or(Emblem::Sign(Icon::Copy), Emblem::Picture);

    let head = Element::asked(emblem, asked, about);

    let below = match (there.as_slice(), &clashing.compared) {
        ([path], Some(compared)) => Some(files.both_versions(path, compared)),
        ([_], None) => None,

        (several, _) => {
            let left = several.len().saturating_sub(SHOWN);

            Some(Element::named_in_the_question(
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
        view: Answered::asking(
            spaced([head].into_iter().chain(below).collect()),
            vec![
                Answer::quiet(common::cancel(), Message::Do(Deed::NotNow)),
                Answer::quiet(words::clashing_keep_both(), decide(Clash::KeepBoth)),
                Answer::main(words::clashing_replace(), Some(decide(Clash::Replace))),
            ],
        )
        .with_aside(Some(OnTheFoot::Answer(Answer::quiet(
            words::clashing_leave(there.len() as u64),
            decide(Clash::Skip),
        ))))
        .into(),
        wide: WIDE,
        tallest: TALLEST,
    })
}

impl Files {
    fn both_versions(&self, path: &Path, compared: &Compared) -> Element<Message> {
        const NARROWEST: f32 = 120.0;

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
        ]
        .into_iter()
        .map(|side| self.version_of_one(path, &side, &now))
        .collect();

        Element::Wrapped(2, NARROWEST, sides)
    }

    fn version_of_one(
        &self,
        path: &Path,
        side: &Side<'_>,
        now: &ZonedDateTime,
    ) -> Element<Message> {
        const TALL: f32 = 108.0;
        const TALL_OF_A_KIND: f32 = 48.0;
        const ABOVE_THE_WORDS: f32 = 6.0;

        let version = side.version;
        let tall = if version.picture.is_some() {
            TALL
        } else {
            TALL_OF_A_KIND
        };

        let seen = version
            .picture
            .clone()
            .or_else(|| self.picture_of_one(path, version.is_folder, TALL_OF_A_KIND as u32))
            .map(|picture| {
                Element::Drawn(Drawn {
                    wide: None,
                    tall,
                    draw: Rc::new(move |within, on| draw_at_the_left(&picture, within, on)),
                })
            });
        let when = small(
            when(version.changed, now, &self.dates),
            if side.is_newer {
                Tone::Plain
            } else {
                Tone::Faint
            },
        );
        let size = (!version.is_folder).then(|| small(sized(version.size), Tone::Faint));

        let told = Element::with_room(
            Room {
                above: ABOVE_THE_WORDS,
                ..Room::default()
            },
            Element::close(
                [Element::text(side.name), when]
                    .into_iter()
                    .chain(size)
                    .collect(),
            ),
        );

        Element::close(seen.into_iter().chain([told]).collect())
    }
}

fn draw_at_the_left(picture: &Picture, within: Rect, on: &mut Sketch<'_>) {
    let (width, height) = (
        picture.size.width.max(1) as f32,
        picture.size.height.max(1) as f32,
    );

    let scale = (within.width / width).min(within.height / height);

    let fitted = Rect {
        width: (width * scale).round().min(within.width),
        ..within
    };

    on.picture(fitted, picture);
}

fn and_more(left: usize) -> Element<Message> {
    const ABOVE: f32 = 4.0;
    const AS_THE_ITEMS: f32 = 11.0;

    Element::with_room(
        Room {
            before: AS_THE_ITEMS,
            above: ABOVE,
            ..Room::default()
        },
        small(words::clashing_and_more(left as u64), Tone::Faint),
    )
}

fn small(text: String, tone: Tone) -> Element<Message> {
    Element::Text(Text {
        text,
        size: Size::Small,
        tone,
        is_bold: false,
    })
}
