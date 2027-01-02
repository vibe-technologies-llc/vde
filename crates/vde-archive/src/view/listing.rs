use std::{
    cell::RefCell,
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use jiff::{Timestamp, ZonedDateTime};
use vde_core::Picture;
use vde_dates::Dates;
use vde_programs::{DrawnIcons, WantedIcon};
use vde_toolkit::{
    Branch, Carried, Column, Element, Head, Heed, Line, LineEnd, Many, Menus, Picks, Quick, Room,
    Tone, Typing,
    widgets::{Icon, named},
};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{SIDE_OF_AN_ICON, day_at, head, menus, photos, told_of};
use crate::{
    app::{Archive, ArchiveApp, Message, Reach, Reached},
    tree::{Node, SortBy},
    words,
};

const ROW: f32 = 34.0;
const FOLDER_WIDE: f32 = 220.0;
const SIZE_WIDE: f32 = 88.0;
const PACKED_WIDE: f32 = 100.0;
const CHANGED_WIDE: f32 = 116.0;
const CHANGED_IN_SHORT: f32 = 88.0;
const BESIDE: f32 = 8.0;
const ABOVE_THE_ROWS: f32 = 4.0;
const INSET_OF_A_FOLDER: f32 = 19.0;

#[derive(Clone, Copy)]
struct Columns {
    of_the_usual: f32,
    is_found: bool,
    has_packed_sizes: bool,
    is_narrow: bool,
}

struct Shown {
    nodes: Arc<Vec<Arc<Node>>>,
    rows: Rc<Vec<usize>>,
    icons: Rc<DrawnIcons>,
    chosen: Rc<vde_toolkit::Chosen>,
    menu: Menus<Message>,
    columns: Columns,
    is_locked: bool,
    is_new: bool,
    reach: Option<Rc<RefCell<Reach>>>,
    places: Rc<Vec<Option<usize>>>,
    unfolded: HashSet<usize>,
    just_unfolded: Option<PathBuf>,
    folder: PathBuf,
    named: Option<usize>,
    now: ZonedDateTime,
    dates: Dates,
}

impl Columns {
    fn of(app: &ArchiveApp, archive: &Archive) -> Self {
        Self {
            of_the_usual: (app.own.share_of_the_text() as f32).max(1.0),
            is_found: !archive.search.trim().is_empty(),
            has_packed_sizes: archive.tree.summary.has_packed_sizes && !app.is_narrow(),
            is_narrow: app.is_narrow(),
        }
    }

    fn all(self) -> impl Iterator<Item = (SortBy, f32)> {
        [
            (SortBy::Folder, FOLDER_WIDE),
            (SortBy::Size, SIZE_WIDE),
            (SortBy::Packed, PACKED_WIDE),
            (
                SortBy::Changed,
                if self.is_narrow {
                    CHANGED_IN_SHORT
                } else {
                    CHANGED_WIDE
                },
            ),
        ]
        .into_iter()
        .filter(move |(by, _)| match by {
            SortBy::Folder => self.is_found && !self.is_narrow,
            SortBy::Packed => self.has_packed_sizes,
            _ => true,
        })
        .map(move |(by, wide)| (by, (wide * self.of_the_usual).round()))
    }
}

impl Shown {
    fn node(&self, place: usize) -> Option<&Arc<Node>> {
        self.nodes.get(*self.rows.get(place)?)
    }

    fn picture_of(&self, node: &Node) -> Option<Picture> {
        self.icons
            .of(WantedIcon::at(node.kind.as_ref(), SIDE_OF_AN_ICON))
    }

    fn told_of(&self, node: &Node, by: SortBy) -> String {
        match by {
            SortBy::Name => node.name.clone(),
            SortBy::Folder => node.lies_in().display().to_string(),
            SortBy::Size => sized(node.size),
            SortBy::Packed => sized(node.packed),

            SortBy::Changed => node
                .last_changed()
                .and_then(|changed| Timestamp::from_second(changed).ok())
                .map(|then| self.day_of(then))
                .unwrap_or_default(),
        }
    }

    fn day_of(&self, then: Timestamp) -> String {
        if !self.columns.is_narrow {
            return day_at(then, &self.now, &self.dates);
        }

        let day = then.to_zoned_datetime(self.now.time_zone().clone()).date();

        if day == self.now.date() {
            common::today().to_owned()
        } else {
            self.dates.day_and_month_in_short(day)
        }
    }

    fn end_of(&self, node: &Node, reached: Option<Reached>) -> Option<LineEnd> {
        match reached {
            Some(Reached::Done) => Some(LineEnd::Sign(Icon::Check, Tone::Success)),
            Some(Reached::At(share)) => Some(LineEnd::Share(share)),
            Some(Reached::Waits) => None,

            None => (self.is_locked && node.is_locked && !node.is_folder)
                .then_some(LineEnd::Sign(Icon::Lock, Tone::Faint)),
        }
    }

    fn element(&self, place: usize) -> Element<Message> {
        let Some(node) = self.node(place) else {
            return Element::Spread;
        };

        let reached = self
            .reach
            .as_ref()
            .and_then(|reach| reach.borrow().of(&self.nodes, node));

        let line = Element::Line(Line {
            icon: if node.is_folder {
                Icon::Folder
            } else {
                Icon::File
            },
            picture: self.picture_of(node),
            side: SIDE_OF_AN_ICON as f32,
            text: if self.named == Some(place) {
                String::new()
            } else {
                node.name.clone()
            },
            tone: Tone::Plain,
            after: None,
            ends_with: self.end_of(node, reached),
            columns: self
                .columns
                .all()
                .map(|(by, wide)| Column {
                    text: self.told_of(node, by),
                    tone: if by == SortBy::Size {
                        Tone::Plain
                    } else {
                        Tone::Faint
                    },
                    wide,
                    is_at_the_end: by != SortBy::Folder,
                })
                .collect(),
            is_chosen: self.chosen.holds(place),
            means: None,
            menu: Some(Rc::clone(&self.menu)),
        });

        let line = if reached == Some(Reached::Waits) {
            line.dimmed()
        } else {
            line
        };

        if self.columns.is_found {
            return self.taking_files(node, line);
        }

        let branch = self.branch_of(node);
        let is_inside = branch.depth > 0;
        let row = Element::branching(branch, line);

        let row = if is_inside {
            let key = format!("unfolded {}", node.path.display());

            if self.has_just_come(node) {
                Element::uncovered(key, row)
            } else {
                Element::turning(key, row)
            }
        } else {
            row
        };

        self.taking_files(node, row)
    }

    fn has_just_come(&self, node: &Node) -> bool {
        self.just_unfolded
            .as_ref()
            .is_some_and(|folder| node.path != *folder && node.path.starts_with(folder))
    }

    fn branch_of(&self, node: &Node) -> Branch<Message> {
        let parts = |path: &Path| path.components().count();
        let below = parts(&node.path) - parts(&self.folder);

        Branch {
            name: node.name.clone(),
            depth: below.saturating_sub(1),
            parent: node.parent.and_then(|above| *self.places.get(above)?),
            unfolds: (node.is_folder && !node.children.is_empty()).then(|| {
                (
                    self.unfolded.contains(&node.id),
                    Message::Unfold(node.path.clone()),
                )
            }),
            tick: None,
        }
    }

    fn taking_files(&self, node: &Node, line: Element<Message>) -> Element<Message> {
        if node.is_folder {
            let (into, held) = (node.path.clone(), node.path.clone());

            let line = line.opens_when_held(Message::Go(held));

            if self.is_new {
                line
            } else {
                line.takes(move |paths| Message::Drop(paths, into.clone()))
            }
        } else {
            line
        }
    }
}

pub(super) fn view(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let mut parts = vec![head::of_the_archive(app, archive)];

    if let Some(fault) = archive.fault.as_ref().filter(|_| archive.locked.is_none()) {
        let (title, about) = told_of(fault);

        parts.push(Element::with_room(
            Room {
                before: 10.0,
                after: 10.0,
                below: 8.0,
                ..Room::default()
            },
            Element::from(Quick::Heed(Heed {
                icon: Icon::Warning,
                text: format!("{title}. {about}"),
                press: None,
            })),
        ));
    }

    if let Some(shown) = &archive.photos {
        parts.push(photos::view(app, archive, shown));

        return Element::stacked(parts);
    }

    parts.extend([heads(app, archive), Element::Edge]);
    parts.push(if archive.tree.shown.is_empty() {
        instead_of_rows(archive)
    } else {
        rows(app, archive)
    });
    Element::stacked(parts)
}

pub(super) fn heads(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let (sorted, is_falling) = (archive.tree.sort_by, archive.tree.is_falling);
    let (bytes, packed) = totals(archive);
    let unfolds = archive.search.trim().is_empty();
    let has_a_total = unfolds || !archive.chosen.is_empty();

    let head = |by: SortBy, wide: Option<f32>| Head {
        text: match by {
            SortBy::Name => words::column_name(),
            SortBy::Folder => words::column_folder(),
            SortBy::Size => words::column_size(),
            SortBy::Packed => words::column_packed(),
            SortBy::Changed => words::column_changed(),
        }
        .to_owned(),
        wide,
        is_at_the_end: !matches!(by, SortBy::Name | SortBy::Folder),
        is_falling: (by == sorted).then_some(is_falling),
        inset: if by == SortBy::Name && unfolds {
            INSET_OF_A_FOLDER
        } else {
            0.0
        },
        total: match by {
            SortBy::Size if has_a_total => Some(sized(bytes)),
            SortBy::Packed if has_a_total => Some(sized(packed)),
            _ => None,
        },
        total_tone: if archive.chosen.is_empty() {
            Tone::Plain
        } else {
            Tone::Accent
        },
        means: Message::Sort(by),
        resized: None,
        menu: None,
    };
    let all = [head(SortBy::Name, None)]
        .into_iter()
        .chain(
            Columns::of(app, archive)
                .all()
                .map(|(by, wide)| head(by, Some(wide))),
        )
        .collect();

    Element::around(BESIDE, 0.0, Element::Heads(all).framed_by_what_holds_it())
}

fn totals(archive: &Archive) -> (u64, u64) {
    if archive.chosen.is_empty() {
        archive.tree.sizes_within(&archive.folder)
    } else {
        (archive.chosen_bytes, archive.chosen_packed)
    }
}

pub(super) fn rows(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    Element::scrolled(archive.key_of_the_page(), laid_out(app, archive))
}

pub(super) fn laid_out(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let chosen = Rc::new(archive.chosen.clone());
    let of_the_chosen = menus::of_what_is_chosen(archive);
    let named = archive
        .naming
        .as_ref()
        .and_then(|naming| archive.tree.place_of(&naming.path));

    let shown = Rc::new(Shown {
        nodes: Arc::clone(&archive.tree.nodes),
        rows: Rc::clone(&archive.tree.shown),
        icons: Rc::clone(&app.icons),
        chosen: Rc::clone(&chosen),
        menu: Rc::new(move || of_the_chosen.clone()),
        columns: Columns::of(app, archive),
        is_locked: archive.locked.is_some(),
        is_new: archive.making.is_some(),
        reach: archive
            .working
            .as_ref()
            .and_then(|working| working.reach.clone()),
        places: Rc::clone(&archive.tree.places),
        unfolded: archive.tree.unfolded(),
        just_unfolded: archive.tree.just_unfolded(),
        folder: archive.folder.clone(),
        named,
        now: ZonedDateTime::now(),
        dates: app.dates,
    });
    let (drawn, kept) = (Rc::clone(&shown), Rc::clone(&shown));
    let naming = archive.naming.as_ref().map(|naming| Typing {
        key: "archive-naming".to_owned(),
        text: naming.typed.clone(),
        unless_typed: String::new(),
        icon: None,
        takes_the_keys: true,
        is_wide: true,
        selects: Some(naming.selects),
        typed: Rc::new(Message::NameTyped),
        entered: Some(Message::TakeTheName),
    });

    let many = Element::Many(Many {
        count: archive.tree.shown.len(),
        wide: None,
        tall: ROW,
        is_a_table: true,
        made: Rc::new(move |place| drawn.element(place)),
        picks: Some(picks(archive, chosen)),
        naming: named.zip(naming),
        named: Some(Rc::new(move |place| {
            kept.node(place).map_or(0, |node| named_item(&node.path))
        })),
    });

    Element::with_room(
        Room {
            before: BESIDE,
            after: BESIDE,
            above: ABOVE_THE_ROWS,
            below: BESIDE,
        },
        Element::turning(archive.key_of_the_page(), taking(archive, many)),
    )
}

pub(super) fn picks(archive: &Archive, chosen: Rc<vde_toolkit::Chosen>) -> Picks<Message> {
    let of_the_folder = menus::of_the_folder(archive);

    Picks {
        chosen,
        has_the_keys: archive.locked.is_none(),
        said: Rc::new(Message::Picked),
        menu: Some(Rc::new(move || of_the_folder.clone())),
        gives: Some(Rc::new(Carried::default)),
    }
}

fn instead_of_rows(archive: &Archive) -> Element<Message> {
    let many = Element::Many(Many {
        count: 0,
        wide: None,
        tall: 0.0,
        is_a_table: false,
        made: Rc::new(|_| Element::Spread),
        picks: Some(picks(archive, Rc::default())),
        naming: None,
        named: None,
    });
    let is_searched = !archive.search.trim().is_empty();

    let hollow =
        |icon, title: &str, about: &str| Element::Hollow(icon, title.to_owned(), about.to_owned());
    let told = if archive.scanning || archive.is_arranging() {
        Element::Spread
    } else if is_searched {
        hollow(
            Icon::Search,
            words::search_empty_title(),
            words::search_empty_about(),
        )
    } else if archive.folder.as_os_str().is_empty() {
        hollow(Icon::Folder, words::empty_archive(), "")
    } else {
        hollow(
            Icon::Folder,
            &words::empty_folder(name_of(&archive.folder)),
            "",
        )
    };

    Element::scrolled(
        format!("{} nothing", archive.key_of_the_page()),
        Element::stacked(vec![
            taking(archive, many),
            Element::Spread,
            told,
            Element::Spread,
        ]),
    )
}

pub(super) fn taking(archive: &Archive, many: Element<Message>) -> Element<Message> {
    let into: PathBuf = archive.folder.clone();

    if archive.making.is_some() {
        return many.takes(Message::DropOnTheNew);
    }

    many.takes(move |paths| Message::Drop(paths, into.clone()))
}

fn named_item(path: &std::path::Path) -> u64 {
    named(("archive-entry", path))
}
