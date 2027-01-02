use std::rc::Rc;

use vde_toolkit::{
    Afloat, Area, Choice, Element, Ground, Many, Placing, Room, Slab, SlabGround, Tone, Wide,
    page_head::{PageHead, Quiet},
    widgets::{Icon, Measure, Rect, Size},
};
use vde_words::{common, numbers, sized};

use crate::{
    app::{Camera, Filmed, Looking, Message, Stage},
    parts::{self, Shutter},
    takes::{Sort, Take},
    thumbs::Small,
    values, words,
};

pub const SHUTTER: &str = "shutter";
const RAIL: f32 = 92.0;
const TOP_OF_THE_RAIL: f32 = 10.0;
const FOOT_OF_THE_RAIL: f32 = 12.0;
const MODES: f32 = 60.0;
const NARROW_FOOT: f32 = 78.0;
const ASIDE: f32 = 16.0;
const LEAST_FOR_THE_WORDS: f32 = 640.0;
const BESIDE_WORDS: f32 = 14.0;

pub fn window(app: &Camera) -> Element<Message> {
    if app.own.is_in_front() {
        return app.own.view(words::camera(), |rows| {
            rows.sheet
                .group(common::settings(), vec![rows.font(), rows.text_size()]);
        });
    }

    let (depth, seen) = match &app.looking {
        Some(looking) => ((1, "looked at"), looked(app, looking)),
        None => ((0, "live"), live(app)),
    };

    let seen = Element::tab_of("deeper", depth, seen);

    if app.is_narrow() {
        narrow(app, seen)
    } else {
        wide(app, seen)
    }
}

fn wide(app: &Camera, seen: Element<Message>) -> Element<Message> {
    let wide = rail_as_wide_as(app);
    let rail = Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(wide),
        around: ((wide - parts::WIDE_WITH_ITS_RING) / 2.0, 0.0),
        is_from_the_top: true,
        ..Area::of("rail", rail(app))
    };
    let page = Element::joined(vec![seen, rail.into()]);

    match line(app) {
        Some(line) => Element::stacked(vec![page, on_a_bar("line", values::LINE, line)]),
        None => page,
    }
}

fn narrow(app: &Camera, seen: Element<Message>) -> Element<Message> {
    let foot = match &app.looking {
        Some(looking) => strip_beside_the_way_back(app, looking),

        None => {
            let (before, after) = (modes_or_the_time(app), last(app));
            let side = |key, inner| Element::from(Area::of(key, inner));

            Element::around(
                ASIDE,
                0.0,
                Element::apart(
                    0,
                    vec![
                        side("before the shutter", before),
                        shutter(app),
                        side(
                            "after the shutter",
                            Element::apart(0, vec![Element::Spread, after]),
                        ),
                    ],
                ),
            )
        }
    };
    let edge = Area {
        ground: Ground::Card,
        least: 1.0,
        ..Area::of("edge of the foot", Element::gap(0.0))
    };
    let line = line(app).map(|line| on_a_bar("line", values::LINE, line));

    Element::stacked(
        [Some(seen), line, Some(edge.into())]
            .into_iter()
            .flatten()
            .chain([on_a_bar("foot", NARROW_FOOT, foot)])
            .collect(),
    )
}

fn on_a_bar(key: &str, tall: f32, inner: Element<Message>) -> Element<Message> {
    Area {
        ground: Ground::Bar,
        least: tall,
        ..Area::of(key, inner)
    }
    .into()
}

fn rail_as_wide_as(app: &Camera) -> f32 {
    const WITH_THE_TEXT: f32 = 44.0;

    (RAIL + (app.text_share - 1.0).max(0.0) * WITH_THE_TEXT).round()
}

fn line(app: &Camera) -> Option<Element<Message>> {
    if let Some(filmed) = &app.filmed {
        return Some(of_the_film(app, filmed));
    }

    if let Some(looking) = &app.looking {
        return Some(of_the_take(app, looking));
    }

    matches!(app.stage, Stage::Asking | Stage::Starting | Stage::Live).then(|| values::line(app))
}

fn live(app: &Camera) -> Element<Message> {
    let counted = app.counting.map(|counting| counting.left);
    let shows_the_picture =
        app.stage == Stage::Live || app.stage == Stage::Starting && app.frame.is_some();

    let seen = if shows_the_picture {
        let picture = app.frame.as_ref().map(|frame| frame.picture.clone());

        parts::shown(picture, app.is_dimmed, counted).called(words::what_the_camera_sees())
    } else {
        said(app)
    };

    seen.under(binned(app).into_iter().collect())
}

fn said(app: &Camera) -> Element<Message> {
    const SIDE_OF_WHAT_IS_SAID: f32 = 24.0;
    const CLOSER_TO_THE_BUTTON: f32 = -5.0;
    const ABOVE_THE_MIDDLE: f32 = 60.0;
    const TALL_ENOUGH: f32 = 400.0;

    let hollow = |icon, title: &str, about: &str| {
        Element::around(
            SIDE_OF_WHAT_IS_SAID,
            0.0,
            Element::Hollow(icon, title.to_owned(), about.to_owned()),
        )
    };
    let (told, offers) = match &app.stage {
        Stage::Asking => (hollow(Icon::Camera, words::asking(), ""), None),

        Stage::NoCamera => (
            hollow(Icon::Camera, words::no_camera(), words::no_camera_about()),
            None,
        ),

        Stage::Refused => (
            hollow(Icon::Prohibited, words::refused(), words::refused_about()),
            Some((words::ask_again(), Message::AsksAgain)),
        ),

        Stage::Unreachable => (
            hollow(
                Icon::Warning,
                words::unreachable(),
                words::unreachable_about(),
            ),
            Some((words::try_again(), Message::TriesAgain)),
        ),

        Stage::Silent => (
            hollow(Icon::Warning, words::silent(), words::silent_about()),
            Some((words::try_again(), Message::TriesAgain)),
        ),

        Stage::Busy { program, .. } => {
            let (title, about) = match program {
                Some(program) => (words::busy(program), words::busy_about(program)),

                None => (
                    words::busy_other().to_owned(),
                    words::busy_other_about().to_owned(),
                ),
            };
            let another =
                (app.cameras.len() > 1).then(|| (words::use_another(), Message::UsesAnother));

            (hollow(Icon::Camera, &title, &about), another)
        }

        Stage::Starting | Stage::Live => (hollow(Icon::Camera, words::starting(), ""), None),
    };
    let mut all = vec![free_room(), told];

    if let Some((text, means)) = offers {
        all.push(Element::gap(CLOSER_TO_THE_BUTTON));
        all.push(in_the_middle(Element::main_button(text, means)));
    }

    all.push(free_room());

    if app.height >= TALL_ENOUGH {
        all.push(Element::gap(ABOVE_THE_MIDDLE));
    }

    Element::stacked(all)
}

fn in_the_middle(inner: Element<Message>) -> Element<Message> {
    Element::apart(0, vec![Element::Spread, inner, Element::Spread])
}

fn free_room() -> Element<Message> {
    Element::Filling(Rc::new(|_, _| {}))
}

fn rail(app: &Camera) -> Element<Message> {
    if let Some(looking) = &app.looking {
        return strip_below_the_way_back(app, looking);
    }

    Element::stacked(vec![
        Element::gap(TOP_OF_THE_RAIL),
        modes_or_the_time(app),
        free_room(),
        in_the_middle(shutter(app)),
        free_room(),
        Element::gap(-parts::RING_OF_A_THUMB),
        in_the_middle(last(app)),
        Element::gap(FOOT_OF_THE_RAIL - parts::RING_OF_A_THUMB),
    ])
}

fn modes_or_the_time(app: &Camera) -> Element<Message> {
    const ABOVE_THE_TIME: f32 = 4.0;
    const WIDEST_MODES: f32 = 200.0;

    if let Some(filmed) = &app.filmed {
        let told = parts::elapsed(filmed.begun.elapsed(), !app.is_narrow());

        if app.is_narrow() {
            return told;
        }

        return Area {
            least: MODES,
            is_from_the_top: true,
            around: (0.0, ABOVE_THE_TIME),
            ..Area::of("time", told)
        }
        .into();
    }

    if !app.can_film {
        return Element::blank(1.0, if app.is_narrow() { 1.0 } else { MODES });
    }

    let choice = |text: &str, takes_films| Choice {
        text: text.to_owned(),
        tone: Tone::Plain,
        means: Message::Films(takes_films),
    };
    let chosen = Element::Segmented(
        vec![choice(words::photo(), false), choice(words::film(), true)],
        Some(usize::from(app.films())),
    )
    .called(words::mode());

    let chosen = if app.is_narrow() {
        let modes = Element::at_most(WIDEST_MODES, chosen);
        let modes = if app.is_dead() { modes.off() } else { modes };

        return Element::apart(0, vec![modes, Element::Spread]);
    } else {
        Element::as_tall_as(MODES, chosen)
    };

    if app.is_dead() { chosen.off() } else { chosen }
}

fn shutter(app: &Camera) -> Element<Message> {
    let (shutter, told) = if app.counting.is_some() {
        (Shutter::StopsCounting, words::stop_counting())
    } else if app.is_filming() {
        (Shutter::Stops, words::stop_filming())
    } else if app.films() {
        (Shutter::Film, words::start_filming())
    } else {
        (Shutter::Photo, words::take_a_photo())
    };
    let is_dead = app.is_dead() && !app.is_filming();

    let area = Element::from(Area {
        wide: Wide::Fixed(parts::SHUTTER_SIDE),
        means: (!is_dead).then_some(Message::Shutter),
        told: Some(told.to_owned()),
        ..Area::of(SHUTTER, parts::shutter(shutter, is_dead))
    })
    .called(told);

    if is_dead { area.off() } else { area }
}

fn last(app: &Camera) -> Element<Message> {
    let Some(take) = app.last().filter(|_| !app.is_filming()) else {
        return Element::blank(parts::WIDE_WITH_ITS_RING, parts::TALL_WITH_ITS_RING);
    };
    let small = Small {
        picture: app.thumb.clone(),
        lasts: None,
    };

    let thumb = parts::thumb(
        small,
        sign_of(take.sort),
        false,
        Some(Rc::clone(&app.gives_lies)),
    );

    let area = Area {
        menu: Some(values::menu_of(app.menu_of_a_take())),
        told: Some(words::last_taken().to_owned()),
        ..around_a_thumb("last", Message::Looks, thumb)
    };

    Element::arriving(
        take.name(),
        (0.0, 24.0),
        Element::from(area).called(words::last_taken()),
    )
}

const fn sign_of(sort: Sort) -> Icon {
    match sort {
        Sort::Photo => Icon::Image,
        Sort::Film => Icon::Strip,
    }
}

fn around_a_thumb(key: &str, means: Message, thumb: Element<Message>) -> Area<Message> {
    Area {
        wide: Wide::Fixed(parts::WIDE_WITH_ITS_RING),
        means: Some(means),
        ..Area::of(key, thumb)
    }
}

fn of_the_film(app: &Camera, filmed: &Filmed) -> Element<Message> {
    const BETWEEN_FACTS: u16 = 28;
    const BESIDE_THE_CURVE: u16 = 6;

    let mode = app.used().map(|(_, mode)| *mode);
    let size = values::fact(words::weight(), sized(filmed.bytes));
    let left = filmed
        .left
        .map(|left| values::fact(words::time_left(), long(left.as_secs())));
    let of_the_mode = mode.filter(|_| !app.is_narrow()).map(|mode| {
        [
            values::fact(
                words::size(),
                words::pixels(mode.size.height, mode.size.width),
            ),
            values::fact(words::frames(), words::a_second(mode.rate.a_second())),
        ]
    });

    let facts = [Some(size), left]
        .into_iter()
        .flatten()
        .chain(of_the_mode.into_iter().flatten())
        .collect();
    let heard = app.microphone().is_some().then(|| {
        let (icon, name) = if filmed.is_silent {
            (Icon::MicrophoneOff, words::let_the_microphone_be_heard())
        } else {
            (Icon::Microphone, words::silence_the_microphone())
        };
        let loudness = filmed.heard.clone();

        Element::apart(
            BESIDE_THE_CURVE,
            vec![
                Element::bar_button(icon, Some(Message::Silences)).told(name),
                parts::heard(loudness.into_iter(), filmed.curve.clone()),
            ],
        )
    });

    Element::around(
        ASIDE,
        values::ABOVE_A_VALUE,
        Element::apart(
            0,
            [Element::apart(BETWEEN_FACTS, facts), Element::Spread]
                .into_iter()
                .chain(heard)
                .collect(),
        ),
    )
}

fn long(seconds: u64) -> String {
    const AN_HOUR: u64 = 3600;

    let minutes = numbers().whole(seconds % AN_HOUR / 60);

    if seconds >= AN_HOUR {
        words::hours_and_minutes(numbers().whole(seconds / AN_HOUR), minutes)
    } else {
        words::minutes(minutes)
    }
}

fn of_the_take(app: &Camera, looking: &Looking) -> Element<Message> {
    let Some(take) = app.looked_at() else {
        return Element::gap(1.0);
    };
    let count = app.takes.len();
    let place = words::place_of(count, numbers().whole((count - looking.at) as u64));
    let about = looking.bytes.map_or_else(
        || place.clone(),
        |bytes| format!("{place} · {}", sized(bytes)),
    );

    let has_words = app.width >= LEAST_FOR_THE_WORDS * app.text_share;
    let command = |key, icon, text: &str, tone, means| {
        Quiet {
            tone,
            has_words,
            ..Quiet::of(key, icon, text, Some(means))
        }
        .element()
    };

    PageHead {
        name: Element::Text(vde_toolkit::Text {
            text: take.name(),
            size: Size::Plain,
            tone: Tone::Plain,
            is_bold: true,
        }),
        about,
        ..PageHead::of(
            "",
            vec![
                command(
                    "copy",
                    Icon::Copy,
                    common::copy(),
                    Tone::Plain,
                    Message::Copies,
                ),
                command(
                    "show",
                    Icon::FolderOpen,
                    words::show_in_folder(),
                    Tone::Plain,
                    Message::ShowsInFolder,
                ),
                command(
                    "trash",
                    Icon::Trash,
                    words::move_to_bin(),
                    Tone::Danger,
                    Message::Bins,
                ),
            ],
        )
    }
    .element()
}

fn way_back(app: &Camera) -> Element<Message> {
    const WIDE: f32 = 72.0;
    const TALL: f32 = 46.0;
    const WITH_THE_TEXT: f32 = 20.0;
    const SIGN: f32 = 16.0;
    const BETWEEN: f32 = 3.0;

    let told = Element::stacked(vec![
        in_the_middle(parts::sign(Icon::Camera, SIGN)),
        Element::gap(BETWEEN),
        in_the_middle(Element::Text(vde_toolkit::Text {
            text: words::back().to_owned(),
            size: Size::Small,
            ..vde_toolkit::Text::default()
        })),
    ]);

    Element::from(Area {
        ground: Ground::Button,
        wide: Wide::Fixed(WIDE),
        least: TALL + (app.text_share - 1.0).max(0.0) * WITH_THE_TEXT,
        means: Some(Message::Back),
        ..Area::of("way back", told)
    })
    .called(words::camera())
}

fn small_of_a_take(small: Small, (at, take): (usize, &Take), is_chosen: bool) -> Element<Message> {
    let name = take.name();
    let thumb = parts::thumb(small, sign_of(take.sort), is_chosen, None);

    Element::from(around_a_thumb(
        &format!("take: {name}"),
        Message::LooksAt(at),
        thumb,
    ))
    .called(name)
}

fn strip_below_the_way_back(app: &Camera, looking: &Looking) -> Element<Message> {
    const BELOW_THE_WAY_BACK: f32 = 8.0;
    const ABOVE_A_CHOSEN_ONE: f32 = 4.0;

    let (takes, thumbs, at) = (Rc::clone(&app.takes), Rc::clone(&app.thumbs), looking.at);
    let count = takes.len();

    let many = Element::Many(Many {
        count,
        wide: None,
        tall: parts::TALL_WITH_ITS_RING,
        is_a_table: true,
        made: Rc::new(move |place| {
            let shown = count
                .checked_sub(place + 1)
                .and_then(|at| Some((at, takes.get(at)?)));

            shown.map_or_else(
                || Element::gap(1.0),
                |(one, take)| {
                    in_the_middle(small_of_a_take(
                        thumbs.wanted(&take.path),
                        (one, take),
                        one == at,
                    ))
                },
            )
        }),
        picks: None,
        naming: None,
        named: None,
    });

    Element::stacked(vec![
        Element::gap(TOP_OF_THE_RAIL),
        in_the_middle(way_back(app)),
        Element::gap(BELOW_THE_WAY_BACK - ABOVE_A_CHOSEN_ONE),
        Element::scrolled("strip", many),
    ])
}

fn strip_beside_the_way_back(app: &Camera, looking: &Looking) -> Element<Message> {
    const AROUND_THE_ONE: usize = 24;
    const AS_MUCH_AS_ITS_BAR: f32 = 9.0;

    let count = app.takes.len();
    let shown = count.saturating_sub(looking.at + 1);
    let from = shown.saturating_sub(AROUND_THE_ONE);

    let until = (shown + AROUND_THE_ONE).min(count);
    let all = (from..until)
        .filter_map(|place| {
            let at = count.checked_sub(place + 1)?;
            let take = app.takes.get(at)?;
            let small = app.thumbs.wanted(&take.path);

            Some(small_of_a_take(small, (at, take), at == looking.at))
        })
        .collect();

    Element::with_room(
        Room {
            before: ASIDE,
            ..Room::default()
        },
        Element::apart(
            8,
            vec![
                way_back(app),
                Element::with_room(
                    Room {
                        above: AS_MUCH_AS_ITS_BAR,
                        ..Room::default()
                    },
                    Element::sideways("strip", Element::apart(0, all)),
                ),
            ],
        ),
    )
}

fn looked(app: &Camera, looking: &Looking) -> Element<Message> {
    let is_film = app.looked_at().is_some_and(|take| take.sort == Sort::Film);
    let mut afloat = Vec::new();

    if is_film && looking.picture.is_some() {
        afloat.push(Afloat {
            place: amid(),
            inner: Slab {
                ground: SlabGround::Bar,
                corner: 29.0,
                around: Room::default(),
                inner: plays(),
            }
            .into(),
        });
    }

    let seen = if is_film && looking.picture.is_none() {
        let name = app.looked_at().map(Take::name).unwrap_or_default();

        Element::stacked(vec![
            free_room(),
            Element::Hollow(Icon::Strip, name, String::new()),
            in_the_middle(Element::main_button(common::open(), Message::Opens)),
            free_room(),
        ])
    } else {
        parts::looked(looking.picture.clone(), Rc::clone(&app.gives_lies))
    };

    if app.hint.is_some() && !is_film && app.binned.is_none() {
        afloat.push(note(
            "hint",
            vec![Element::text(words::drag_hint())],
            BESIDE_WORDS,
        ));
    }

    afloat.extend(binned(app));
    seen.under(afloat)
}

fn plays() -> Element<Message> {
    Element::from(Area {
        wide: Wide::Snug,
        means: Some(Message::Opens),
        ..Area::of("plays", parts::plays())
    })
    .called(common::open())
}

fn note(key: &str, parts: Vec<Element<Message>>, after: f32) -> Afloat<Message> {
    const CORNER: f32 = 10.0;
    const TALL: f32 = 38.0;
    const BETWEEN: u16 = 14;

    let inner = Area {
        wide: Wide::Snug,
        least: TALL,
        ..Area::of(key, Element::apart(BETWEEN, parts))
    };
    let slab = Slab {
        ground: SlabGround::Raised,
        corner: CORNER,
        around: Room {
            before: BESIDE_WORDS,
            after,
            ..Room::default()
        },
        inner: inner.into(),
    };

    Afloat {
        place: at_the_foot(),
        inner: slab.into(),
    }
}

fn binned(app: &Camera) -> Option<Afloat<Message>> {
    const BESIDE_THE_BUTTON: f32 = 6.0;

    app.binned.as_ref()?;

    let undo = Quiet::of("undo", Icon::Undo, common::undo(), Some(Message::Undoes)).element();

    Some(note(
        "moved to trash",
        vec![Element::text(words::moved_to_bin()), undo],
        BESIDE_THE_BUTTON,
    ))
}

fn amid() -> Placing {
    Rc::new(|over: Rect, size: (f32, f32), _: &Measure| {
        (
            over.x + (over.width - size.0) / 2.0,
            over.y + (over.height - size.1) / 2.0,
        )
    })
}

fn at_the_foot() -> Placing {
    const ABOVE_THE_FOOT: f32 = 14.0;

    Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
        (
            over.x + (over.width - size.0) / 2.0,
            over.bottom() - measure.of(ABOVE_THE_FOOT) - size.1,
        )
    })
}
