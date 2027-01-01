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
    services::{Order, Service, Standing, Whose},
    words,
};

pub fn view(app: &Tasks) -> View {
    const ROOM_FOR_WHAT_THEY_ARE: f32 = 520.0;

    let services = app.services_of(app.whose);
    let (about, is_missing) = match app.whose {
        Whose::Yours => (words::services_about(), app.has_no_services),
        Whose::TheSystems => (words::system_services_about(), app.has_no_system_services),
    };
    let name = if has_room(app, ROOM_FOR_WHAT_THEY_ARE) {
        Element::row(vec![fill("title", title(words::services())), whose(app)])
    } else {
        Element::close(vec![
            title(words::services()),
            Element::row(vec![whose(app), Element::Spread]),
        ])
    };

    let mut all = vec![Element::close(vec![name, wrapping(about, Tone::Faint)])];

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
            format!("services-card:{:?}", app.whose),
            services.iter().map(|service| row(app, service)).collect(),
        ));
    }

    Element::column(all)
}

fn whose(app: &Tasks) -> View {
    const ALL: [Whose; 2] = [Whose::Yours, Whose::TheSystems];

    let choices = ALL
        .map(|whose| Choice {
            text: match whose {
                Whose::Yours => words::your_services(),
                Whose::TheSystems => words::system_services(),
            }
            .to_owned(),
            tone: Tone::Plain,
            means: Message::ShowsTheServices(whose),
        })
        .into();

    fixed(
        "whose",
        app.grown_by_the_text(180.0),
        Element::Segmented(choices, ALL.iter().position(|whose| *whose == app.whose)),
    )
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
    let begins = (service.begins_with_the_session == Some(true)
        && has_room(app, ROOM_FOR_HOW_IT_BEGINS))
    .then(|| begins_told.to_owned());

    let about: Vec<String> = [Some(service.short().to_owned()), begins, since]
        .into_iter()
        .flatten()
        .collect();
    let memory: u64 = app
        .seen
        .processes()
        .filter(|process| match &*process.belongs {
            Belongs::Service(unit) => !is_the_systems && *unit == service.unit,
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
                before: None,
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
