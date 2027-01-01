mod asking;
mod pages;
mod shut;

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_toolkit::{
    Area, Element, Ground, Tone, Typing, Way, Wide,
    widgets::{Icon, Size},
};
use vde_vault::{Heed, PASSING};

pub use self::asking::dialog;
use crate::{
    app::{CLIPBOARD_KEEPS, Keyring, Message, Page, SEARCH, Stage, UNDO_LASTS, seconds_left},
    model,
    parts::{
        View, bold, button, dangerous, faint, fill, gap, icon, line, needs_heed, padded, pictured,
        plain, running_bar, sign_button, signed_button, stacked,
    },
    words,
};

const SIDEBAR: f32 = 236.0;
const FOLDED: f32 = 56.0;
const WIDEST: f32 = 1000.0;
const COLUMNS_STACK_BELOW: f32 = 960.0;
const SIDEBAR_FOLDS_BELOW: f32 = 720.0;
const PROGRAM_IN_THE_SIDEBAR: f32 = 18.0;

pub fn is_laid_out_differently(before: f32, now: f32) -> bool {
    (is_stacked(before), is_folded(before)) != (is_stacked(now), is_folded(now))
}

pub fn is_stacked(width: f32) -> bool {
    width > 0.0 && width < COLUMNS_STACK_BELOW
}

pub fn is_folded(width: f32) -> bool {
    width > 0.0 && width < SIDEBAR_FOLDS_BELOW
}

pub fn window(app: &Keyring) -> View {
    match &app.stage {
        Stage::Reaching => shut::reaching(),
        Stage::Unreachable => shut::unreachable(),
        Stage::NotVerified => shut::not_verified(),
        Stage::Locked {
            has_a_former_password,
        } => shut::locked(app, *has_a_former_password),
        Stage::WillNotOpen(trouble) => shut::will_not_open(*trouble),
        Stage::Open if app.is_empty() => shut::nothing_kept(app),
        Stage::Open => open(app),
    }
}

fn open(app: &Keyring) -> View {
    Element::Several(Way::Joined, vec![sidebar(app), page(app)])
}

fn page(app: &Keyring) -> View {
    let (key, content) = if app.is_searching() {
        ("search".to_owned(), pages::search(app))
    } else {
        match app.page() {
            Page::Program(program) => (format!("program:{program}"), pages::program(app, &program)),
            Page::Ring(ring) => (format!("ring:{ring}"), pages::ring(app, &ring)),
            Page::Lately => ("lately".to_owned(), pages::lately(app)),
        }
    };
    let place = place_in_the_sidebar(app);
    let content = if is_folded(app.width) {
        Element::column(vec![search_field(app), content])
    } else {
        content
    };
    let mut above = heeds(app);

    let content = if above.is_empty() {
        content
    } else {
        above.extend([gap(6.0), content]);
        Element::column(above)
    };
    let around = if is_stacked(app.width) {
        (16.0, 16.0)
    } else {
        (28.0, 20.0)
    };

    let scrolled = Element::scrolled(
        format!("page:{key}"),
        Element::around(
            around.0,
            around.1,
            Element::page_as_wide_as(WIDEST, content),
        ),
    );
    let mut all = vec![scrolled];
    let strips = strips(app);

    if !strips.is_empty() {
        all.push(Element::around(around.0, 10.0, Element::column(strips)));
    }

    fill(
        "page",
        Element::entry_of("pages", (place, key), stacked(all)),
    )
}

fn place_in_the_sidebar(app: &Keyring) -> usize {
    let programs = model::programs(&app.listed, &app.gone);
    let rings = &app.listed.rings;

    match app.page() {
        Page::Program(shown) => programs
            .iter()
            .position(|program| program.id == shown)
            .unwrap_or_default(),

        Page::Ring(shown) => {
            let place = rings.iter().position(|ring| ring.id == shown);

            programs.len() + place.unwrap_or_default()
        }

        Page::Lately => programs.len() + rings.len(),
    }
}

fn search_field(app: &Keyring) -> View {
    let entered = app
        .is_searching()
        .then(|| app.rows().into_iter().next())
        .flatten()
        .map_or(Message::Nothing, Message::Unfolds);
    let field = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.query.clone(),
        unless_typed: words::search_the_keyring().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Searched),
        entered: Some(entered),
    });

    if app.query.is_empty() {
        return field;
    }

    Element::row(vec![
        fill("search-field", field),
        sign_button(
            Icon::Close,
            words::clear_search(),
            Message::Searched(String::new()),
        ),
    ])
}

struct Side {
    key: String,
    sign: View,
    name: String,
    count: Option<usize>,
    is_chosen: bool,
    means: Message,
}

fn side_row(app: &Keyring, side: Side, menu: Option<vde_toolkit::Menus<Message>>) -> View {
    let Side {
        key,
        sign,
        name,
        count,
        is_chosen,
        means,
    } = side;
    let is_folded = is_folded(app.width);

    let inner = if is_folded {
        Element::middle(sign)
    } else {
        let text = if is_chosen {
            Element::Text(vde_toolkit::Text {
                text: name.clone(),
                size: Size::Plain,
                tone: Tone::Accent,
                is_bold: true,
            })
        } else {
            plain(name.clone())
        };
        let mut all = vec![sign, fill(format!("{key}:name"), text)];

        all.extend(
            count
                .filter(|count| *count > 0)
                .map(|count| faint(vde_words::numbers().whole(count as u64))),
        );
        Element::row(all)
    };

    Area {
        around: (8.0, 0.0),
        least: 34.0,
        is_chosen,
        means: Some(means),
        menu,
        told: Some(name),
        ..Area::of(key, inner)
    }
    .into()
}

fn wide_of_the_sidebar(text_share: f32) -> f32 {
    const GROWS_BY: f32 = 0.5;

    SIDEBAR * (1.0 + (text_share - 1.0).max(0.0) * GROWS_BY)
}

fn sidebar(app: &Keyring) -> View {
    let shown = (!app.is_searching()).then(|| app.page());
    let is_folded = is_folded(app.width);
    let mut list = Vec::new();

    if !is_folded {
        list.push(padded(
            "programs-heading",
            (8.0, 0.0),
            28.0,
            Element::label(words::programs()),
        ));
    }

    for program in model::programs(&app.listed, &app.gone) {
        let is_chosen = shown.as_ref() == Some(&Page::Program(program.id.clone()));

        list.push(side_row(
            app,
            Side {
                key: format!("side:program:{}", program.id),
                sign: pictured(
                    app.faces.small(&program.id),
                    Icon::Window,
                    PROGRAM_IN_THE_SIDEBAR,
                ),
                name: app.faces.called(&program.id),
                count: Some(program.keeps),
                is_chosen,
                means: Message::Goes(Page::Program(program.id.clone())),
            },
            None,
        ));
    }

    if is_folded {
        list.push(gap(4.0));
        list.push(line());
        list.push(gap(4.0));
    } else {
        list.push(gap(6.0));
        list.push(padded(
            "keyrings-heading",
            (8.0, 0.0),
            0.0,
            Element::row(vec![
                fill("keyrings-name", Element::label(words::keyrings())),
                sign_button(Icon::Plus, words::new_keyring(), Message::AsksForARing),
            ]),
        ));
    }

    for ring in &app.listed.rings {
        let is_chosen = shown.as_ref() == Some(&Page::Ring(ring.id.clone()));
        let sign = if ring.id == PASSING {
            Icon::Hourglass
        } else {
            Icon::Key
        };
        let tone = if is_chosen { Tone::Accent } else { Tone::Plain };
        let menu = (ring.id != PASSING).then(|| {
            let entries = app.ring_menu(&ring.id);

            Rc::new(move || entries.clone()) as vde_toolkit::Menus<Message>
        });
        let count = ring
            .items
            .iter()
            .filter(|item| {
                !app.gone
                    .iter()
                    .any(|gone| gone.ring == ring.id && gone.item == item.id)
            })
            .count();

        list.push(side_row(
            app,
            Side {
                key: format!("side:ring:{}", ring.id),
                sign: icon(sign, PROGRAM_IN_THE_SIDEBAR, tone),
                name: app.called_ring(&ring.id),
                count: Some(count),
                is_chosen,
                means: Message::Goes(Page::Ring(ring.id.clone())),
            },
            menu,
        ));
    }

    if is_folded {
        list.push(Element::row(vec![
            Element::Spread,
            sign_button(Icon::Plus, words::new_keyring(), Message::AsksForARing),
            Element::Spread,
        ]));
    }

    let is_lately = shown.as_ref() == Some(&Page::Lately);
    let lately = side_row(
        app,
        Side {
            key: "side:lately".to_owned(),
            sign: icon(
                Icon::History,
                PROGRAM_IN_THE_SIDEBAR,
                if is_lately { Tone::Accent } else { Tone::Plain },
            ),
            name: words::lately().to_owned(),
            count: None,
            is_chosen: is_lately,
            means: Message::Goes(Page::Lately),
        },
        None,
    );
    let mut column = Vec::new();

    if !is_folded {
        column.push(search_field(app));
        column.push(gap(10.0));
    }

    column.push(Element::scrolled(
        "sidebar",
        Element::Several(Way::Close, list),
    ));
    column.push(gap(6.0));
    column.push(line());
    column.push(gap(6.0));
    column.push(lately);

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(if is_folded {
            FOLDED
        } else {
            wide_of_the_sidebar(app.text_share)
        }),
        around: (if is_folded { 8.0 } else { 10.0 }, 10.0),
        ..Area::of(
            "sidebar-ground",
            Element::with_one_mark("pages", stacked(column)),
        )
    }
    .into()
}

fn strip(key: &str, row: Vec<View>, runs_until: Option<(Instant, Duration)>) -> View {
    let mut all = vec![padded(
        format!("{key}:row"),
        (12.0, 4.0),
        40.0,
        Element::row(row),
    )];

    all.extend(runs_until.map(|(until, whole)| running_bar(until, whole)));

    Area {
        ground: Ground::Strip,
        ..Area::of(key, stacked(all))
    }
    .into()
}

pub fn heeds(app: &Keyring) -> Vec<View> {
    let of_the_file = app.listed.heed.map(|heed| {
        let why = match heed {
            Heed::AnotherFileWasPutThere => words::another_file_was_put_there(),
            Heed::FileOfTheDayBeforeWasUsed => words::file_of_the_day_before_was_used(),
        };

        needs_heed(
            "of-the-file",
            why,
            Some(button(words::dismiss(), Some(Message::TakesTheHeed))),
        )
    });
    let of_another = app
        .listed
        .answered_by_another
        .as_ref()
        .map(|name| needs_heed("of-another", words::another_app_answers(name), None));

    of_the_file.into_iter().chain(of_another).collect()
}

fn strips(app: &Keyring) -> Vec<View> {
    let now = Instant::now();
    let mut all = Vec::new();

    if !app.chosen.is_empty() {
        let mut row = vec![
            bold(words::chosen_count(app.chosen.len() as u64)),
            Element::Spread,
        ];

        if !app.rings_to_move_to(&app.chosen).is_empty() {
            row.push(signed_button(
                Icon::Exchange,
                words::move_to_another_keyring(),
                Message::OffersToMove(app.chosen.clone()),
                false,
            ));
        }

        row.push(dangerous(
            "remove-chosen",
            Icon::Trash,
            words::remove(),
            Message::Removes(app.chosen.clone()),
        ));
        all.push(strip("chosen-strip", row, None));
    }

    if let Some(until) = app.clipboard_until {
        let row = vec![
            icon(Icon::Check, 14.0, Tone::Success),
            plain(words::secret_copied()),
            fill(
                "copied-time",
                faint(words::leaves_the_clipboard(seconds_left(until, now))),
            ),
            button(words::clear_now(), Some(Message::ClearsTheClipboard)),
        ];

        all.push(strip("copied-strip", row, Some((until, CLIPBOARD_KEEPS))));
    }

    if let Some(removal) = &app.removal {
        let told = match removal.places.len() {
            1 => words::removed_one(&removal.name),
            many => words::removed_many(many as u64),
        };
        let row = vec![
            icon(Icon::Trash, 14.0, Tone::Faint),
            fill("removed-name", plain(told)),
            button(vde_words::common::undo(), Some(Message::Undoes)),
        ];

        all.push(strip(
            "removed-strip",
            row,
            Some((removal.until, UNDO_LASTS)),
        ));
    }

    all
}
