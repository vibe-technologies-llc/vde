use std::{collections::HashMap, rc::Rc};

use vde_core::{Chord, Key, Modifiers, Picture};
use vde_paged::{Goal, Trouble};
use vde_toolkit::{
    Afloat, Area, Aside, Branch, Button, Chosen, Drawn, Element, End, Frame, Leaf, Many, Menus,
    OwnAsked, Password, Pick, Picks, Plane, Plate, Quick, Room, Rows, SecretTyping, Shown, Sign,
    Text, TitleButton, Toggle, Tone, Typing, Wide,
    config::{PageColours, PageFit, PageLayout},
    widgets::{Entry, Icon, Ink, Rect, Size},
};
use vde_words::common;

use crate::{
    app::{Message, Reader, Side},
    contents::Contents,
    paint,
    paper::{Paper, State, Zoom},
    places::Lately,
    words,
};

pub const GO_TO: &str = "go to a page";
pub const LOOKS: &str = "looks of the pages";
pub const ZOOMS: &str = "zooms";
pub const SIDE: &str = "contents and pages";
const PASSWORD: &str = "password";

type Group = Vec<Entry<Message>>;

pub fn of(reader: &Reader) -> Element<Message> {
    if reader.own.is_in_front() {
        return reader.own.view(words::pdf_reader(), settings);
    }

    let Some(paper) = reader.paper() else {
        return start(reader);
    };

    let shown = match &paper.state {
        State::Reading => Element::stacked(vec![Element::Spread]),
        State::Locked {
            was_wrong,
            is_tried,
        } => locked(paper, *was_wrong, *is_tried, reader.shows_the_password),
        State::Unreadable(trouble) => refused(paper, trouble_told(trouble)),
        State::NotThere(why) => refused(paper, why.clone()),
        State::Ready => return read(reader, paper),
    };

    shown.takes(Message::ToOpen)
}

fn settings(rows: &mut Rows<'_, Message>) {
    let fits = fits().map(|(name, fit, _)| (name, fit));

    let opened = vec![
        rows.sheet
            .choice(words::zoom_at_first(), "", &fits, |settings| {
                &mut settings.pdf.fit
            }),
        rows.sheet
            .choice(words::layout(), "", &layouts(), |settings| {
                &mut settings.pdf.layout
            }),
        rows.sheet.choice(
            words::page_colors(),
            words::page_colors_about(),
            &colours(),
            |settings| &mut settings.pdf.colours,
        ),
        rows.sheet.switch(
            words::continue_reading(),
            words::continue_reading_about(),
            |settings| &mut settings.pdf.goes_on_where_it_was,
        ),
    ];
    let around = vec![rows.font(), rows.text_size()];

    rows.sheet.group(words::documents(), opened);
    rows.sheet.group(words::interface(), around);
}

fn fits() -> [(&'static str, PageFit, &'static str); 3] {
    [
        (words::fit_width(), PageFit::Width, "ctrl+2"),
        (words::fit_page(), PageFit::Page, "ctrl+1"),
        (words::actual_size(), PageFit::ActualSize, "ctrl+0"),
    ]
}

fn layouts() -> [(&'static str, PageLayout); 3] {
    [
        (words::one_page(), PageLayout::One),
        (words::two_pages(), PageLayout::Two),
        (
            words::two_pages_with_a_cover(),
            PageLayout::TwoAfterTheCover,
        ),
    ]
}

fn colours() -> [(&'static str, PageColours); 3] {
    [
        (words::original(), PageColours::Original),
        (words::dark(), PageColours::Dark),
        (words::like_the_desktop(), PageColours::LikeTheDesktop),
    ]
}

pub fn title_buttons(reader: &Reader) -> Vec<TitleButton<Message>> {
    if reader.own.is_in_front() {
        return Vec::new();
    }

    let entries = more(reader);
    let more = TitleButton {
        menu: Some(Rc::new(move || entries.clone())),
        ..TitleButton::of(Icon::More, words::more())
    };

    if !reader.paper().is_some_and(Paper::is_ready) {
        let open = TitleButton {
            chord: Some(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
            means: Some(Message::Open),
            ..TitleButton::of(Icon::FolderOpen, common::open())
        };

        return vec![open, more];
    }

    let find = TitleButton {
        chord: Some(Chord::new(Modifiers::CONTROL, Key::Letter('f'))),
        means: Some(Message::Find),
        ..TitleButton::of(Icon::Search, words::find())
    };

    if reader.is_narrow {
        let side = TitleButton {
            raises: Some(SIDE),
            ..TitleButton::of(Icon::List, words::contents_and_pages())
        };

        return vec![side, find, more];
    }

    let shows = reader.own.now().pdf.shows_the_side;
    let side = TitleButton {
        chord: Some(Chord::new(Modifiers::NONE, Key::Function(9))),
        means: Some(Message::ShowTheSide(!shows)),
        tone: if shows { Tone::Accent } else { Tone::Faint },
        ..TitleButton::of(
            Icon::List,
            if shows {
                words::hide_the_side()
            } else {
                words::show_the_side()
            },
        )
    };
    let looks = TitleButton {
        raises: Some(LOOKS),
        ..TitleButton::of(Icon::Look, words::view())
    };

    vec![side, find, looks, more]
}

fn offered(icon: Icon, text: &str, key: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: (!key.is_empty())
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        marked: None,
    }
}

fn more(reader: &Reader) -> Vec<Group> {
    let files = vec![
        offered(
            Icon::FolderOpen,
            words::open_a_document_more(),
            "ctrl+o",
            Message::Open,
        ),
        offered(
            Icon::Clock,
            words::open_recent(),
            Entry::<Message>::LEADS_ON,
            Message::ShowLately,
        ),
    ];
    let program = vec![
        offered(
            Icon::Settings,
            common::settings(),
            "ctrl+,",
            OwnAsked::Open.into(),
        ),
        offered(Icon::Info, words::about_pdf_reader(), "", Message::About),
    ];

    if !reader.paper().is_some_and(Paper::is_ready) {
        return vec![files, program];
    }

    let mut pages = vec![offered(
        Icon::Bend,
        words::go_to_a_page(),
        "ctrl+l",
        Message::GoTo,
    )];

    if reader.is_narrow {
        pages.push(offered(
            Icon::Look,
            words::view(),
            "",
            Message::Raise(LOOKS),
        ));
    }

    vec![files, pages, program]
}

pub fn lately(files: &[Lately]) -> Vec<Group> {
    if files.is_empty() {
        return vec![vec![Entry {
            about: words::nothing_opened_lately().to_owned(),
            ..offered(Icon::Blank, "", "", Message::ShowLately)
        }]];
    }

    vec![
        files
            .iter()
            .map(|file| Entry {
                about: file.folder.clone(),
                ..offered(
                    Icon::Page,
                    &file.name,
                    "",
                    Message::OpenLately(file.path.clone()),
                )
            })
            .collect(),
    ]
}

fn start(reader: &Reader) -> Element<Message> {
    const PICTURE: f32 = 56.0;
    const LIST: f32 = 420.0;

    let centred = Element::middle;
    let mut parts = vec![Element::Spread];

    if let Some(picture) = reader.big_icon.clone() {
        parts.push(centred(Element::Picture(picture, PICTURE)));
        parts.push(Element::gap(12.0));
    }

    parts.extend([
        centred(Element::Text(Text {
            text: words::nothing_open().to_owned(),
            size: Size::Large,
            is_bold: true,
            tone: Tone::Plain,
        })),
        Element::gap(2.0),
        centred(Element::toned(words::open_or_drop(), Tone::Faint)),
        Element::gap(16.0),
        centred(Element::Keyed(
            "Ctrl+O".to_owned(),
            Box::new(Element::Button(Button {
                text: words::open_a_document().to_owned(),
                icon: Some(Icon::FolderOpen),
                is_main: true,
                means: Some(Message::Open),
            })),
        )),
    ]);

    if !reader.lately.is_empty() {
        let mut lately = vec![Element::around(12.0, 0.0, Element::label(words::recent()))];

        lately.extend(reader.lately.iter().map(|file| {
            Element::Plate(Plate {
                picture: file.picture.clone(),
                about: file.folder.clone(),
                end: End::Told(file.when.clone()),
                means: Some(Message::OpenLately(file.path.clone())),
                ..Plate::of(Icon::Page, file.name.clone())
            })
        }));
        parts.extend([
            Element::gap(22.0),
            Element::row(vec![
                Element::Spread,
                Element::at_most(LIST, Element::stacked(lately)),
                Element::Spread,
            ]),
        ]);
    }

    parts.push(Element::Spread);

    Element::stacked(vec![Element::scrolled("start", Element::stacked(parts))])
        .takes(Message::ToOpen)
}

fn trouble_told(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Damaged => words::damaged().to_owned(),
        Trouble::LockedInAnUnknownWay => words::locked_in_an_unknown_way().to_owned(),
        Trouble::TooLarge { most, .. } => words::too_large(most >> 20),
        Trouble::WithoutPages => words::without_pages().to_owned(),
        Trouble::Broke => words::stopped_working().to_owned(),
    }
}

fn refused(paper: &Paper, why: String) -> Element<Message> {
    const ABOVE_THE_MIDDLE: f32 = 40.0;

    Element::stacked(vec![
        Element::Spread,
        Element::Hollow(Icon::Trouble, words::cannot_be_opened(&paper.name), why),
        Element::middle(Element::row(vec![
            Element::button(common::close(), Message::CloseTheTab),
            Element::button(words::try_again(), Message::Again),
        ])),
        Element::gap(ABOVE_THE_MIDDLE),
        Element::Spread,
    ])
}

fn locked(paper: &Paper, was_wrong: bool, is_tried: bool, shows: bool) -> Element<Message> {
    const FIELD: f32 = 240.0;
    const ABOVE_THE_MIDDLE: f32 = 40.0;
    const ABOVE_WHAT_WENT_WRONG: f32 = 5.0;

    let can_unlock = !paper.typed.is_empty() && !is_tried;
    let unlocks = || can_unlock.then_some(Message::Unlock);

    let password = Element::from(Quick::Password(Password {
        typing: SecretTyping {
            key: PASSWORD.to_owned(),
            text: paper.typed.clone(),
            unless_typed: words::password().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !shows,
            typed: Rc::new(Message::Password),
            entered: unlocks(),
        },
        is_wrong: was_wrong,
        is_busy: is_tried,
        show: Some(Message::ShowThePassword),
    }));
    let told = if was_wrong {
        words::wrong_password()
    } else {
        ""
    };

    let asks = Element::stacked(vec![
        Element::joined(vec![
            Element::from(Area {
                wide: Wide::Fixed(FIELD),
                ..Area::of(PASSWORD, password)
            }),
            Element::blank(8.0, 1.0),
            Element::Button(Button {
                text: words::unlock().to_owned(),
                icon: None,
                is_main: true,
                means: unlocks(),
            }),
        ]),
        Element::with_room(
            Room {
                above: ABOVE_WHAT_WENT_WRONG,
                ..Room::default()
            },
            Element::Text(Text {
                text: told.to_owned(),
                size: Size::Small,
                tone: Tone::Danger,
                is_bold: false,
            }),
        ),
    ]);

    Element::stacked(vec![
        Element::Spread,
        Element::Hollow(
            Icon::Lock,
            words::locked().to_owned(),
            words::locked_about().to_owned(),
        ),
        Element::middle(asks),
        Element::gap(ABOVE_THE_MIDDLE),
        Element::Spread,
    ])
}

fn read(reader: &Reader, paper: &Paper) -> Element<Message> {
    let pdf = &reader.own.now().pdf;
    let body = Element::stacked(vec![pages(reader, paper), line(), foot(paper)]);

    if !pdf.shows_the_side || reader.is_narrow {
        return body;
    }

    Element::framed(Frame {
        aside: Some(Aside {
            view: side(reader, paper),
            foot: None,
            is_a_rail: false,
            wide: pdf.sidebar.map(|wide| wide as f32),
            resized: Rc::new(Message::SideWide),
        }),
        head: None,
        body,
        foot: None,
    })
}

fn line() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let colour = on.wear.line;

            on.fill(rect, colour, 0.0);
        }),
    })
}

fn pages(reader: &Reader, paper: &Paper) -> Element<Message> {
    const FROM_THE_RIGHT: f32 = 16.0;
    const FROM_ABOVE: f32 = 8.0;

    let (across, down) = paper.spans();
    let pointer = if paper.pointed_link.is_some() {
        "pointer"
    } else if paper.is_over_text {
        "text"
    } else {
        "default"
    };

    let plane = Element::Plane(Box::new(Plane {
        key: format!("pages {:?}", reader.focused()),
        name: format!(
            "{}, {}",
            paper.name,
            words::page_of(paper.pages(), paper.page() + 1)
        ),
        across,
        down,
        takes_the_keys: true,
        pointer,
        draw: paint::pages(
            paper.drawn(),
            reader.dark_paper(),
            Rc::clone(&reader.lies_at),
            Rc::clone(&reader.marking),
        ),
        said: Rc::new(Message::Said),
        moved: Rc::new(Message::Moved),
        menu: Some(menu_of_a_page(paper)),
    }));

    let found = paper.finding.is_open.then(|| Afloat {
        place: Rc::new(|over: Rect, (width, _), measure| {
            (
                over.right() - width - measure.of(FROM_THE_RIGHT),
                over.y + measure.of(FROM_ABOVE),
            )
        }),
        inner: find_card(paper, reader.finding_number),
    });
    let above: Vec<Afloat<Message>> = found.into_iter().chain(link_strip(paper)).collect();

    if above.is_empty() {
        plane
    } else {
        plane.under(above)
    }
}

fn link_told(goal: &Goal) -> String {
    match goal {
        Goal::Page { page, .. } => words::link_to_page(page + 1),
        Goal::Address(address) => address.clone(),
    }
}

fn link_strip(paper: &Paper) -> Option<Afloat<Message>> {
    const WIDE: f32 = 480.0;
    const ASIDE: f32 = 8.0;

    let link = paper.pointed_link.as_ref()?;

    Some(Afloat {
        place: Rc::new(|over, (_, height), measure| {
            let aside = measure.of(ASIDE);

            (over.x + aside, over.bottom() - height - aside)
        }),
        inner: Element::at_most(WIDE, Element::toned(link_told(&link.goal), Tone::Faint)),
    })
}

fn menu_of_a_page(paper: &Paper) -> Menus<Message> {
    let has_chosen = paper.has_chosen();
    let link = paper.pointed_link.clone();

    Rc::new(move || {
        let of_the_link: Group = link
            .iter()
            .flat_map(|link| {
                let (told, copies) = match &link.goal {
                    Goal::Page { .. } => (link_told(&link.goal), None),

                    Goal::Address(address) => {
                        (words::open_link().to_owned(), Some(address.clone()))
                    }
                };
                let follows = offered(Icon::Arrow, &told, "", Message::Follow(link.goal.clone()));
                let copies = copies.map(|address| {
                    offered(
                        Icon::Link,
                        words::copy_link(),
                        "",
                        Message::CopyText(address),
                    )
                });

                [follows].into_iter().chain(copies)
            })
            .collect();
        let copies =
            has_chosen.then(|| offered(Icon::Copy, common::copy(), "ctrl+c", Message::Copy));
        let of_the_text: Group = copies
            .into_iter()
            .chain([offered(
                Icon::List,
                common::select_all(),
                "ctrl+a",
                Message::SelectAll,
            )])
            .collect();

        [of_the_link, of_the_text]
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect()
    })
}

fn sign(icon: Icon, about: &str, means: Message) -> Element<Message> {
    Element::Sign(Sign {
        means: Some(means),
        ..Sign::of(icon)
    })
    .told(about)
}

fn typing(
    key: String,
    (text, unless_typed): (&str, &str),
    typed: fn(String) -> Message,
    entered: Message,
) -> Typing<Message> {
    Typing {
        key,
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        takes_the_keys: true,
        is_wide: true,
        selects: Some(text.len()),
        typed: Rc::new(typed),
        entered: Some(entered),
    }
}

pub fn tally_of(paper: &Paper) -> String {
    let finding = &paper.finding;
    let count = finding.count();

    if finding.needle.text.trim().is_empty() {
        return String::new();
    }

    match finding.place() {
        Some(place) => words::place_of(count, place),
        None if finding.is_seeking() => "…".to_owned(),
        None if count == 0 => words::not_found().to_owned(),
        None => words::found(count),
    }
}

fn find_card(paper: &Paper, number: u64) -> Element<Message> {
    const WIDE: f32 = 408.0;
    const FIELD: f32 = 208.0;
    const TALLY: f32 = 86.0;

    let needle = &paper.finding.needle;
    let tally = tally_of(paper);
    let said = tally.clone();
    let toggles = vec![
        Toggle {
            text: "Aa".to_owned(),
            is_underlined: false,
            is_on: needle.minds_case,
            told: words::match_case().to_owned(),
            means: Message::MatchCase(!needle.minds_case),
        },
        Toggle {
            text: "ab".to_owned(),
            is_underlined: true,
            is_on: needle.is_a_whole_word,
            told: words::whole_words().to_owned(),
            means: Message::WholeWords(!needle.is_a_whole_word),
        },
    ];
    let sought = typing(
        format!("find-{number}"),
        (&needle.text, words::find()),
        Message::Seek,
        Message::FindNext,
    );
    let counted = Element::Drawn(Drawn {
        wide: Some(TALLY),
        tall: 20.0,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.raised).sized(Size::Small);

            on.middle(rect, &tally, ink);
        }),
    });

    let row = Element::row(vec![
        Element::at_most(FIELD, Element::Toggled(sought, toggles)),
        counted.spoken(said),
        sign(Icon::Above, words::the_one_before(), Message::FindPrevious),
        sign(Icon::Below, words::the_next_one(), Message::FindNext),
        sign(Icon::Close, common::close(), Message::Dismiss),
    ]);

    Element::Floating(WIDE, Box::new(Element::around(0.0, 1.0, row)))
}

fn quiet(text: String, about: &str, leaf: &'static str) -> Element<Message> {
    Element::Quiet {
        text,
        means: None,
        is_small: true,
    }
    .raises(leaf)
    .told(about)
}

fn foot(paper: &Paper) -> Element<Message> {
    const BESIDE: f32 = 6.0;
    const ABOVE: f32 = 2.0;

    Element::around(
        BESIDE,
        ABOVE,
        Element::row(vec![
            quiet(
                words::page_of(paper.pages(), paper.page() + 1),
                words::go_to_a_page(),
                GO_TO,
            ),
            Element::Spread,
            sign(Icon::Minus, words::zoom_out(), Message::Closer(false)),
            quiet(
                words::percent((paper.share() * 100.0).round() as u32),
                words::zoom(),
                ZOOMS,
            ),
            sign(Icon::Plus, words::zoom_in(), Message::Closer(true)),
        ]),
    )
}

fn side(reader: &Reader, paper: &Paper) -> Element<Message> {
    const BELOW: f32 = 8.0;

    let sides = [
        (words::contents(), Side::Contents),
        (words::pages(), Side::Pages),
    ];
    let switch = segmented(sides, reader.side, Message::Side);
    let shown = match reader.side {
        Side::Contents => contents(paper),
        Side::Pages => thumbs(reader, paper),
    };

    Element::stacked(vec![
        Element::with_room(
            Room {
                below: BELOW,
                ..Room::default()
            },
            switch,
        ),
        shown,
    ])
}

fn contents(paper: &Paper) -> Element<Message> {
    const ROW: f32 = 34.0;
    const AFTER: f32 = 4.0;

    let Some(contents) = &paper.contents else {
        return Element::Spread;
    };

    if contents.is_empty() {
        return Element::stacked(vec![
            Element::Spread,
            Element::Hollow(
                Icon::List,
                words::no_contents().to_owned(),
                words::no_contents_about().to_owned(),
            ),
            Element::Spread,
        ]);
    }

    let chosen = paper
        .chapter()
        .and_then(|chapter| contents.row_that_shows(chapter));
    let rows = std::sync::Arc::clone(&contents.rows);
    let listed = Rc::new(contents.clone());

    let many = Element::Many(Many {
        count: contents.rows.len(),
        wide: None,
        tall: ROW,
        is_a_table: true,
        made: Rc::new(move |row| chapter_in(&listed, row, AFTER)),
        picks: Some(Picks {
            chosen: Rc::new(chosen.map(Chosen::only).unwrap_or_default()),
            has_the_keys: !paper.finding.is_open,
            said: Rc::new(Message::PickedChapter),
            menu: None,
            gives: None,
        }),
        naming: None,
        named: Some(Rc::new(move |row| rows.get(row).map_or(0, |at| *at as u64))),
    });

    Element::scrolled("contents", many)
}

fn chapter_in(contents: &Contents, row: usize, after: f32) -> Element<Message> {
    const LEAST: f32 = 26.0;

    let Some(at) = contents.rows.get(row).copied() else {
        return Element::Spread;
    };
    let chapter = &contents.chapters[at];

    let branch = Branch {
        name: chapter.title.clone(),
        depth: chapter.depth.into(),
        parent: contents.parent_of(row),
        unfolds: contents
            .has_parts(at)
            .then(|| (contents.is_unfolded(at), Message::Unfolds(at))),
        tick: None,
    };
    let page = chapter
        .page
        .map(|page| (page + 1).to_string())
        .unwrap_or_default();

    Element::branch(
        branch,
        vec![
            Element::from(Area {
                least: LEAST,
                ..Area::of(
                    format!("chapter {at}"),
                    Element::text(chapter.title.clone()),
                )
            }),
            Element::Text(Text {
                text: page,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
            Element::blank(after, 1.0),
        ],
    )
}

fn thumbs(reader: &Reader, paper: &Paper) -> Element<Message> {
    const WIDE: f32 = 86.0;
    const TALL: f32 = 126.0;
    const NAME: f32 = 26.0;
    const AROUND: f32 = 4.0;

    let small: HashMap<u32, Picture> = paper.small_ones();
    let dark = reader.dark_paper();
    let sizes = std::sync::Arc::clone(&paper.opened);
    let asks = reader.asks_for_thumbs();
    let page = paper.page() as usize;

    let many = Element::Many(Many {
        count: paper.pages() as usize,
        wide: Some(WIDE),
        tall: TALL + NAME,
        is_a_table: false,
        made: Rc::new(move |place| {
            let number = place as u32;
            let picture = small.get(&number).cloned();
            let size = sizes.sizes.get(place).copied().unwrap_or((1.0, 1.0));

            if picture.is_none() {
                asks(number);
            }

            Element::Shown(Shown {
                name: (place + 1).to_string(),
                tall: TALL,
                draw: paint::thumb(size, picture, dark),
                is_chosen: place == page,
                is_open: false,
                means: None,
                menu: None,
            })
        }),
        picks: Some(Picks {
            chosen: Rc::new(Chosen::only(page)),
            has_the_keys: !paper.finding.is_open,
            said: Rc::new(Message::PickedPage),
            menu: None,
            gives: None,
        }),
        naming: None,
        named: None,
    });

    Element::scrolled("thumbs", Element::around(AROUND, 4.0, many))
}

pub const fn picked(pick: &Pick) -> Option<usize> {
    match pick {
        Pick::Only(at)
        | Pick::Also(at)
        | Pick::UpTo(at)
        | Pick::AlsoUpTo(at)
        | Pick::Stand(at)
        | Pick::Open(at)
        | Pick::OpenElsewhere(at) => Some(*at),
        _ => None,
    }
}

fn segmented<T: Copy + PartialEq, const MANY: usize>(
    all: [(&str, T); MANY],
    now: T,
    means: fn(T) -> Message,
) -> Element<Message> {
    let chosen = all.iter().position(|(_, one)| *one == now);
    let choices = all
        .into_iter()
        .map(|(text, one)| vde_toolkit::Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: means(one),
        })
        .collect();

    Element::Segmented(choices, chosen)
}

fn go_to(reader: &Reader) -> Element<Message> {
    const FIELD: f32 = 180.0;

    let pages = reader.paper().map_or(0, Paper::pages);
    let page = typing(
        format!("page-{}", reader.finding_number),
        (&reader.typed_page, words::page()),
        Message::PageTyped,
        Message::GoThere,
    );

    Element::around(
        2.0,
        2.0,
        Element::close(vec![
            Element::row(vec![
                Element::at_most(FIELD, Element::Typing(page)),
                Element::main_button(words::go(), Message::GoThere),
            ]),
            Element::around(
                6.0,
                3.0,
                Element::Text(Text {
                    text: words::pages_from_to(pages),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ),
        ]),
    )
}

fn looks(reader: &Reader) -> Element<Message> {
    let pdf = &reader.own.now().pdf;

    Element::around(
        4.0,
        4.0,
        Element::column(vec![
            Element::label(words::layout()),
            segmented(layouts(), pdf.layout, Message::Layout),
            Element::label(words::page_colors()),
            segmented(colours(), pdf.colours, Message::Colours),
        ]),
    )
}

fn zooms(paper: &Paper) -> Element<Message> {
    const SHARES: [u32; 5] = [50, 100, 150, 200, 400];

    let choice = |text: String, is_chosen: bool, key: &str, zoom| {
        let icon = if is_chosen { Icon::Check } else { Icon::Blank };

        Element::Entry(offered(icon, &text, key, Message::Zoom(zoom)))
    };
    let fits = fits().map(|(name, fit, key)| {
        let zoom = Zoom::Fit(fit);

        choice(name.to_owned(), paper.zoom == zoom, key, zoom)
    });
    let shares = SHARES.map(|share| {
        let zoom = Zoom::At(f64::from(share) / 100.0);

        choice(words::percent(share), paper.zoom == zoom, "", zoom)
    });

    Element::column(
        fits.into_iter()
            .chain([Element::Rule])
            .chain(shares)
            .collect(),
    )
}

pub fn leaf(reader: &Reader, name: &str) -> Option<Leaf<Message>> {
    const TALLEST: f32 = 420.0;
    const TALL_SIDE: f32 = 460.0;

    let paper = reader.paper()?;

    let (view, wide, tallest) = match name {
        GO_TO => (go_to(reader), 244.0, TALLEST),
        LOOKS => (looks(reader), 320.0, TALLEST),
        ZOOMS => (zooms(paper), 220.0, TALLEST),
        SIDE => (
            Element::as_tall_as(TALL_SIDE, side(reader, paper)),
            300.0,
            TALL_SIDE,
        ),
        _ => return None,
    };

    Some(Leaf {
        view,
        wide,
        tallest,
    })
}
