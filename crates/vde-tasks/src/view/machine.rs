use std::{rc::Rc, time::Duration};

use vde_load::{Graphics, Moment};
use vde_toolkit::{
    Area, BarButton, Choice, Element, Ground, Leads, Tone, Way,
    widgets::{Icon, Size},
};
use vde_words::sized;

use super::{has_room, in_even_rows, room, warning};
use crate::{
    app::{Message, Page, Span, Tasks},
    graph::{Core, Curve, Told, User, cores, large, most_of, small as small_graph},
    naming::{
        Resource, both_ways_told, clock_ago, clock_told, engine_told, lasting, power_told,
        share_told, warmth_told,
    },
    parts::{
        View, button, card, drops, entry, fill, fixed, icon, picture_of, rail, small, text, title,
        wrapping,
    },
    words,
};

const NARROWEST_SHORT_CARD: f32 = 150.0;

pub fn view(app: &Tasks) -> View {
    let mut all = vec![head(app)];

    all.extend(nearly_full(app));

    let there: Vec<Resource> = Resource::ALL
        .into_iter()
        .filter(|resource| *resource != Resource::Graphics || app.has_graphics())
        .collect();

    match app.grown {
        Some(grown) => {
            let others: Vec<View> = there
                .iter()
                .filter(|resource| **resource != grown)
                .map(|resource| short_card(app, *resource))
                .collect();

            all.push(in_even_rows(app, NARROWEST_SHORT_CARD, others));
            all.push(grown_card(app, grown));
            all.extend(using_the_most(app, grown));
            all.extend((grown == Resource::Network).then(|| network_of_apps(app)));
        }

        None => {
            let cards = there.into_iter().map(|resource| card_of(app, resource));

            all.push(Element::Several(Way::Down, cards.collect()));
        }
    }

    Element::column(all)
}

fn head(app: &Tasks) -> View {
    const ROOM_FOR_THE_SPANS_BESIDE: f32 = 420.0;
    const ROOM_FOR_HOW_LONG_IT_IS_ON: f32 = 520.0;

    let name = title(words::this_computer());
    let spans = app.grown.is_none().then(|| spans(app));

    if !has_room(app, ROOM_FOR_THE_SPANS_BESIDE) {
        return Element::close(
            std::iter::once(name)
                .chain(spans.map(|spans| Element::row(vec![spans, Element::Spread])))
                .collect(),
        );
    }

    let mut row = vec![fill("title", name)];

    if !app.seen.on_for.is_zero() && has_room(app, ROOM_FOR_HOW_LONG_IT_IS_ON) {
        row.push(small(words::on_for(lasting(app.seen.on_for)), Tone::Faint));
    }

    row.extend(spans);
    Element::row(row)
}

fn spans(app: &Tasks) -> View {
    let choices = Span::ALL
        .map(|span| Choice {
            text: span.name().to_owned(),
            tone: Tone::Plain,
            means: Message::Lasts(span),
        })
        .into();

    Element::at_most(
        app.grown_by_the_text(180.0),
        Element::Segmented(choices, Span::ALL.iter().position(|span| *span == app.span)),
    )
}

fn nearly_full(app: &Tasks) -> Option<View> {
    const FULL_FROM: f64 = 0.92;

    let memory = app.seen.machine.memory;
    let is_full = memory.total > 0 && memory.used as f64 / memory.total as f64 > FULL_FROM;
    let most = app
        .using_most(Resource::Memory, 1)
        .into_iter()
        .next()
        .filter(|_| is_full)?;

    Some(warning(
        app,
        "nearly-full",
        words::memory_nearly_full().to_owned(),
        words::uses_the_most(most.name.clone()),
        vec![button(
            None,
            words::show(),
            Some(Message::Goes(Page::Task(most.key.clone()))),
        )],
    ))
}

fn past_of(app: &Tasks) -> Vec<(Duration, Moment)> {
    app.past.of_the_last(app.span.long(), app.seen.at)
}

fn whole_of(app: &Tasks) -> f32 {
    app.seen.machine.memory.total as f32
}

fn number_told(app: &Tasks, resource: Resource) -> String {
    if app.seen.is_measured {
        resource.told(resource.of(&app.seen.numbers()))
    } else {
        String::new()
    }
}

fn below_the_number(app: &Tasks, resource: Resource) -> String {
    let machine = &app.seen.machine;

    match resource {
        Resource::Processor => words::cores_count(machine.cores.len() as u64),
        Resource::Memory if machine.memory.swapped > 0 => words::of_the_whole_and_swapped(
            sized(machine.memory.swapped),
            sized(machine.memory.total),
        ),

        Resource::Memory => words::of_the_whole(sized(machine.memory.total)),

        Resource::Graphics => machine
            .graphics
            .get(app.card)
            .map(told_of_the_card)
            .unwrap_or_default(),

        Resource::Disk => app
            .seen
            .free
            .map(|free| words::free(sized(free)))
            .unwrap_or_default(),

        Resource::Network => String::new(),
    }
}

fn card_of(app: &Tasks, resource: Resource) -> View {
    const TALL: f32 = 64.0;
    const ROOM_FOR_WHO_USES_IT: f32 = 520.0;

    let curve = Curve::of(&past_of(app), resource, app.span.long());
    let most = most_of(resource, &curve, whole_of(app));

    let mut row = vec![
        fixed(
            format!("number:{resource:?}"),
            app.grown_by_the_text(150.0),
            Element::Several(
                Way::Flush,
                vec![
                    small(resource.name(), Tone::Faint),
                    title(number_told(app, resource)),
                    wrapping(below_the_number(app, resource), Tone::Faint),
                ],
            ),
        ),
        fill(
            format!("graph:{resource:?}"),
            small_graph(curve, most, TALL, true),
        ),
    ];

    if has_room(app, ROOM_FOR_WHO_USES_IT) {
        let beside = if resource == Resource::Network {
            directions(app)
        } else {
            users(app, resource)
        };

        row.push(fixed(
            format!("users:{resource:?}"),
            app.grown_by_the_text(164.0),
            beside,
        ));
    }

    Area {
        ground: Ground::Card,
        around: (14.0, 10.0),
        least: 90.0,
        means: Some(Message::Grows(Some(resource))),
        ..Area::of(format!("card:{resource:?}"), Element::row(row))
    }
    .into()
}

fn users(app: &Tasks, resource: Resource) -> View {
    const SHOWN: usize = 2;

    if !app.seen.is_measured {
        return Element::gap(1.0);
    }

    let rows = app
        .using_most(resource, SHOWN)
        .into_iter()
        .map(|task| {
            Area {
                around: (8.0, 2.0),
                least: 30.0,
                means: Some(Message::Goes(Page::Task(task.key.clone()))),
                ..Area::of(
                    format!("user:{resource:?}:{:?}", task.key),
                    Element::row(vec![
                        picture_of(task, 16.0),
                        fill(
                            format!("user-name:{resource:?}:{:?}", task.key),
                            small(&task.name, Tone::Plain),
                        ),
                        small(resource.told(resource.of(&task.numbers)), Tone::Faint),
                    ]),
                )
            }
            .into()
        })
        .collect();

    Element::stacked(rows)
}

fn directions(app: &Tasks) -> View {
    if !app.seen.is_measured {
        return Element::gap(1.0);
    }

    let network = app.seen.machine.network;
    let row = |key: &str, name: &str, amount: f64| {
        Area {
            around: (8.0, 2.0),
            least: 30.0,
            ..Area::of(
                key,
                Element::row(vec![
                    fill(format!("{key}:name"), small(name, Tone::Plain)),
                    small(Resource::Network.told(amount as f32), Tone::Faint),
                ]),
            )
        }
        .into()
    };

    Element::stacked(vec![
        row("inward", words::received(), network.inward),
        row("outward", words::sent(), network.outward),
    ])
}

fn short_card(app: &Tasks, resource: Resource) -> View {
    const TALL: f32 = 26.0;

    let curve = Curve::of(&past_of(app), resource, app.span.long());
    let most = most_of(resource, &curve, whole_of(app));

    Area {
        ground: Ground::Card,
        around: (12.0, 8.0),
        least: 54.0,
        means: Some(Message::Grows(Some(resource))),
        ..Area::of(
            format!("short:{resource:?}"),
            Element::row(vec![
                fixed(
                    format!("short-number:{resource:?}"),
                    app.grown_by_the_text(72.0),
                    Element::Several(
                        Way::Flush,
                        vec![
                            small(resource.name(), Tone::Faint),
                            text(number_told(app, resource), Size::Plain, Tone::Plain, true),
                        ],
                    ),
                ),
                fill(
                    format!("short-graph:{resource:?}"),
                    small_graph(curve, most, TALL, false),
                ),
            ]),
        )
    }
    .into()
}

fn grown_card(app: &Tasks, resource: Resource) -> View {
    const USERS: usize = 12;

    let long = app.span.long();
    let past = match (resource, app.cards.get(app.card)) {
        (Resource::Graphics, Some(card)) => card.of_the_last(long, app.seen.at),
        _ => past_of(app),
    };

    let curve = Curve::of(&past, resource, long);
    let most = most_of(resource, &curve, whole_of(app));

    let users: Vec<User> = app
        .using_most(resource, USERS)
        .into_iter()
        .map(|task| {
            let past = app.past_of(&task.key, resource);

            User {
                name: task.name.clone(),
                picture: task.picture.clone(),
                curve: Curve::of(&past, resource, long),
            }
        })
        .collect();
    let dates = app.dates;

    let told = Told {
        resource,
        used: words::used(),
        users: users.into(),
        pointed: app.pointed,
        time_at: Rc::new(move |across| clock_ago(long.mul_f32((1.0 - across).max(0.0)), &dates)),
    };

    let shows_each_core = resource == Resource::Processor && app.choices.shows_each_core;
    let axis = Element::row(vec![
        fixed(
            "axis-room",
            if shows_each_core { 1.0 } else { 56.0 },
            Element::gap(1.0),
        ),
        fill(
            "axis-begin",
            small(words::ago(app.span.name()), Tone::Faint),
        ),
        small(words::now(), Tone::Faint),
    ]);

    let graph = if shows_each_core {
        each_core(app)
    } else {
        large(curve, most, told)
    };

    let mut all = head_of_the_grown(app, resource);

    all.extend([Element::gap(2.0), graph, axis]);

    if let Some(facts) = facts_in_a_row(app, resource) {
        all.extend([Element::gap(6.0), facts]);
    }

    if let Some(engines) = engines(app).filter(|_| resource == Resource::Graphics) {
        all.extend([Element::gap(4.0), engines]);
    }

    Area {
        ground: Ground::Card,
        around: (14.0, 10.0),
        ..Area::of(format!("grown:{resource:?}"), Element::close(all))
    }
    .into()
}

fn head_of_the_grown(app: &Tasks, resource: Resource) -> Vec<View> {
    const ROOM_FOR_ONE_ROW: f32 = 640.0;

    let mut first = vec![text(resource.name(), Size::Plain, Tone::Plain, true)];

    first.extend(cards_to_choose_from(app).filter(|_| resource == Resource::Graphics));

    let mut buttons: Vec<View> = each_core_or_all(app)
        .filter(|_| resource == Resource::Processor)
        .into_iter()
        .collect();

    buttons.push(
        Element::BarButton(BarButton {
            icon: Some(Icon::Above),
            swatch: None,
            text: String::new(),
            is_chosen: false,
            is_main: false,
            is_small: true,
            leads: Leads::Nowhere,
            means: Some(Message::Grows(None)),
            menu: None,
        })
        .told(words::smaller()),
    );

    let told = told_beside_the_name(app, resource);

    if has_room(app, ROOM_FOR_ONE_ROW) {
        first.extend([fill("grown-number", small(told, Tone::Faint)), spans(app)]);
        first.extend(buttons);
        return vec![Element::row(first)];
    }

    first.push(Element::Spread);
    first.extend(buttons);

    vec![
        Element::row(first),
        wrapping(told, Tone::Faint),
        Element::row(vec![spans(app), Element::Spread]),
    ]
}

fn told_of_the_card(card: &Graphics) -> String {
    if card.is_asleep {
        return words::is_asleep().to_owned();
    }

    let used = card.used.zip(card.total);

    used.map(|(used, total)| words::used_of(sized(used), sized(total)))
        .into_iter()
        .chain(card.warmth.map(warmth_told))
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

fn each_core(app: &Tasks) -> View {
    let long = app.span.long();

    let all = app
        .cores
        .iter()
        .zip(&app.seen.machine.cores)
        .enumerate()
        .map(|(at, (past, busy))| Core {
            name: words::core_numbered(at.to_string()),
            number: at.to_string(),
            busy: if app.seen.is_measured {
                share_told(*busy)
            } else {
                String::new()
            },
            curve: Curve::of(
                &past.of_the_last(long, app.seen.at),
                Resource::Processor,
                long,
            ),
        })
        .collect();

    cores(all, cores_beside_one_another(app))
}

fn cores_beside_one_another(app: &Tasks) -> usize {
    const AROUND_THE_CORES: f32 = 60.0;
    const NARROWEST: f32 = 48.0;

    let across = room(app) - AROUND_THE_CORES;

    (across / app.grown_by_the_text(NARROWEST)).max(1.0) as usize
}

fn each_core_or_all(app: &Tasks) -> Option<View> {
    let is_shown = app.choices.shows_each_core;

    (app.seen.machine.cores.len() > 1).then(|| {
        Element::BarButton(BarButton {
            icon: Some(Icon::Grid),
            swatch: None,
            text: String::new(),
            is_chosen: is_shown,
            is_main: false,
            is_small: true,
            leads: Leads::Nowhere,
            means: Some(Message::ShowsEachCore(!is_shown)),
            menu: None,
        })
        .told(words::each_core())
    })
}

fn cards_to_choose_from(app: &Tasks) -> Option<View> {
    let all = &app.seen.machine.graphics;
    let shown = all.get(app.card).filter(|_| all.len() > 1)?;
    let cards = all
        .iter()
        .enumerate()
        .map(|(at, card)| {
            let sign = if at == app.card {
                Icon::Check
            } else {
                Icon::Blank
            };

            entry(sign, &*card.name, Message::ShowsTheCard(at))
        })
        .collect();

    Some(drops(&*shown.name, vec![cards]))
}

fn told_beside_the_name(app: &Tasks, resource: Resource) -> String {
    let machine = &app.seen.machine;
    let number = number_told(app, resource);

    let told = match resource {
        Resource::Processor => vec![
            number,
            below_the_number(app, resource),
            machine.processor_name.to_string(),
        ],

        Resource::Graphics => match &machine.graphics[..] {
            [only] => vec![number, only.name.to_string()],
            _ => vec![number],
        },

        _ => vec![number, below_the_number(app, resource)],
    };
    let between = if resource == Resource::Memory {
        " "
    } else {
        " \u{b7} "
    };

    told.into_iter()
        .filter(|told| !told.is_empty())
        .collect::<Vec<_>>()
        .join(between)
}

fn facts(app: &Tasks, resource: Resource) -> Vec<(&'static str, String)> {
    let machine = &app.seen.machine;
    let flow = |amount: f64| resource.told(amount as f32);
    let known = |all: Vec<(&'static str, Option<String>)>| {
        all.into_iter()
            .filter_map(|(name, told)| Some((name, told?)))
            .collect()
    };

    match resource {
        Resource::Processor => known(vec![
            (words::speed(), machine.clock.map(clock_told)),
            (words::temperature(), machine.warmth.map(warmth_told)),
        ]),

        Resource::Memory => {
            let memory = machine.memory;

            known(vec![
                (
                    words::available(),
                    Some(sized(memory.total.saturating_sub(memory.used))),
                ),
                (
                    words::in_swap(),
                    (memory.swap > 0)
                        .then(|| words::used_of(sized(memory.swapped), sized(memory.swap))),
                ),
            ])
        }

        Resource::Graphics => machine
            .graphics
            .get(app.card)
            .map_or_else(Vec::new, |card| {
                known(vec![
                    (
                        words::memory_of_the_card(),
                        card.used
                            .zip(card.total)
                            .map(|(used, total)| words::used_of(sized(used), sized(total))),
                    ),
                    (
                        words::speed(),
                        card.clock.filter(|clock| *clock > 0).map(clock_told),
                    ),
                    (words::temperature(), card.warmth.map(warmth_told)),
                    (words::power_drawn(), card.power.map(power_told)),
                ])
            }),

        Resource::Disk if app.seen.is_measured => vec![
            (words::reading(), flow(machine.disk.inward)),
            (words::writing(), flow(machine.disk.outward)),
        ],

        Resource::Network if app.seen.is_measured => vec![
            (words::received(), flow(machine.network.inward)),
            (words::sent(), flow(machine.network.outward)),
        ],

        Resource::Disk | Resource::Network => Vec::new(),
    }
}

fn facts_in_a_row(app: &Tasks, resource: Resource) -> Option<View> {
    const NARROWEST: f32 = 120.0;

    let told: Vec<View> = facts(app, resource)
        .into_iter()
        .map(|(name, told)| {
            fill(
                format!("fact:{name}"),
                Element::Several(
                    Way::Flush,
                    vec![
                        small(name, Tone::Faint),
                        text(told, Size::Plain, Tone::Plain, true),
                    ],
                ),
            )
        })
        .collect();

    (!told.is_empty()).then(|| in_even_rows(app, NARROWEST, told))
}

fn engines(app: &Tasks) -> Option<View> {
    const NARROWEST: f32 = 110.0;

    let card = app.seen.machine.graphics.get(app.card)?;
    let all: Vec<View> = card
        .engines
        .iter()
        .map(|(engine, busy)| {
            let name = engine_told(*engine);

            fill(
                format!("engine:{engine:?}"),
                Element::Several(
                    Way::Flush,
                    vec![
                        Element::row(vec![
                            fill(format!("engine-name:{engine:?}"), small(name, Tone::Faint)),
                            small(share_told(*busy), Tone::Plain),
                        ]),
                        Element::gap(2.0),
                        rail(*busy),
                        Element::gap(4.0),
                    ],
                ),
            )
        })
        .collect();

    (!all.is_empty()).then(|| in_even_rows(app, NARROWEST, all))
}

fn using_the_most(app: &Tasks, resource: Resource) -> Vec<View> {
    const SHOWN: usize = 6;
    const ROOM_FOR_THE_RAILS: f32 = 600.0;

    let has_rails = has_room(app, ROOM_FOR_THE_RAILS);

    let using = app.using_most(resource, SHOWN);

    if using.is_empty() || !app.seen.is_measured {
        return Vec::new();
    }

    let whole = resource.of(&app.seen.numbers()).max(f32::EPSILON);
    let rows = using
        .into_iter()
        .map(|task| {
            let used = resource.of(&task.numbers);

            let mut row = vec![
                picture_of(task, 20.0),
                fill(
                    format!("most-name:{:?}", task.key),
                    Element::text(&task.name),
                ),
            ];

            if has_rails {
                row.push(fixed(
                    format!("most-rail:{:?}", task.key),
                    240.0,
                    rail(used / whole),
                ));
            }

            row.push(fixed(
                format!("most-number:{:?}", task.key),
                app.grown_by_the_text(84.0),
                Element::row(vec![
                    Element::Spread,
                    small(resource.told(used), Tone::Faint),
                ]),
            ));

            Area {
                around: (8.0, 2.0),
                least: 32.0,
                means: Some(Message::Goes(Page::Task(task.key.clone()))),
                told: task
                    .network()
                    .filter(|_| resource == Resource::Network)
                    .map(both_ways_told),
                ..Area::of(format!("most:{:?}", task.key), Element::row(row))
            }
            .into()
        })
        .collect();

    vec![
        Element::label(words::using_the_most_now()),
        Element::stacked(rows),
    ]
}

fn network_of_apps(app: &Tasks) -> View {
    let traffic = &app.traffic;
    let about = if traffic.could_not_be_counted() {
        words::network_of_apps_not_measured()
    } else {
        traffic
            .turning
            .word()
            .unwrap_or_else(|| words::network_of_apps_about())
    };

    card(
        "network-of-apps",
        vec![
            Area {
                around: (14.0, 4.0),
                least: 48.0,
                ..Area::of(
                    "network-of-apps-row",
                    Element::row(vec![
                        fill(
                            "network-of-apps-told",
                            Element::Several(
                                Way::Flush,
                                vec![
                                    text(words::network_of_apps(), Size::Plain, Tone::Plain, false),
                                    small(about, Tone::Faint),
                                ],
                            ),
                        ),
                        icon(Icon::Lock, 14.0, Tone::Faint),
                        fixed(
                            "network-of-apps-switch",
                            if traffic.turning.is_working() {
                                72.0
                            } else {
                                48.0
                            },
                            Element::Setting {
                                name: String::new(),
                                about: String::new(),
                                control: traffic
                                    .turning
                                    .switch(traffic.is_allowed, Message::TurnsTheNetworkOfApps),
                                before: None,
                            },
                        ),
                    ]),
                )
            }
            .into(),
        ],
    )
}
