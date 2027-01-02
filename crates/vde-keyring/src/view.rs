mod asking;
mod list;
mod pages;
mod pane;
mod reads;
mod shut;
mod side;

use std::time::{Duration, Instant};

use vde_toolkit::{Area, Element, Ground, Room, Tone, widgets::Icon};
use vde_vault::{Heed, PASSING, Place};

pub use self::asking::dialog;
use crate::{
    app::{CLIPBOARD_KEEPS, Keyring, Message, Page, Stage, UNDO_LASTS, seconds_left},
    model::{self, Group},
    parts::{
        View, bold, button, faint, fill, icon, needs_heed, padded, plain, running_bar, stacked,
    },
    words,
};

const SIDEBAR: f32 = 206.0;
const FOLDED: f32 = 52.0;
const PANE: f32 = 296.0;
const LIST_LEAST: f32 = 290.0;
const SIDEBAR_FOLDS_BELOW: f32 = 720.0;
const INSIDE: f32 = 16.0;

pub struct Seen {
    pub groups: Vec<Group>,
    pub in_hand: Option<Place>,
}

impl Seen {
    fn of(app: &Keyring) -> Self {
        let groups = app.groups();

        Self {
            in_hand: app.in_hand_among(&groups),
            groups,
        }
    }
}

fn grown(wide: f32, text_share: f32) -> f32 {
    const GROWS_BY: f32 = 0.5;

    (wide * (1.0 + (text_share - 1.0).max(0.0) * GROWS_BY)).round()
}

pub fn is_laid_out_differently(before: f32, now: f32, text_share: f32) -> bool {
    let laid_out = |width| (has_a_pane(width, text_share), is_folded(width));

    laid_out(before) != laid_out(now)
}

pub fn has_a_pane(width: f32, text_share: f32) -> bool {
    width <= 0.0 || width >= grown(SIDEBAR, text_share) + grown(PANE, text_share) + LIST_LEAST
}

fn room_of_the_list(app: &Keyring) -> f32 {
    if app.width <= 0.0 {
        return f32::INFINITY;
    }

    let side = if is_folded(app.width) {
        FOLDED
    } else {
        grown(SIDEBAR, app.text_share)
    };
    let pane = if app.has_a_pane() {
        grown(PANE, app.text_share)
    } else {
        0.0
    };

    app.width - side - pane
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
        Stage::Open => open(app),
    }
}

fn open(app: &Keyring) -> View {
    let seen = Seen::of(app);
    let beside = app
        .has_a_pane()
        .then(|| pane::beside_the_list(app, seen.in_hand.as_ref(), grown(PANE, app.text_share)))
        .flatten();

    Element::joined(
        [side::bar(app), page(app, &seen)]
            .into_iter()
            .chain(beside)
            .collect(),
    )
}

fn page(app: &Keyring, seen: &Seen) -> View {
    let key = format!("{:?}", app.page);
    let deeper = seen
        .in_hand
        .as_ref()
        .filter(|_| app.is_deep && !app.has_a_pane());
    let content = match deeper {
        Some(place) => pane::as_a_page(app, place),
        None => pages::shown(app, seen),
    };

    let strip = Element::tab_of(
        "depth",
        (
            usize::from(deeper.is_some()),
            format!("{key} {}", deeper.is_some()),
        ),
        content,
    );
    let entry = Element::entry_of("pages", (place_in_the_sidebar(app), key), strip);
    let strips = strips(app, seen);
    let mut all = vec![fill("page-itself", entry)];

    if !strips.is_empty() {
        all.push(Element::around(INSIDE, 10.0, Element::column(strips)));
    }

    fill("page", stacked(all))
}

fn place_in_the_sidebar(app: &Keyring) -> usize {
    const BEFORE_THE_APPS: usize = 2;

    let programs = model::programs(&app.listed, &app.gone);
    let rings = &app.listed.rings;

    match &app.page {
        Page::All => 0,
        Page::Lately => 1,

        Page::Program(shown) => {
            let place = programs.iter().position(|program| program.id == *shown);

            BEFORE_THE_APPS + place.unwrap_or_default()
        }

        Page::Ring(shown) => {
            let place = rings.iter().position(|ring| ring.id == *shown);

            BEFORE_THE_APPS + programs.len() + place.unwrap_or_default()
        }
    }
}

fn sign_of_a_ring(ring: &str) -> Icon {
    if ring == PASSING {
        Icon::Hourglass
    } else {
        Icon::Key
    }
}

fn strip(key: &str, row: Vec<View>, runs_until: Option<(Instant, Duration)>) -> View {
    let mut all = vec![padded(
        format!("{key}:row"),
        (12.0, 4.0),
        40.0,
        Element::row(row),
    )];

    all.extend(runs_until.map(|(until, whole)| {
        let within_the_line = Room {
            before: 12.0,
            after: 12.0,
            above: 0.0,
            below: 6.0,
        };

        Element::with_room(within_the_line, running_bar(until, whole))
    }));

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

fn strips(app: &Keyring, seen: &Seen) -> Vec<View> {
    let now = Instant::now();
    let has_a_pane = app.has_a_pane();
    let is_seen = |place: &Place| {
        seen.in_hand.as_ref() == Some(place) && app.chosen.is_empty() && (has_a_pane || app.is_deep)
    };
    let mut all = Vec::new();

    if !has_a_pane && !app.chosen.is_empty() {
        let mut row = vec![
            bold(words::chosen_count(app.chosen.len() as u64)),
            Element::Spread,
        ];

        row.extend(pane::moves_and_removes(app));
        all.push(strip("chosen-strip", row, None));
    }

    if let Some(until) = app
        .clipboard_until
        .filter(|_| !app.copied.as_ref().is_some_and(is_seen))
    {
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
