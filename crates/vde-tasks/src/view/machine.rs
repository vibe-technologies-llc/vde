use std::{rc::Rc, time::Duration};

use vde_load::{Graphics, Moment};
use vde_toolkit::{
    Area, Choice, Element, Ground, Tone, Way,
    widgets::{Icon, Size},
};
use vde_words::sized;

use super::{SIDEBAR, warning};
use crate::{
    app::{Message, Page, Span, Tasks},
    graph::{Core, Curve, Told, User, cores, large, most_of, small as small_graph},
    naming::{
        Resource, clock_ago, clock_told, engine_told, lasting, power_told, share_told, warmth_told,
    },
    parts::{View, button, drops, entry, fill, fixed, picture_of, rail, small, text, title},
    words,
};

pub fn view(app: &Tasks) -> View {
    const ROOM_FOR_ALL_OF_THE_HEAD: f32 = 520.0;

    let has_room = app.width - app.grown_by_the_text(SIDEBAR) >= ROOM_FOR_ALL_OF_THE_HEAD;
    let mut head = vec![fill("title", title(words::this_computer()))];

    if !app.seen.on_for.is_zero() && has_room {
        head.push(small(words::on_for(lasting(app.seen.on_for)), Tone::Faint));
    }

    if app.grown.is_none() {
        head.push(spans(app));
    }

    let mut all = vec![Element::row(head)];

    all.extend(nearly_full(app));

    let there: Vec<Resource> = Resource::ALL
        .into_iter()
        .filter(|resource| *resource != Resource::Graphics || app.has_graphics())
        .collect();

    match app.grown {
        Some(grown) => {
            let others = there
                .iter()
                .filter(|resource| **resource != grown)
                .map(|resource| short_card(app, *resource))
                .collect();

            all.push(Element::row(others));
            all.push(grown_card(app, grown));
            all.extend(using_the_most(app, grown));
        }

        None => {
            let cards = there.into_iter().map(|resource| card(app, resource));

            all.push(Element::Several(Way::Down, cards.collect()));
        }
    }

    Element::column(all)
}

fn spans(app: &Tasks) -> View {
    let choices = Span::ALL
        .map(|span| Choice {
            text: span.name().to_owned(),
            tone: Tone::Plain,
            means: Message::Lasts(span),
        })
        .into();

    fixed(
        "spans",
        app.grown_by_the_text(196.0),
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

fn card(app: &Tasks, resource: Resource) -> View {
    const TALL: f32 = 64.0;

    let curve = Curve::of(&past_of(app), resource, app.span.long());
    let most = most_of(resource, &curve, whole_of(app));
    let beside = if resource == Resource::Network {
        directions(app)
    } else {
        users(app, resource)
    };

    Area {
        ground: Ground::Card,
        around: (14.0, 10.0),
        least: 90.0,
        means: Some(Message::Grows(Some(resource))),
        ..Area::of(
            format!("card:{resource:?}"),
            Element::row(vec![
                fixed(
                    format!("number:{resource:?}"),
                    app.grown_by_the_text(150.0),
                    Element::Several(
                        Way::Flush,
                        vec![
                            small(resource.name(), Tone::Faint),
                            title(number_told(app, resource)),
                            small(below_the_number(app, resource), Tone::Faint),
                        ],
                    ),
                ),
                fill(
                    format!("graph:{resource:?}"),
                    small_graph(curve, most, TALL, true),
                ),
                fixed(
                    format!("users:{resource:?}"),
                    app.grown_by_the_text(164.0),
                    beside,
                ),
            ]),
        )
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
        .filter_map(|task| {
            let past = app.pasts.get(&task.key)?.of_the_last(long, app.seen.at);

            Some(User {
                name: task.name.clone(),
                picture: task.picture.clone(),
                curve: Curve::of(&past, resource, long),
            })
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

    let head = Element::row(vec![
        text(resource.name(), Size::Plain, Tone::Plain, true),
        fill(
            "grown-number",
            small(
                [number_told(app, resource), below_the_number(app, resource)]
                    .into_iter()
                    .take(if resource == Resource::Graphics { 1 } else { 2 })
                    .filter(|told| !told.is_empty())
                    .collect::<Vec<_>>()
                    .join(if resource == Resource::Memory {
                        " "
                    } else {
                        " \u{b7} "
                    }),
                Tone::Faint,
            ),
        ),
        spans(app),
        Element::bar_button(Icon::Above, Some(Message::Grows(None))).told(words::smaller()),
    ]);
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

    let mut all = vec![head];

    all.extend(what_it_is(app, resource));
    all.extend([Element::gap(4.0), graph, axis]);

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

    cores(all)
}

fn what_it_is(app: &Tasks, resource: Resource) -> Option<View> {
    let machine = &app.seen.machine;

    match resource {
        Resource::Processor => {
            let choices = [
                (words::all_cores_together(), false),
                (words::each_core(), true),
            ]
            .map(|(name, shows_each)| Choice {
                text: name.to_owned(),
                tone: Tone::Plain,
                means: Message::ShowsEachCore(shows_each),
            })
            .into();

            Some(Element::row(vec![
                fill(
                    "processor-name",
                    small(&*machine.processor_name, Tone::Faint),
                ),
                fixed(
                    "each-core",
                    app.grown_by_the_text(196.0),
                    Element::Segmented(choices, Some(usize::from(app.choices.shows_each_core))),
                ),
            ]))
        }

        Resource::Graphics if machine.graphics.len() > 1 => {
            let cards = machine
                .graphics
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
            let shown = machine.graphics.get(app.card)?;

            Some(Element::row(vec![
                drops(&*shown.name, vec![cards]),
                Element::Spread,
            ]))
        }

        Resource::Graphics => machine
            .graphics
            .first()
            .filter(|card| !card.name.is_empty())
            .map(|card| small(&*card.name, Tone::Faint)),

        _ => None,
    }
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

    (!told.is_empty()).then(|| Element::row(told))
}

fn engines(app: &Tasks) -> Option<View> {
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

    (!all.is_empty()).then(|| Element::row(all))
}

fn using_the_most(app: &Tasks, resource: Resource) -> Vec<View> {
    const SHOWN: usize = 6;

    let using = app.using_most(resource, SHOWN);

    if using.is_empty() || !app.seen.is_measured {
        return Vec::new();
    }

    let whole = resource.of(&app.seen.numbers()).max(f32::EPSILON);
    let rows = using
        .into_iter()
        .map(|task| {
            let used = resource.of(&task.numbers);

            Area {
                around: (8.0, 2.0),
                least: 32.0,
                means: Some(Message::Goes(Page::Task(task.key.clone()))),
                ..Area::of(
                    format!("most:{:?}", task.key),
                    Element::row(vec![
                        picture_of(task, 20.0),
                        fill(
                            format!("most-name:{:?}", task.key),
                            Element::text(&task.name),
                        ),
                        fixed(
                            format!("most-rail:{:?}", task.key),
                            240.0,
                            rail(used / whole),
                        ),
                        fixed(
                            format!("most-number:{:?}", task.key),
                            84.0,
                            Element::row(vec![
                                Element::Spread,
                                small(resource.told(used), Tone::Faint),
                            ]),
                        ),
                    ]),
                )
            }
            .into()
        })
        .collect();

    vec![
        Element::label(words::using_the_most_now()),
        Element::stacked(rows),
    ]
}
