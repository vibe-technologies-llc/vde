use vde_load::Belongs;
use vde_toolkit::{
    Area, Element, Setting, Tone, Way,
    widgets::{Icon, Size},
};
use vde_words::sized;

use super::{has_room, warning};
use crate::{
    app::{Message, Tasks},
    naming::at_the_microsecond,
    parts::{View, button, card, entry, fill, fixed, icon, more, small, text, title, wrapping},
    services::{Order, Service, Standing},
    words,
};

pub fn view(app: &Tasks) -> View {
    const ROOM_FOR_WHAT_THEY_ARE: f32 = 520.0;

    let head = if has_room(app, ROOM_FOR_WHAT_THEY_ARE) {
        Element::row(vec![
            fill("title", title(words::services())),
            small(words::services_about(), Tone::Faint),
        ])
    } else {
        Element::Several(
            Way::Flush,
            vec![
                title(words::services()),
                wrapping(words::services_about(), Tone::Faint),
            ],
        )
    };
    let mut all = vec![head];

    all.extend(
        app.services
            .iter()
            .filter(|service| service.standing == Standing::HasFailed)
            .map(|service| has_failed(app, service)),
    );

    if app.has_no_services && app.services.is_empty() {
        all.push(small(words::no_services(), Tone::Faint));
    }

    if !app.services.is_empty() {
        all.push(card(
            "services-card",
            app.services
                .iter()
                .map(|service| row(app, service))
                .collect(),
        ));
    }

    Element::column(all)
}

fn has_failed(app: &Tasks, service: &Service) -> View {
    warning(
        app,
        &format!("failed:{}", service.unit),
        words::has_stopped(service.name.clone()),
        service.short().to_owned(),
        vec![
            button(
                None,
                words::show_log(),
                Some(Message::ShowsTheLog(service.unit.clone())),
            ),
            button(
                None,
                words::start(),
                Some(Message::Orders(service.unit.clone(), Order::Start)),
            ),
        ],
    )
}

fn row(app: &Tasks, service: &Service) -> View {
    const ROOM_FOR_HOW_IT_BEGINS: f32 = 420.0;
    const ROOM_FOR_THE_MEMORY: f32 = 460.0;
    const ROOM_FOR_SINCE_WHEN: f32 = 560.0;

    let is_running = service.standing == Standing::Runs;
    let since = service
        .since
        .filter(|_| has_room(app, ROOM_FOR_SINCE_WHEN))
        .and_then(|since| at_the_microsecond(since, &app.dates))
        .map(words::since);
    let begins = (service.begins_with_the_session == Some(true)
        && has_room(app, ROOM_FOR_HOW_IT_BEGINS))
    .then(|| words::starts_with_the_session().to_owned());

    let about: Vec<String> = [Some(service.short().to_owned()), begins, since]
        .into_iter()
        .flatten()
        .collect();
    let memory: u64 = app
        .seen
        .processes()
        .filter(
            |process| matches!(&*process.belongs, Belongs::Service(unit) if *unit == service.unit),
        )
        .map(|process| process.memory)
        .sum();

    let order = |order| Message::Orders(service.unit.clone(), order);
    let mut acts = Vec::new();

    if is_running && service.can_be_turned() {
        acts.push(entry(
            Icon::Restart,
            words::restart(),
            order(Order::Restart),
        ));
    }

    acts.extend(service.begins_with_the_session.map(|begins| {
        entry(
            if begins { Icon::Check } else { Icon::Blank },
            words::start_with_the_session(),
            order(Order::BeginWithTheSession(!begins)),
        )
    }));
    acts.push(entry(
        Icon::Page,
        words::show_log(),
        Message::ShowsTheLog(service.unit.clone()),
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
        all.push(fixed(
            format!("service-switch:{}", service.unit),
            48.0,
            Element::Setting {
                name: String::new(),
                about: String::new(),
                control: Setting::Switch {
                    is_on: is_running,
                    turned: order(if is_running {
                        Order::Stop
                    } else {
                        Order::Start
                    }),
                },
                undo: None,
            },
        ));
    }

    all.push(more(words::more(), vec![acts]));

    Area {
        around: (14.0, 4.0),
        least: 48.0,
        ..Area::of(format!("service:{}", service.unit), Element::row(all))
    }
    .into()
}
