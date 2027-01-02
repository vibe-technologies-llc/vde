use std::rc::Rc;

use vde_stream::{Dial, Knob, knobs};
use vde_toolkit::{
    Afloat, Area, BarButton, Button, Choice, Drops, Element, Frame, Leads, Placing, Setting, Tone,
    Tool, Tools,
    widgets::{Entry, Icon, Measure, Number, Rect},
};
use vde_words::{common, numbers, sized};

use crate::{
    app::{Camera, Filmed, Looking, Message, Stage},
    choosing::{rates_of, sizes_of},
    parts::{self, Shutter},
    takes::Sort,
    words,
};

pub const SHUTTER: &str = "shutter";
const FROM_THE_EDGES: f32 = 12.0;
const BAR_TALL: f32 = 58.0;
const BESIDE_THE_SIDES: f32 = 92.0;
const BESIDE_THE_SHUTTER: f32 = 148.0;
const BESIDE_THE_FILM_SHUTTER: f32 = 172.0;
const OUTGROWS_BY: f32 = 1.2;
const BETWEEN_AS_WELL: f32 = 4.0;

pub fn window(app: &Camera) -> Element<Message> {
    if app.own.is_in_front() {
        return app.own.view(words::camera(), |rows| {
            rows.sheet
                .group(common::settings(), vec![rows.font(), rows.text_size()]);
        });
    }

    let (depth, shown) = match &app.looking {
        Some(looking) => ((1, "looked at"), looked(app, looking)),
        None => ((0, "live"), live(app)),
    };

    Element::tab_of("deeper", depth, shown)
}

fn live(app: &Camera) -> Element<Message> {
    let counted = app.counting.map(|counting| counting.left);
    let shows_the_picture = matches!(app.stage, Stage::Live | Stage::Starting);

    let body = if shows_the_picture {
        let picture = app.frame.as_ref().map(|frame| frame.picture.clone());

        parts::shown(picture, app.is_dimmed, counted).called(words::what_the_camera_sees())
    } else {
        said(app)
    };
    let mut afloat = Vec::new();

    if app.stage == Stage::Starting {
        afloat.push(amid(Element::Floating(
            260.0,
            Box::new(Element::around(
                8.0,
                4.0,
                Element::Centred(vde_toolkit::Text {
                    text: words::starting().to_owned(),
                    ..vde_toolkit::Text::default()
                }),
            )),
        )));
    }

    if shows_the_picture {
        afloat.push(Afloat {
            place: at_the_foot(),
            inner: bar(app),
        });
    }

    if app.filmed.is_none() && !app.takes.is_empty() {
        afloat.push(thumb(app, shows_the_picture));
    }

    if let Some(filmed) = &app.filmed {
        afloat.push(Afloat {
            place: at_the_head(),
            inner: Element::Floating(112.0, Box::new(parts::elapsed(filmed.begun.elapsed()))),
        });
    }

    if app.shows_the_card && shows_the_picture {
        afloat.push(Afloat {
            place: at_the_head_end(),
            inner: card(app),
        });
    }

    if app.binned.is_some() {
        afloat.push(binned(app));
    }

    body.under(afloat)
}

fn said(app: &Camera) -> Element<Message> {
    const SIDE_OF_WHAT_IS_SAID: f32 = 24.0;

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

        Stage::Starting | Stage::Live => (Element::Spread, None),
    };
    let mut all = vec![Element::Spread, told];

    if let Some((text, means)) = offers {
        all.push(Element::row(vec![
            Element::Spread,
            Element::Button(Button {
                text: text.to_owned(),
                icon: None,
                is_main: true,
                means: Some(means),
            }),
            Element::Spread,
        ]));
    }

    all.push(Element::Spread);
    Element::column(all)
}

fn bar(app: &Camera) -> Element<Message> {
    let area = |key: &str, wide: f32, inner: Element<Message>| {
        Element::from(Area {
            wide: vde_toolkit::Wide::Fixed(wide),
            ..Area::of(key, inner)
        })
    };
    let shutter = |shutter, told: &str| {
        let area = Area {
            wide: vde_toolkit::Wide::Fixed(parts::SHUTTER_SIDE),
            means: Some(Message::Shutter),
            told: Some(told.to_owned()),
            ..Area::of(SHUTTER, parts::shutter(shutter))
        };

        Element::from(area).called(told)
    };

    if app.counting.is_some() {
        return Element::Floating(
            parts::SHUTTER_SIDE + 20.0,
            Box::new(Element::around(
                6.0,
                3.0,
                shutter(Shutter::StopsCounting, words::stop_counting()),
            )),
        );
    }

    let (before, middle, after) = match &app.filmed {
        Some(filmed) => (
            microphone(app, filmed),
            shutter(Shutter::Stops, words::stop_filming()),
            written(filmed),
        ),

        None => {
            let takes = if app.films() {
                shutter(Shutter::Film, words::start_filming())
            } else {
                shutter(Shutter::Photo, words::take_a_photo())
            };

            (modes(app), takes, tools(app))
        }
    };

    let side = if app.filmed.is_some() {
        let widest = (app.width - 2.0 * FROM_THE_EDGES - BESIDE_THE_SIDES) / 2.0;

        let grows_to = 1.0 + (app.text_share - 1.0).max(0.0) * OUTGROWS_BY;

        (BESIDE_THE_FILM_SHUTTER * grows_to).min(widest.max(BESIDE_THE_FILM_SHUTTER))
    } else {
        BESIDE_THE_SHUTTER
    };

    Element::Floating(
        2.0 * side + BESIDE_THE_SIDES,
        Box::new(Element::around(
            6.0,
            3.0,
            Element::row(vec![
                area("before", side, before),
                Element::around(BETWEEN_AS_WELL, 0.0, middle),
                area("after", side, after),
            ]),
        )),
    )
}

fn modes(app: &Camera) -> Element<Message> {
    if !app.can_film {
        return Element::gap(1.0);
    }

    let choice = |text: &str, takes_films| Choice {
        text: text.to_owned(),
        tone: Tone::Plain,
        means: Message::Films(takes_films),
    };
    let chosen = Element::Segmented(
        vec![choice(words::photo(), false), choice(words::film(), true)],
        Some(usize::from(app.films())),
    );

    chosen.called(words::mode())
}

fn tool(icon: Icon, text: String, is_chosen: bool, name: &str, means: Message) -> Element<Message> {
    let button = BarButton {
        icon: Some(icon),
        swatch: None,
        text,
        is_chosen,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means: Some(means),
        menu: None,
    };

    Element::BarButton(button).told(name)
}

fn tools(app: &Camera) -> Element<Message> {
    let timer = match app.kept.timer {
        0 => String::new(),
        seconds => words::seconds(seconds),
    };
    Element::row(vec![
        Element::Spread,
        tool(
            Icon::Timer,
            timer,
            app.kept.timer > 0,
            words::timer(),
            Message::Times,
        ),
        tool(
            Icon::Exchange,
            String::new(),
            app.kept.is_mirrored,
            words::mirror(),
            Message::Mirrors,
        ),
        tool(
            Icon::Sliders,
            String::new(),
            app.shows_the_card,
            words::camera_settings(),
            Message::Card,
        ),
    ])
}

fn microphone(app: &Camera, filmed: &Filmed) -> Element<Message> {
    if app.microphone().is_none() {
        return Element::gap(1.0);
    }

    let (icon, name) = if filmed.is_silent {
        (Icon::MicrophoneOff, words::let_the_microphone_be_heard())
    } else {
        (Icon::Microphone, words::silence_the_microphone())
    };

    Element::row(vec![
        tool(
            icon,
            String::new(),
            filmed.is_silent,
            name,
            Message::Silences,
        ),
        parts::meter(filmed.loudness, filmed.is_silent),
        Element::Spread,
    ])
}

fn written(filmed: &Filmed) -> Element<Message> {
    const AN_HOUR: u64 = 3600;

    let size = sized(filmed.bytes);
    let told = filmed.left.map_or_else(
        || size.clone(),
        |left| {
            let seconds = left.as_secs();
            let time = if seconds >= AN_HOUR {
                words::hours(numbers().whole(seconds / AN_HOUR))
            } else {
                words::minutes(numbers().whole(seconds / 60))
            };

            words::written_with_room(&size, &time)
        },
    );

    Element::label(told)
}

fn thumb(app: &Camera, is_beside_the_bar: bool) -> Afloat<Message> {
    const ALONE_UNDER: f32 = 640.0;

    let picture = app.thumb.clone();
    let area = Area {
        means: Some(Message::Looks),
        menu: Some({
            let menu = app.menu_of_a_take();

            Rc::new(move || menu.clone())
        }),
        told: Some(words::last_taken().to_owned()),
        ..Area::of("last", parts::thumb(picture, Rc::clone(&app.gives_lies)))
    };
    let key = app.last().map(crate::takes::Take::name).unwrap_or_default();
    let inner = Element::Floating(
        parts::THUMB_WIDE + 8.0,
        Box::new(Element::from(area).called(words::last_taken())),
    );
    let is_above = is_beside_the_bar && app.width < ALONE_UNDER;
    let place: Placing = Rc::new(move |over: Rect, size: (f32, f32), measure: &Measure| {
        let from = measure.of(FROM_THE_EDGES);
        let below = if is_above {
            measure.of(BAR_TALL + FROM_THE_EDGES)
        } else {
            0.0
        };

        (over.x + from, over.bottom() - from - below - size.1)
    });

    Afloat {
        place,
        inner: Element::arriving(key, (0.0, 24.0), inner),
    }
}

fn card(app: &Camera) -> Element<Message> {
    const WIDE: f32 = 300.0;
    const AROUND_THE_CARD: f32 = 182.0;
    const LEAST_TALL: f32 = 120.0;

    let Some(camera) = app.lensed() else {
        return Element::gap(1.0);
    };
    let mode = app.used().map(|(_, mode)| *mode);
    let mut rows = Vec::new();

    let cameras = app
        .cameras
        .iter()
        .map(|other| {
            (
                other.label.clone(),
                other.name == camera.name,
                Message::Chooses(other.name.clone()),
            )
        })
        .collect();

    rows.push(dropped(
        words::which_camera(),
        camera.label.clone(),
        cameras,
    ));

    if app.films() {
        rows.push(microphones(app));
    }

    if let Some(mode) = mode {
        let pixels = |width: i32, height: i32| words::pixels(height, width);
        let sizes = sizes_of(&camera.modes)
            .into_iter()
            .map(|size| {
                (
                    pixels(size.width, size.height),
                    size == mode.size,
                    Message::Sized([size.width, size.height]),
                )
            })
            .collect();
        let rates = rates_of(&camera.modes, mode.size)
            .into_iter()
            .map(|rate| {
                (
                    words::a_second(rate),
                    rate == mode.rate.a_second(),
                    Message::Paced(rate),
                )
            })
            .collect();

        rows.push(dropped(
            words::size(),
            pixels(mode.size.width, mode.size.height),
            sizes,
        ));
        rows.push(dropped(
            words::frames(),
            words::a_second(mode.rate.a_second()),
            rates,
        ));
    }

    rows.extend(turned(&camera.knobs));
    rows.push(Element::switch(
        words::save_mirrored(),
        app.kept.saves_mirrored,
        Message::SavesMirrored,
    ));

    if !camera.knobs.is_empty() {
        rows.push(Element::answers(vec![Element::Button(Button {
            text: words::put_back().to_owned(),
            icon: None,
            is_main: false,
            means: Some(Message::PutsBack),
        })]));
    }

    let tallest = (app.height - AROUND_THE_CARD).max(LEAST_TALL);

    Element::Floating(
        grown(app, WIDE),
        Box::new(Element::around(
            10.0,
            10.0,
            Element::no_taller_than(tallest, "camera card", Element::close(rows)),
        )),
    )
}

fn dropped(name: &str, text: String, choices: Vec<(String, bool, Message)>) -> Element<Message> {
    let entries: Vec<Entry<Message>> = choices
        .into_iter()
        .map(|(text, is_chosen, means)| Entry {
            means,
            icon: if is_chosen { Icon::Check } else { Icon::Blank },
            text,
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    Element::setting(
        name,
        "",
        Setting::Drops {
            text,
            drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
        },
        None,
    )
}

fn microphones(app: &Camera) -> Element<Message> {
    let chosen = app.microphone();
    let name = chosen
        .flatten()
        .map_or_else(|| common::none().to_owned(), |device| device.name.clone());
    let choices = app
        .microphones
        .iter()
        .map(|device| {
            (
                device.name.clone(),
                chosen
                    .flatten()
                    .is_some_and(|one| one.index == device.index),
                Message::Listens(Some(device.name.clone())),
            )
        })
        .chain([(
            common::none().to_owned(),
            chosen.is_none(),
            Message::Listens(Some(String::new())),
        )])
        .collect();

    dropped(words::microphone(), name, choices)
}

pub fn share_of(dial: &Dial, value: i32) -> Option<Number> {
    let Dial::Range { least, most, step } = *dial else {
        return None;
    };

    let reach = f64::from(most) - f64::from(least);

    (reach > 0.0).then(|| Number {
        value: (f64::from(value) - f64::from(least)) / reach,
        least: 0.0,
        most: 1.0,
        step: (f64::from(step.max(1)) / reach).max(0.01),
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    })
}

pub fn turned_to(dial: &Dial, share: f64) -> i32 {
    match *dial {
        Dial::Range { least, most, .. } => {
            let (least, most) = (f64::from(least), f64::from(most));

            (least + share * (most - least)).round() as i32
        }

        Dial::Switch | Dial::Choice(_) => share.round() as i32,
    }
}

fn turned(dials: &[(Knob, i32)]) -> Vec<Element<Message>> {
    const BY_ITSELF: i32 = 3;
    const BY_ITSELF_TOO: i32 = 0;
    const BY_HAND: i32 = 1;

    let dial = |id| dials.iter().find(|(knob, _)| knob.id == id);
    let slider = |id| {
        let (knob, value) = dial(id)?;

        let number = share_of(&knob.dial, *value)?;
        let dial = knob.dial.clone();
        let slid = Rc::new(move |share: f64| Message::Turns(id, turned_to(&dial, share)));

        Some(Element::Slider(number, slid))
    };
    let automatic = |id| {
        let (knob, value) = dial(id)?;

        let (is_on, turned) = match &knob.dial {
            Dial::Switch => (*value != 0, i32::from(*value == 0)),

            Dial::Choice(choices) => {
                let by_itself = [BY_ITSELF, BY_ITSELF_TOO]
                    .into_iter()
                    .find(|choice| choices.contains(choice))?;
                let is_on = *value != BY_HAND;

                (is_on, if is_on { BY_HAND } else { by_itself })
            }

            Dial::Range { .. } => return None,
        };

        Some((is_on, Message::Turns(id, turned)))
    };
    let mut rows = Vec::new();

    for (name, id, by_itself) in [
        (common::brightness(), knobs::BRIGHTNESS, None),
        (
            words::exposure(),
            knobs::EXPOSURE,
            Some(knobs::EXPOSURE_HOW),
        ),
        (
            words::warmth(),
            knobs::WARMTH,
            Some(knobs::AUTOMATIC_WARMTH),
        ),
        (words::focus(), knobs::FOCUS, Some(knobs::AUTOMATIC_FOCUS)),
    ] {
        let by_itself = by_itself.and_then(automatic);
        let is_by_itself = by_itself.as_ref().is_some_and(|(is_on, _)| *is_on);
        let slider = slider(id);

        match by_itself {
            Some((is_on, means)) => {
                rows.push(Element::setting(
                    name,
                    "",
                    Setting::Several {
                        options: vec![(words::auto().to_owned(), is_on, means)],
                    },
                    None,
                ));

                if !is_by_itself {
                    rows.extend(slider);
                }
            }

            None => {
                if let Some(slider) = slider {
                    rows.push(Element::text(name));
                    rows.push(slider);
                }
            }
        }
    }

    rows
}

fn grown(app: &Camera, wide: f32) -> f32 {
    const GROWS_BY: f32 = 0.5;

    let wide = wide * (1.0 + (app.text_share - 1.0).max(0.0) * GROWS_BY);

    wide.min(app.width - 2.0 * FROM_THE_EDGES).round()
}

fn binned(app: &Camera) -> Afloat<Message> {
    const WIDE: f32 = 360.0;

    let undo = Element::BarButton(BarButton {
        icon: Some(Icon::Undo),
        swatch: None,
        text: common::undo().to_owned(),
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means: Some(Message::Undoes),
        menu: None,
    });

    Afloat {
        place: at_the_head(),
        inner: Element::Floating(
            grown(app, WIDE),
            Box::new(Element::around(
                8.0,
                0.0,
                Element::row(vec![
                    Element::text(words::moved_to_bin()),
                    Element::Spread,
                    undo,
                ]),
            )),
        ),
    }
}

fn looked(app: &Camera, looking: &Looking) -> Element<Message> {
    let tool = |icon, name: &str, means| Tool::of(icon, "", Some(means)).told(name);
    let head = Element::Tools(Box::new(Tools {
        main: None,
        groups: vec![
            vec![Tool::of(Icon::Back, words::camera(), Some(Message::Back))],
            vec![
                tool(Icon::Copy, common::copy(), Message::Copies),
                tool(
                    Icon::Folder,
                    words::show_in_folder(),
                    Message::ShowsInFolder,
                ),
                tool(Icon::Trash, words::move_to_bin(), Message::Bins),
            ],
        ],
        at_the_end: Vec::new(),
    }));
    let is_film = app.looked_at().is_some_and(|take| take.sort == Sort::Film);
    let body = if is_film {
        let name = app
            .looked_at()
            .map(crate::takes::Take::name)
            .unwrap_or_default();
        let open = Element::Button(Button {
            text: common::open().to_owned(),
            icon: Some(Icon::Play),
            is_main: true,
            means: Some(Message::Opens),
        });

        Element::column(vec![
            Element::Spread,
            Element::Hollow(Icon::Strip, name, String::new()),
            Element::row(vec![Element::Spread, open, Element::Spread]),
            Element::Spread,
        ])
    } else {
        parts::looked(looking.picture.clone(), Rc::clone(&app.gives_lies))
    };
    let mut afloat = Vec::new();

    if app.hint.is_some() && !is_film {
        afloat.push(Afloat {
            place: at_the_head(),
            inner: Element::Floating(
                440.0,
                Box::new(Element::around(
                    8.0,
                    2.0,
                    Element::Centred(vde_toolkit::Text {
                        text: words::drag_hint().to_owned(),
                        ..vde_toolkit::Text::default()
                    }),
                )),
            ),
        });
    }

    if app.binned.is_some() {
        afloat.push(binned(app));
    }

    Element::framed(Frame {
        aside: None,
        head: Some(head),
        body: body.under(afloat),
        foot: None,
    })
}

fn amid(inner: Element<Message>) -> Afloat<Message> {
    Afloat {
        place: Rc::new(|over: Rect, size: (f32, f32), _: &Measure| {
            (
                over.x + (over.width - size.0) / 2.0,
                over.y + (over.height - size.1) / 2.0,
            )
        }),
        inner,
    }
}

fn at_the_foot() -> Placing {
    Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
        (
            over.x + (over.width - size.0) / 2.0,
            over.bottom() - measure.of(FROM_THE_EDGES) - size.1,
        )
    })
}

fn at_the_head() -> Placing {
    Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
        (
            over.x + (over.width - size.0) / 2.0,
            over.y + measure.of(FROM_THE_EDGES),
        )
    })
}

fn at_the_head_end() -> Placing {
    Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
        let from = measure.of(FROM_THE_EDGES);

        (over.right() - from - size.0, over.y + from)
    })
}
