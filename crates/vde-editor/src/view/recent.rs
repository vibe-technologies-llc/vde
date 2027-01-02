use std::{cmp::Ordering, rc::Rc};

use vde_toolkit::{
    Column, Element, Head, Line, Many, Room, Tone,
    page_head::{PageHead, Quiet},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    app::{Editor, Message, RecentBy},
    recent::Lately,
    words,
};

pub(super) fn page(editor: &Editor) -> Element<Message> {
    let buttons = || {
        [
            Quiet::of(
                "new file",
                Icon::Plus,
                words::new_text(),
                Some(Message::New),
            ),
            Quiet::of(
                "open file",
                Icon::FolderOpen,
                words::open_a_file(),
                Some(Message::Open),
            ),
        ]
        .map(Quiet::element)
        .into()
    };

    if editor.lately.is_empty() {
        Element::stacked(vec![
            Element::Spread,
            Element::Hollow(
                Icon::Edit,
                words::nothing_open().to_owned(),
                words::open_start_or_drop().to_owned(),
            ),
            Element::middle(Element::row(vec![
                Element::button(words::new_text(), Message::New),
                Element::main_button(words::open_a_file(), Message::Open),
            ])),
            Element::Spread,
        ])
        .takes(Message::Dropped)
    } else {
        let page = Element::stacked(vec![
            PageHead::of(words::recent(), buttons()).element(),
            heads(editor),
            Element::Edge,
            rows(editor),
        ]);

        Element::stacked(vec![page.takes(Message::Dropped)])
    }
}

fn widths(editor: &Editor) -> [f32; 2] {
    let of_the_usual = (editor.own.share_of_the_text() as f32).max(1.0);

    if editor.is_narrow() {
        [150.0, 130.0]
    } else {
        [300.0, 150.0]
    }
    .map(|wide| (wide * of_the_usual).round())
}

fn heads(editor: &Editor) -> Element<Message> {
    let (sorted, is_falling) = editor.recent_by;
    let [folder, opened] = widths(editor);

    let head = |by: RecentBy, text: &str, wide: Option<f32>| Head {
        text: text.to_owned(),
        wide,
        is_at_the_end: by == RecentBy::Opened,
        is_falling: (by == sorted).then_some(is_falling),
        inset: 0.0,
        total: None,
        total_tone: Tone::Plain,
        means: Message::SortRecent(by),
        resized: None,
        menu: None,
    };
    let all = vec![
        head(RecentBy::Name, common::name(), None),
        head(RecentBy::Folder, words::folder(), Some(folder)),
        head(RecentBy::Opened, words::opened(), Some(opened)),
    ];

    Element::around(8.0, 0.0, Element::Heads(all).framed_by_what_holds_it())
}

fn in_order(editor: &Editor) -> Vec<Lately> {
    let (by, is_falling) = editor.recent_by;
    let mut files = editor.lately.clone();

    files.sort_by(|one, other| match by {
        RecentBy::Name => one.name.to_lowercase().cmp(&other.name.to_lowercase()),
        RecentBy::Folder => one.folder.to_lowercase().cmp(&other.folder.to_lowercase()),
        RecentBy::Opened => Ordering::Equal,
    });

    if is_falling != (by == RecentBy::Opened) {
        files.reverse();
    }

    files
}

fn rows(editor: &Editor) -> Element<Message> {
    const TALL: f32 = 34.0;

    let files = Rc::new(in_order(editor));
    let wide = widths(editor);

    let many = Element::Many(Many {
        count: files.len(),
        wide: None,
        tall: TALL,
        is_a_table: true,
        made: Rc::new(move |place| {
            files
                .get(place)
                .map_or(Element::Spread, |file| row(file, wide))
        }),
        picks: None,
        naming: None,
        named: None,
    });

    Element::scrolled(
        "recent",
        Element::with_room(
            Room {
                before: 8.0,
                after: 8.0,
                above: 4.0,
                below: 8.0,
            },
            many,
        ),
    )
}

fn row(file: &Lately, [folder, opened]: [f32; 2]) -> Element<Message> {
    const SIDE: f32 = 18.0;

    let column = |text: &str, wide, is_at_the_end| Column {
        text: text.to_owned(),
        tone: Tone::Faint,
        wide,
        is_at_the_end,
    };

    Element::Line(Line {
        icon: Icon::Page,
        picture: file.picture.clone(),
        side: SIDE,
        text: file.name.clone(),
        tone: Tone::Plain,
        after: None,
        ends_with: None,
        columns: vec![
            column(&file.folder, folder, false),
            column(&file.when, opened, true),
        ],
        is_chosen: false,
        means: Some(Message::OpenLately(file.path.clone())),
        menu: None,
    })
}
