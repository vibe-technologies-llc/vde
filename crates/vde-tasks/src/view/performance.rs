use std::rc::Rc;

use vde_load::{Flow, Moment, Past};
use vde_toolkit::{
    Area, BarButton, Choice, Drawn, Element, Leads, Room, Tone, Way,
    page_head::PageHead,
    soft_graph::{Curve, SoftGraph},
    widgets::{Icon, Ink, Rect, Size},
};
use vde_words::{numbers, sized};

use super::{has_room, in_even_rows, inset, paged, room, scrolled, sidebar, warning};
use crate::{
    app::{Message, Page, Span, Tasks},
    graph::{Core, Graph, Stretch, Told, User, cores, large},
    naming::{
        Resource, both_ways_told, clock_ago, clock_told, engine_told, lasting, power_told,
        share_told, warmth_told,
    },
    parts::{View, button, card, drops, entry, fill, fixed, icon, picture_of, rail, small, text},
    words,
};

pub fn view(app: &Tasks, resource: Resource) -> View {
    const BESIDE: f32 = 8.0;

    let mut commands = Vec::new();

    commands.extend(each_core_or_all(app).filter(|_| resource == Resource::Processor));
    commands.extend([
        Element::blank(BESIDE, 1.0),
        spans(app),
        Element::blank(BESIDE, 1.0),
    ]);

    let head = PageHead {
        about: hardware(app, resource),
        ..PageHead::of(sidebar::named(app, resource), commands)
    };
    let mut all: Vec<View> = nearly_full(app)
        .filter(|_| resource == Resource::Memory)
        .into_iter()
        .collect();

    all.extend(facts_in_a_row(app, resource));
    all.extend(choices_and_legend(app, resource));
    all.push(graph(app, resource));

    all.extend(match resource {
        Resource::Memory => Some(what_memory_holds(app)),
        Resource::Graphics => engines(app),
        Resource::Network => Some(network_of_apps(app)),
        Resource::Processor | Resource::Disk => None,
    });

    let all = all
        .into_iter()
        .map(inset)
        .chain(using_the_most(app, resource))
        .collect();
    let page = scrolled(&format!("performance:{resource:?}"), Element::column(all));

    paged(app, head, vec![page])
}

fn spans(app: &Tasks) -> View {
    let choices = Span::ALL
        .map(|span| Choice {
            text: span.name().to_owned(),
            tone: Tone::Plain,
            means: Message::Lasts(span),
        })
        .into();

    let chosen = Span::ALL.iter().position(|span| *span == app.span);

    Element::at_most(
        app.grown_by_the_text(260.0),
        Element::Segmented(choices, chosen),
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

fn hardware(app: &Tasks, resource: Resource) -> String {
    let machine = &app.seen.machine;

    match resource {
        Resource::Processor => machine.processor_name.to_string(),
        Resource::Memory => words::installed(sized(machine.memory.total)),

        Resource::Disk => machine
            .drives
            .get(app.drive)
            .map(|drive| format!("{} \u{b7} {}", drive.name, sized(drive.size)))
            .unwrap_or_default(),

        Resource::Network => machine
            .links
            .get(app.link)
            .map(|link| link.id.to_string())
            .unwrap_or_default(),

        Resource::Graphics => machine
            .graphics
            .get(app.card)
            .map(|card| {
                if card.is_asleep {
                    format!("{} \u{b7} {}", card.name, words::is_asleep())
                } else {
                    card.name.to_string()
                }
            })
            .unwrap_or_default(),
    }
}

fn past_shown(app: &Tasks, resource: Resource) -> &Past {
    let machine = &app.seen.machine;

    let own = match resource {
        Resource::Graphics => app.cards.get(app.card),

        Resource::Disk => machine
            .drives
            .get(app.drive)
            .and_then(|drive| app.drives.get(&drive.id)),

        Resource::Network => machine
            .links
            .get(app.link)
            .and_then(|link| app.links.get(&link.id)),

        Resource::Processor | Resource::Memory => None,
    };

    own.unwrap_or(&app.past)
}

fn graph(app: &Tasks, resource: Resource) -> View {
    let shows_each_core = resource == Resource::Processor && app.choices.shows_each_core;
    let past = past_shown(app, resource);
    let most = app.most_of(past, resource);

    let drawn = if shows_each_core {
        each_core(app)
    } else {
        one_graph(app, resource, past, most)
    };
    let above = Element::row(vec![
        Element::Spread,
        small(resource.told(most), Tone::Faint),
    ]);
    let axis = Element::row(vec![
        fill(
            "axis-begin",
            small(words::ago(app.span.name()), Tone::Faint),
        ),
        small(words::now(), Tone::Faint),
    ]);

    if shows_each_core {
        Element::close(vec![drawn, axis])
    } else {
        Element::close(vec![above, drawn, axis])
    }
}

fn one_graph(app: &Tasks, resource: Resource, past: &Past, most: f32) -> View {
    const USERS: usize = 12;
    const LEAST_AND_MOST: (f32, f32) = (170.0, 460.0);
    const REST_OF_THE_PAGE: f32 = 400.0;

    let long = app.span.long();
    let stretch = Stretch::of(app.now(), long);
    let (least, tallest) = LEAST_AND_MOST;

    let tall = (app.height - REST_OF_THE_PAGE).clamp(least, tallest);

    let outward: Option<fn(&Moment) -> f32> = match resource {
        Resource::Disk => Some(|moment| moment.written),
        Resource::Network => Some(|moment| moment.sent),
        _ => None,
    };
    let under = outward.map(|outward| app.curve_of(past, stretch, outward));
    let curve = app.curve_of(past, stretch, |moment| {
        resource.of(moment) - outward.map_or(0.0, |outward| outward(moment))
    });

    let users: Vec<User> = app
        .using_most(resource, USERS)
        .into_iter()
        .map(|task| User {
            name: task.name.clone(),
            picture: task.picture.clone(),
            curve: app
                .pasts
                .get(&task.key)
                .map_or_else(Curve::default, |past| {
                    app.curve_of(past, stretch, |moment| resource.of(moment))
                }),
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

    large(
        SoftGraph {
            curve,
            under,
            most,
            ..SoftGraph::default()
        },
        tall,
        told,
        app.kept(Graph::Large),
    )
}

fn choices_and_legend(app: &Tasks, resource: Resource) -> Option<View> {
    let machine = &app.seen.machine;

    let (names, chosen, means): (Vec<String>, usize, fn(usize) -> Message) = match resource {
        Resource::Disk => (
            machine
                .drives
                .iter()
                .map(|drive| drive.name.to_string())
                .collect(),
            app.drive,
            Message::ShowsTheDrive,
        ),

        Resource::Network => (
            machine
                .links
                .iter()
                .map(|link| link.id.to_string())
                .collect(),
            app.link,
            Message::ShowsTheLink,
        ),

        Resource::Graphics => (
            machine
                .graphics
                .iter()
                .map(|card| card.name.to_string())
                .collect(),
            app.card,
            Message::ShowsTheCard,
        ),

        Resource::Processor | Resource::Memory => return None,
    };
    let legend = match resource {
        Resource::Disk => Some((words::reading(), words::writing())),
        Resource::Network => Some((words::received(), words::sent())),
        _ => None,
    };
    let has_choices = names.len() > 1;

    if !has_choices && legend.is_none() {
        return None;
    }

    let mut row = vec![fill(
        "which",
        if has_choices {
            one_of(names, chosen, means)
        } else {
            Element::Spread
        },
    )];

    if let Some((inward, outward)) = legend {
        row.extend([in_the_legend(inward, true), in_the_legend(outward, false)]);
    }

    Some(Element::row(row))
}

fn one_of(names: Vec<String>, chosen: usize, means: fn(usize) -> Message) -> View {
    let name = names.get(chosen).cloned().unwrap_or_default();
    let all = names
        .into_iter()
        .enumerate()
        .map(|(at, name)| {
            let sign = if at == chosen {
                Icon::Check
            } else {
                Icon::Blank
            };

            entry(sign, name, means(at))
        })
        .collect();

    Element::row(vec![drops(name, vec![all]), Element::Spread])
}

fn in_the_legend(name: &'static str, is_first: bool) -> View {
    const LONG: f32 = 16.0;

    let line = Element::Drawn(Drawn {
        wide: Some(LONG),
        tall: 2.0,
        draw: Rc::new(move |rect, on| {
            let ink = if is_first {
                on.wear.accent
            } else {
                on.wear.faint
            };

            on.fill(rect, ink, rect.height / 2.0);
        }),
    });

    Element::row(vec![line, small(name, Tone::Plain)])
}

fn what_memory_holds(app: &Tasks) -> View {
    const TALL: f32 = 28.0;
    const ROUND: f32 = 6.0;
    const BETWEEN: f32 = 2.0;
    const CACHED: f32 = 0.35;

    let memory = app.seen.machine.memory;
    let free = memory
        .total
        .saturating_sub(memory.used)
        .saturating_sub(memory.cached);
    let whole = memory.total.max(1) as f32;

    let parts = [
        (words::in_use(), memory.used),
        (words::cached(), memory.cached),
        (words::free_now(), free),
    ]
    .map(|(name, size)| (name, sized(size), size as f32 / whole));

    let said = parts
        .iter()
        .map(|(name, size, _)| format!("{name} {size}"))
        .collect::<Vec<_>>()
        .join(", ");

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let cached = vde_toolkit::widgets::mixed(wear.raised, wear.accent, CACHED);

            let grounds = [
                (wear.accent, wear.on_accent),
                (cached, wear.text),
                (wear.line, wear.text),
            ];
            let (round, between) = (on.of(ROUND), on.of(BETWEEN));
            let outer = on.clip_within(rect);
            let mut left = rect.x;

            for ((name, size, share), (ground, ink)) in parts.iter().zip(grounds) {
                let wide = (rect.width * share).round();
                let part = Rect {
                    x: left,
                    width: (wide - between).max(0.0),
                    ..rect
                };
                let within = part.inset(on.of(1.0));
                let told = Rect {
                    x: within.x + on.of(9.0),
                    width: (within.width - on.of(14.0)).max(0.0),
                    ..within
                };

                on.fill(part, ground, round);
                on.left(
                    told,
                    &format!("{name}  {size}"),
                    Ink::of(ink, ground).small(),
                );
                left += wide;
            }

            on.clip_to(outer);
        }),
    })
    .spoken(said)
}

fn each_core(app: &Tasks) -> View {
    let stretch = Stretch::of(app.now(), app.span.long());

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
            curve: app.curve_of(past, stretch, |moment| moment.processor),
            kept: app.kept(Graph::Core(at)),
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

fn facts(app: &Tasks, resource: Resource) -> Vec<(&'static str, String)> {
    let machine = &app.seen.machine;
    let flow = |amount: f64| {
        if app.seen.is_measured {
            resource.told(amount as f32)
        } else {
            String::new()
        }
    };

    let all = match resource {
        Resource::Processor => vec![
            (words::speed(), machine.clock.map(clock_told)),
            (words::temperature(), machine.warmth.map(warmth_told)),
            (
                words::processes(),
                Some(app.seen.processes().count().to_string()),
            ),
            (words::uptime(), Some(lasting(app.seen.on_for))),
        ],

        Resource::Memory => {
            let memory = machine.memory;

            vec![
                (
                    words::available(),
                    Some(sized(memory.total.saturating_sub(memory.used))),
                ),
                (
                    words::in_swap(),
                    (memory.swap > 0)
                        .then(|| words::used_of(sized(memory.swapped), sized(memory.swap))),
                ),
            ]
        }

        Resource::Graphics => machine
            .graphics
            .get(app.card)
            .map_or_else(Vec::new, |card| {
                vec![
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
                ]
            }),

        Resource::Disk => {
            let drive = machine.drives.get(app.drive);
            let Flow { inward, outward } = drive.map_or(machine.disk, |drive| drive.flow);

            vec![
                (words::reading(), Some(flow(inward))),
                (words::writing(), Some(flow(outward))),
                (
                    words::active_time(),
                    drive.map(|drive| share_told(drive.busy)),
                ),
                (
                    words::free_now(),
                    drive.and_then(|drive| drive.free).map(sized),
                ),
            ]
        }

        Resource::Network => {
            let link = machine.links.get(app.link);
            let Flow { inward, outward } = link.map_or(machine.network, |link| link.flow);

            vec![
                (words::received(), Some(flow(inward))),
                (words::sent(), Some(flow(outward))),
                (
                    words::link_speed(),
                    link.and_then(|link| link.megabits).map(speed_told),
                ),
            ]
        }
    };

    all.into_iter()
        .filter_map(|(name, told)| Some((name, told?)))
        .collect()
}

fn speed_told(megabits: u32) -> String {
    if megabits < 1000 {
        return words::megabits(megabits.to_string());
    }

    let gigabits = f64::from(megabits) / 1000.0;
    let places = usize::from(!megabits.is_multiple_of(1000));

    words::gigabits(numbers().decimal(gigabits, places))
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
                        Element::as_tall_as(16.0, small(name, Tone::Faint)),
                        Element::as_tall_as(18.0, text(told, Size::Plain, Tone::Plain, true)),
                    ],
                ),
            )
        })
        .collect();

    (!told.is_empty()).then(|| {
        Element::with_room(
            Room {
                above: 1.0,
                below: 2.0,
                ..Room::default()
            },
            in_even_rows(app, NARROWEST, told),
        )
    })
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
                            small(name, Tone::Faint),
                            small(share_told(*busy), Tone::Plain),
                            Element::Spread,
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
    const SHOWN: usize = 5;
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
                    180.0,
                    rail(used / whole),
                ));
            }

            row.push(fixed(
                format!("most-number:{:?}", task.key),
                app.grown_by_the_text(84.0),
                Element::row(vec![Element::Spread, Element::text(resource.told(used))]),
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

    vec![Element::close(vec![
        Element::gap(1.0),
        inset(Element::label(words::using_the_most_now())),
        Element::stacked(rows),
    ])]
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
