use std::{collections::HashMap, rc::Rc};

use vde_load::Belongs;
use vde_toolkit::{
    Area, Choice, Element, Setting, Tone,
    page_head::{PageHead, parting},
    widgets::{Icon, Size},
};
use vde_words::{common, sized};

use super::{
    AROUND, act, has_room, nothing_found, paged, parted_from, runs_a_new_task, said_alone,
};
use crate::{
    app::{Message, Served, Tasks},
    menus::{Groups, offered},
    naming::at_the_microsecond,
    parts::{View, at_the_end, entry, fill, fixed, icon, small, text},
    services::{Anothers, Order, Service, Shown, Standing, Whose, named_by_its_unit},
    words,
};

const SWITCH: f32 = 48.0;
const ROOM_FOR_THE_STATUS: f32 = 420.0;
const ROOM_FOR_THE_MEMORY: f32 = 520.0;

struct Row {
    served: Served,
    name: String,
    about: String,
    status: (String, Tone),
    since: Option<String>,
    memory: u64,
    begins: Option<bool>,
    is_running: bool,
    can_be_turned: bool,
    needs_the_password: bool,
}

pub fn view(app: &Tasks) -> View {
    let all = match app.shown_services {
        Shown::Of(whose) => of(app, whose),
        Shown::OfOthers => of_others(app),
    };
    let sought = app.sought.trim().to_lowercase();

    let shown: Vec<&Row> = all
        .iter()
        .filter(|row| {
            row.name.to_lowercase().contains(&sought) || row.about.to_lowercase().contains(&sought)
        })
        .collect();

    let chosen = all
        .iter()
        .find(|row| app.service.as_ref() == Some(&row.served));
    let head = PageHead::of(words::services(), commands(app, chosen));

    let (place, key) = match app.shown_services {
        Shown::Of(Whose::Yours) => (0, "yours"),
        Shown::Of(Whose::TheSystems) => (1, "the system's"),
        Shown::OfOthers => (2, "others"),
    };
    let is_missing = match app.shown_services {
        Shown::Of(Whose::Yours) => app.has_no_services,
        Shown::Of(Whose::TheSystems) => app.has_no_system_services,
        Shown::OfOthers => false,
    };

    let listed = if !shown.is_empty() {
        Element::stacked(
            parted_from(heads(app))
                .into_iter()
                .chain([Element::scrolled(
                    format!("services:{key}"),
                    Element::around(
                        8.0,
                        4.0,
                        Element::stacked(shown.iter().map(|row| self::row(app, row)).collect()),
                    ),
                )])
                .collect(),
        )
    } else if !sought.is_empty() {
        nothing_found()
    } else if is_missing {
        said_alone(words::no_services())
    } else if app.shown_services == Shown::OfOthers {
        said_alone(words::no_services_of_others())
    } else {
        said_alone("")
    };

    paged(
        app,
        head,
        vec![
            Element::around(AROUND, 0.0, whose(app)),
            Element::gap(4.0),
            Element::tab_of("whose services", (place, key), listed),
        ],
    )
}

fn whose(app: &Tasks) -> View {
    const OF_ONE: f32 = 130.0;

    let mut all = vec![Shown::Of(Whose::Yours), Shown::Of(Whose::TheSystems)];
    let has_others = app.shown_services == Shown::OfOthers || !app.services_of_others().is_empty();

    all.extend(has_others.then_some(Shown::OfOthers));

    let chosen = all.iter().position(|shown| *shown == app.shown_services);
    let wide = app.grown_by_the_text(OF_ONE * all.len() as f32);
    let choices = all
        .into_iter()
        .map(|shown| Choice {
            text: match shown {
                Shown::Of(Whose::Yours) => words::your_services(),
                Shown::Of(Whose::TheSystems) => words::system_services(),
                Shown::OfOthers => words::services_of_others(),
            }
            .to_owned(),
            tone: Tone::Plain,
            means: Message::ShowsTheServices(shown),
        })
        .collect();

    Element::row(vec![
        Element::at_most(wide, Element::Segmented(choices, chosen)),
        Element::Spread,
    ])
}

fn of(app: &Tasks, whose: Whose) -> Vec<Row> {
    let mut memory: HashMap<&str, u64> = HashMap::new();

    for process in app.seen.processes() {
        let unit = match (&*process.belongs, whose) {
            (Belongs::Service(unit), Whose::Yours) if !app.is_of_another(process) => unit,
            (Belongs::System(unit), Whose::TheSystems) => unit,
            _ => continue,
        };

        *memory.entry(unit).or_default() += process.memory;
    }

    app.services_of(whose)
        .iter()
        .map(|service| Row {
            served: Served::By(whose, service.unit.clone()),
            name: service.name.clone(),
            about: service.short().to_owned(),
            status: status_of(app, service),
            since: service
                .since
                .and_then(|since| at_the_microsecond(since, &app.dates))
                .map(words::since),
            memory: memory
                .get(service.unit.as_str())
                .copied()
                .unwrap_or_default(),
            begins: service.begins_with_the_session,
            is_running: service.standing == Standing::Runs,
            can_be_turned: service.can_be_turned(),
            needs_the_password: whose == Whose::TheSystems,
        })
        .collect()
}

fn status_of(app: &Tasks, service: &Service) -> (String, Tone) {
    let awaited = app.turning(service.whose, &service.unit);

    if let Some(working) = awaited.word() {
        return (working.to_owned(), Tone::Faint);
    }

    let (told, tone) = match service.standing {
        Standing::HasFailed => (words::status_failed(), Tone::Warning),
        Standing::Runs => (words::status_running(), Tone::Plain),
        Standing::Rests => (words::status_stopped(), Tone::Faint),
    };

    (told.to_owned(), tone)
}

fn of_others(app: &Tasks) -> Vec<Row> {
    app.services_of_others()
        .into_iter()
        .map(|service| {
            let can_be_turned = service.can_be_turned();
            let Anothers {
                person,
                unit,
                is_running,
                memory,
            } = service;
            let (status, tone) = if is_running {
                (words::status_running(), Tone::Plain)
            } else {
                (words::status_stopped(), Tone::Faint)
            };

            Row {
                name: named_by_its_unit(&unit).to_owned(),
                about: app.seen.called(person),
                status: (status.to_owned(), tone),
                since: None,
                memory,
                begins: None,
                is_running,
                can_be_turned,
                needs_the_password: true,
                served: Served::To(person, unit),
            }
        })
        .collect()
}

fn ordered(served: &Served, order: Order) -> Message {
    match served {
        Served::By(whose, unit) => Message::Orders(*whose, unit.clone(), order),
        Served::To(person, unit) => Message::OrdersAnothers(*person, unit.clone(), order),
    }
}

fn log_of(served: &Served) -> Option<Message> {
    match served {
        Served::By(whose, unit) => Some(Message::ShowsTheLog(*whose, unit.clone())),
        Served::To(..) => None,
    }
}

fn commands(app: &Tasks, chosen: Option<&Row>) -> Vec<View> {
    let turned = chosen.filter(|row| row.can_be_turned);
    let is_running = chosen.is_some_and(|row| row.is_running);
    let locked = |sign| match chosen {
        Some(row) if row.needs_the_password => Icon::Lock,
        _ => sign,
    };
    let (sign, name, order) = if is_running {
        (Icon::Pause, words::stop(), Order::Stop)
    } else {
        (Icon::Play, words::start(), Order::Start)
    };

    let orders = |order| turned.map(|row| ordered(&row.served, order));

    vec![
        runs_a_new_task(app),
        parting(),
        act(
            app,
            ("turn-service", locked(sign), name),
            orders(order),
            Tone::Plain,
        ),
        act(
            app,
            ("restart-service", locked(Icon::Restart), words::restart()),
            orders(Order::Restart).filter(|_| is_running),
            Tone::Plain,
        ),
        act(
            app,
            ("log-of-service", Icon::Page, words::show_log()),
            chosen.and_then(|row| log_of(&row.served)),
            Tone::Plain,
        ),
    ]
}

fn menu_of(row: &Row, begins_told: &str) -> Groups {
    let locked = |sign| {
        if row.needs_the_password {
            Icon::Lock
        } else {
            sign
        }
    };
    let mut first = Vec::new();

    if row.can_be_turned {
        let (sign, name, order) = if row.is_running {
            (Icon::Pause, words::stop(), Order::Stop)
        } else {
            (Icon::Play, words::start(), Order::Start)
        };

        first.push(entry(locked(sign), name, ordered(&row.served, order)));

        if row.is_running {
            first.push(entry(
                locked(Icon::Restart),
                words::restart(),
                ordered(&row.served, Order::Restart),
            ));
        }
    }

    if let Some(begins) = can_begin(row) {
        let ticked = if begins { Icon::Check } else { Icon::Blank };

        first.push(entry(
            locked(ticked),
            begins_told,
            ordered(&row.served, Order::BeginWithTheSession(!begins)),
        ));
    }

    let log = log_of(&row.served).map(|shows| entry(Icon::Page, words::show_log(), shows));

    [first, log.into_iter().collect()]
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
}

fn can_begin(row: &Row) -> Option<bool> {
    row.begins
        .filter(|_| !row.needs_the_password || row.can_be_turned)
}

fn begins_told(app: &Tasks) -> &'static str {
    match app.shown_services {
        Shown::Of(Whose::TheSystems) => words::start_with_the_computer(),
        _ => words::start_with_the_session(),
    }
}

fn parts(app: &Tasks, key: &str, name: View, [status, memory, end]: [View; 3]) -> View {
    let mut row = vec![fill(format!("service-name:{key}"), name)];

    if has_room(app, ROOM_FOR_THE_STATUS) {
        row.push(fixed(
            format!("service-status:{key}"),
            app.grown_by_the_text(166.0),
            status,
        ));
    }

    if has_room(app, ROOM_FOR_THE_MEMORY) {
        row.push(fixed(
            format!("service-memory:{key}"),
            app.grown_by_the_text(86.0),
            memory,
        ));
    }

    row.push(fixed(
        format!("service-begins:{key}"),
        app.grown_by_the_text(114.0),
        end,
    ));
    Element::row(row)
}

fn heads(app: &Tasks) -> View {
    const TALL: f32 = 34.0;

    let head = |name: &str| small(name, Tone::Faint);
    let last = |name: &str| at_the_end(vec![small(name, Tone::Faint)]);
    let begins = if app.shown_services == Shown::OfOthers {
        ""
    } else {
        begins_told(app)
    };

    Area {
        around: (AROUND + 3.0, 0.0),
        least: TALL,
        ..Area::of(
            "service-heads",
            parts(
                app,
                "",
                head(common::name()),
                [head(words::status()), last(words::memory()), last(begins)],
            ),
        )
    }
    .into()
}

fn row(app: &Tasks, row: &Row) -> View {
    let key = format!("{:?}", row.served);
    let is_chosen = app.service.as_ref() == Some(&row.served);
    let tone = if is_chosen { Tone::Accent } else { Tone::Plain };
    let (status, status_tone) = row.status.clone();

    let name = Element::row(vec![
        text(&row.name, Size::Plain, tone, false),
        fill(
            format!("service-about:{key}"),
            small(&row.about, Tone::Faint),
        ),
    ]);
    let status = if status_tone == Tone::Warning {
        Element::row(vec![
            icon(Icon::Warning, 14.0, status_tone),
            fill(format!("service-failed:{key}"), small(status, status_tone)),
        ])
    } else {
        text(status, Size::Plain, status_tone, false)
    };
    let memory = at_the_end(
        (row.memory > 0)
            .then(|| Element::text(sized(row.memory)))
            .into_iter()
            .collect(),
    );
    let switch = can_begin(row).map_or(Element::Spread, |begins| {
        let turned = ordered(&row.served, Order::BeginWithTheSession(!begins));

        Element::row(vec![
            Element::Spread,
            fixed(
                format!("service-switch:{key}"),
                SWITCH,
                Element::as_tall_as(
                    28.0,
                    Element::Setting {
                        name: String::new(),
                        about: String::new(),
                        control: Setting::Switch {
                            is_on: begins,
                            turned,
                        },
                        before: None,
                    },
                ),
            ),
        ])
    });

    let menu = offered(menu_of(row, begins_told(app)));
    let served = row.served.clone();

    Area {
        around: (AROUND - 5.0, 2.0),
        least: 32.0,
        is_chosen,
        means: Some(Message::ChoosesAService(served)),
        menu: Some(Rc::clone(&menu)),
        told: row.since.clone(),
        ..Area::of(
            format!("service:{key}"),
            parts(app, &key, name, [status, memory, switch]),
        )
    }
    .into()
}
