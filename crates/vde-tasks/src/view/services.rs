use vde_load::Belongs;
use vde_toolkit::{
    Area, Choice, Element, Setting, Tone, Way,
    widgets::{Icon, Size},
};
use vde_words::sized;

use super::{has_room, warning};
use crate::{
    app::{Message, Tasks},
    naming::at_the_microsecond,
    parts::{View, button, card, entry, fill, fixed, icon, more, small, text, title, wrapping},
    services::{Anothers, Order, Service, Shown, Standing, Whose, named_by_its_unit},
    words,
};

pub fn view(app: &Tasks) -> View {
    let Shown::Of(whose) = app.shown_services else {
        return of_others(app);
    };
    let services = app.services_of(whose);
    let (about, is_missing) = match whose {
        Whose::Yours => (words::services_about(), app.has_no_services),
        Whose::TheSystems => (words::system_services_about(), app.has_no_system_services),
    };
    let mut all = Vec::new();

    all.extend(
        services
            .iter()
            .filter(|service| service.standing == Standing::HasFailed)
            .map(|service| has_failed(app, service)),
    );

    if is_missing && services.is_empty() {
        all.push(wrapping(words::no_services(), Tone::Faint));
    }

    if !services.is_empty() {
        all.push(card(
            format!("services-card:{whose:?}"),
            services.iter().map(|service| row(app, service)).collect(),
        ));
    }

    with_the_head(app, about, all)
}

fn with_the_head(app: &Tasks, about: &str, below: Vec<View>) -> View {
    let (place, key) = match app.shown_services {
        Shown::Of(Whose::Yours) => (0, "yours"),
        Shown::Of(Whose::TheSystems) => (1, "the system's"),
        Shown::OfOthers => (2, "others"),
    };

    Element::column(vec![
        head(app),
        Element::tab_of(
            "whose services",
            (place, key),
            Element::column([vec![wrapping(about, Tone::Faint)], below].concat()),
        ),
    ])
}

fn head(app: &Tasks) -> View {
    const ROOM_FOR_WHAT_THEY_ARE: f32 = 520.0;

    if has_room(app, ROOM_FOR_WHAT_THEY_ARE) {
        Element::row(vec![fill("title", title(words::services())), whose(app)])
    } else {
        Element::close(vec![
            title(words::services()),
            Element::row(vec![whose(app), Element::Spread]),
        ])
    }
}

fn whose(app: &Tasks) -> View {
    const OF_ONE: f32 = 90.0;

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

    Element::at_most(wide, Element::Segmented(choices, chosen))
}

fn of_others(app: &Tasks) -> View {
    let all = app.services_of_others();
    let shown = if all.is_empty() {
        wrapping(words::no_services_of_others(), Tone::Faint)
    } else {
        card(
            "services-card:others",
            all.iter()
                .map(|service| row_of_others(app, service))
                .collect(),
        )
    };

    with_the_head(app, words::services_of_others_about(), vec![shown])
}

fn row_of_others(app: &Tasks, service: &Anothers) -> View {
    let Anothers {
        person,
        unit,
        is_running,
        memory,
    } = service;
    let key = format!("{person}:{unit}");
    let name = named_by_its_unit(unit);

    let order = |order| Message::OrdersAnothers(*person, unit.clone(), order);
    let tone = if *is_running {
        Tone::Plain
    } else {
        Tone::Faint
    };

    let mut all = vec![
        icon(Icon::Settings, 18.0, tone),
        fill(
            format!("service-told:{key}"),
            Element::Several(
                Way::Flush,
                vec![
                    text(name, Size::Plain, Tone::Plain, false),
                    small(app.seen.called(*person), Tone::Faint),
                ],
            ),
        ),
    ];

    if *memory > 0 {
        all.push(small(sized(*memory), Tone::Faint));
    }

    if service.can_be_turned() {
        all.push(icon(Icon::Lock, 14.0, Tone::Faint));
        all.push(switch(
            &key,
            *is_running,
            order(if *is_running {
                Order::Stop
            } else {
                Order::Start
            }),
        ));

        if *is_running {
            let restarts = entry(Icon::Lock, words::restart(), order(Order::Restart));

            all.push(more(words::more(), vec![vec![restarts]]));
        }
    }

    one_row(&key, all)
}

fn switch(key: &str, is_on: bool, turned: Message) -> View {
    fixed(
        format!("service-switch:{key}"),
        48.0,
        Element::Setting {
            name: String::new(),
            about: String::new(),
            control: Setting::Switch { is_on, turned },
            before: None,
        },
    )
}

fn one_row(key: &str, all: Vec<View>) -> View {
    Area {
        around: (14.0, 4.0),
        least: 48.0,
        ..Area::of(format!("service:{key}"), Element::row(all))
    }
    .into()
}

fn has_failed(app: &Tasks, service: &Service) -> View {
    let order = Message::Orders(service.whose, service.unit.clone(), Order::Start);
    let sign = (service.whose == Whose::TheSystems).then_some(Icon::Lock);

    warning(
        app,
        &format!("failed:{}", service.unit),
        words::has_stopped(service.name.clone()),
        service.short().to_owned(),
        vec![
            button(
                None,
                words::show_log(),
                Some(Message::ShowsTheLog(service.whose, service.unit.clone())),
            ),
            button(sign, words::start(), Some(order)),
        ],
    )
}

fn row(app: &Tasks, service: &Service) -> View {
    const ROOM_FOR_HOW_IT_BEGINS: f32 = 420.0;
    const ROOM_FOR_THE_MEMORY: f32 = 460.0;
    const ROOM_FOR_SINCE_WHEN: f32 = 560.0;

    let is_running = service.standing == Standing::Runs;
    let is_the_systems = service.whose == Whose::TheSystems;
    let since = service
        .since
        .filter(|_| has_room(app, ROOM_FOR_SINCE_WHEN))
        .and_then(|since| at_the_microsecond(since, &app.dates))
        .map(words::since);
    let (begins_told, begins_choice) = if is_the_systems {
        (
            words::starts_with_the_computer(),
            words::start_with_the_computer(),
        )
    } else {
        (
            words::starts_with_the_session(),
            words::start_with_the_session(),
        )
    };
    let awaited = app.turning(service.whose, &service.unit);
    let begins = (service.begins_with_the_session == Some(true)
        && has_room(app, ROOM_FOR_HOW_IT_BEGINS))
    .then(|| begins_told.to_owned());

    let working = awaited.word().map(str::to_owned);
    let about: Vec<String> = [Some(service.short().to_owned()), working, begins, since]
        .into_iter()
        .flatten()
        .collect();
    let memory: u64 = app
        .seen
        .processes()
        .filter(|process| match &*process.belongs {
            Belongs::Service(unit) => {
                !is_the_systems && *unit == service.unit && !app.is_of_another(process)
            }

            Belongs::System(unit) => is_the_systems && *unit == service.unit,
            _ => false,
        })
        .map(|process| process.memory)
        .sum();

    let order = |order| Message::Orders(service.whose, service.unit.clone(), order);
    let marked = |sign| if is_the_systems { Icon::Lock } else { sign };
    let mut acts = Vec::new();

    if is_running && service.can_be_turned() {
        acts.push(entry(
            marked(Icon::Restart),
            words::restart(),
            order(Order::Restart),
        ));
    }

    acts.extend(
        service
            .begins_with_the_session
            .filter(|_| !is_the_systems || service.can_be_turned())
            .map(|begins| {
                let ticked = if begins { Icon::Check } else { Icon::Blank };

                entry(
                    marked(ticked),
                    begins_choice,
                    order(Order::BeginWithTheSession(!begins)),
                )
            }),
    );
    acts.push(entry(
        Icon::Page,
        words::show_log(),
        Message::ShowsTheLog(service.whose, service.unit.clone()),
    ));

    let mut all = vec![
        icon(
            Icon::Settings,
            18.0,
            if is_running { Tone::Plain } else { Tone::Faint },
        ),
        fill(
            format!("service-told:{}", service.unit),
            Element::Several(
                Way::Flush,
                vec![
                    text(&service.name, Size::Plain, Tone::Plain, false),
                    small(about.join(" \u{b7} "), Tone::Faint),
                ],
            ),
        ),
    ];

    if memory > 0 && has_room(app, ROOM_FOR_THE_MEMORY) {
        all.push(small(sized(memory), Tone::Faint));
    }

    if service.can_be_turned() {
        if is_the_systems {
            all.push(icon(Icon::Lock, 14.0, Tone::Faint));
        }

        all.push(fixed(
            format!("service-switch:{}", service.unit),
            if awaited.is_working() { 72.0 } else { 48.0 },
            Element::Setting {
                name: String::new(),
                about: String::new(),
                control: awaited.switch(is_running, |starts| {
                    order(if starts { Order::Start } else { Order::Stop })
                }),
                before: None,
            },
        ));
    }

    all.push(more(words::more(), vec![acts]));
    one_row(&service.unit, all)
}
