use std::{path::PathBuf, rc::Rc, sync::Arc};

use jiff::ZonedDateTime;
use vde_core::Picture;
use vde_dates::Dates;
use vde_programs::{DrawnIcons, WantedIcon};
use vde_toolkit::{
    Carried, Column, Element, Head, Heed, Line, Many, Menus, Picks, Quick, Tone, Typing,
    widgets::{Icon, named},
};
use vde_words::sized;
use vde_work::name_of;

use super::{
    SIDE_OF_AN_ICON, foot, locked, menus, nav, preview::preview_overlay, told_of, tools, when,
};
use crate::{
    app::{Archive, ArchiveApp, Message},
    tree::{Node, SortBy},
    words,
};

const ROW: f32 = 34.0;
const FOLDER_WIDE: f32 = 220.0;
const SIZE_WIDE: f32 = 94.0;
const PACKED_WIDE: f32 = 104.0;
const CHANGED_WIDE: f32 = 156.0;
const BESIDE: f32 = 8.0;

#[derive(Clone, Copy)]
struct Columns {
    of_the_usual: f32,
    is_found: bool,
    has_packed_sizes: bool,
}

struct Shown {
    nodes: Arc<Vec<Arc<Node>>>,
    rows: Rc<Vec<usize>>,
    icons: Rc<DrawnIcons>,
    chosen: Rc<vde_toolkit::Chosen>,
    menu: Menus<Message>,
    columns: Columns,
    is_locked: bool,
    named: Option<usize>,
    now: ZonedDateTime,
    dates: Dates,
}

impl Columns {
    fn of(app: &ArchiveApp, archive: &Archive) -> Self {
        Self {
            of_the_usual: (app.own.share_of_the_text() as f32).max(1.0),
            is_found: !archive.search.trim().is_empty(),
            has_packed_sizes: archive.tree.summary.has_packed_sizes,
        }
    }

    fn all(self) -> impl Iterator<Item = (SortBy, f32)> {
        [
            (SortBy::Folder, FOLDER_WIDE),
            (SortBy::Size, SIZE_WIDE),
            (SortBy::Packed, PACKED_WIDE),
            (SortBy::Changed, CHANGED_WIDE),
        ]
        .into_iter()
        .filter(move |(by, _)| match by {
            SortBy::Folder => self.is_found,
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
                .map(|changed| when(changed, &self.now, &self.dates))
                .unwrap_or_default(),
        }
    }

    fn element(&self, place: usize) -> Element<Message> {
        let Some(node) = self.node(place) else {
            return Element::Spread;
        };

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
            after: (self.is_locked && node.is_locked && !node.is_folder).then_some(Icon::Lock),
            ends_with: None,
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

        if node.is_folder {
            let (into, held) = (node.path.clone(), node.path.clone());

            line.takes(move |paths| Message::Drop(paths, into.clone()))
                .opens_when_held(Message::Go(held))
        } else {
            line
        }
    }
}

pub(super) fn view(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let mut parts = vec![nav(app, archive), tools::view(app, archive), Element::Edge];

    if let Some(state) = &archive.locked {
        parts.push(locked::strip(state));
    } else if let Some(fault) = &archive.fault {
        let (title, about) = told_of(fault);

        parts.push(Element::around(
            10.0,
            8.0,
            Element::from(Quick::Heed(Heed {
                icon: Icon::Warning,
                text: format!("{title}. {about}"),
                press: None,
            })),
        ));
    }

    parts.push(heads(app, archive));
    parts.push(if archive.tree.shown.is_empty() {
        instead_of_rows(archive)
    } else {
        rows(app, archive)
    });

    parts.push(foot::view(app, archive));

    let page = Element::stacked(parts);

    match &archive.preview {
        Some(preview) => Element::stacked(vec![page.under(vec![preview_overlay(preview)])]),
        None => page,
    }
}

fn heads(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let (sorted, is_falling) = (archive.tree.sort_by, archive.tree.is_falling);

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
        inset: 0.0,
        total: None,
        total_tone: Tone::Plain,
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

    Element::around(BESIDE, 1.0, Element::Heads(all).framed_by_what_holds_it())
}

fn rows(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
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
    let key = archive.key_of_the_page();

    let shown = Element::turning(key.clone(), taking(archive, many));

    Element::scrolled(key, Element::around(BESIDE, 0.0, shown))
}

fn picks(archive: &Archive, chosen: Rc<vde_toolkit::Chosen>) -> Picks<Message> {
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

fn taking(archive: &Archive, many: Element<Message>) -> Element<Message> {
    let into: PathBuf = archive.folder.clone();

    many.takes(move |paths| Message::Drop(paths, into.clone()))
}

fn named_item(path: &std::path::Path) -> u64 {
    named(("archive-entry", path))
}
