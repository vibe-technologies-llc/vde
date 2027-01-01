use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Ground, Menus, Tone, Way, Wide,
    widgets::{Icon, Size},
};
use vde_words::common;

use super::{is_folded, sidebar_wide};
use crate::{
    acting::Deed,
    app::{Message, Page, Sort, Tasks, is_paused, victim_of_a_task},
    naming::Resource,
    parts::{View, drops, entry, fill, icon, line, picture_of, sign_drops, small, text},
    roster::Task,
    words,
};

const FACE: f32 = 18.0;

pub fn view(app: &Tasks) -> View {
    let is_folded = is_folded(app);
    let mut list = vec![this_computer(app), heading_of_the_programs(app)];

    list.extend(app.in_front().map(|task| program(app, task)));

    let mut behind = app.in_the_background().peekable();

    if behind.peek().is_some() {
        list.push(if is_folded {
            line()
        } else {
            heading(
                "in-the-background",
                vec![Element::label(words::in_the_background())],
            )
        });
        list.extend(behind.map(|task| program(app, task)));
    }

    let stopped = app.stopped();
    let services_page = match &app.page {
        Page::Log(..) => app.page.clone(),
        _ => Page::Services,
    };

    let services = place(
        app,
        ("services", Icon::Settings, words::services()),
        services_page,
        (stopped > 0).then(|| (words::stopped_count(stopped as u64), Tone::Warning)),
    );
    let processes = place(
        app,
        ("all-processes", Icon::List, words::all_processes()),
        Page::Processes,
        (!app.seen.tasks.is_empty())
            .then(|| (app.seen.processes().count().to_string(), Tone::Faint)),
    );

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(sidebar_wide(app)),
        around: (8.0, 8.0),
        ..Area::of(
            "sidebar-ground",
            Element::with_one_mark(
                "places",
                Element::stacked(vec![
                    Element::scrolled("sidebar", Element::Several(Way::Flush, list)),
                    Element::gap(6.0),
                    line(),
                    Element::gap(6.0),
                    services,
                    processes,
                ]),
            ),
        )
    }
    .into()
}

fn this_computer(app: &Tasks) -> View {
    let is_chosen = app.page == Page::Machine;
    let (tone, quiet) = tones(is_chosen);
    let numbers = app.seen.numbers();
    let told: Vec<String> = [Resource::Processor, Resource::Memory, Resource::Disk]
        .into_iter()
        .map(|resource| resource.told(resource.of(&numbers)))
        .collect();
    let told = told.join(" \u{b7} ");
    let is_folded = is_folded(app);
    let sign = icon(Icon::Screen, 18.0, tone);

    let inner = if is_folded {
        Element::middle(sign)
    } else {
        let mut lines = vec![text(words::this_computer(), Size::Plain, tone, true)];

        if app.seen.is_measured {
            lines.push(small(&told, quiet));
        }

        Element::row(vec![
            sign,
            fill("this-computer-told", Element::Several(Way::Flush, lines)),
        ])
    };
    let hint = app.seen.is_measured.then_some(told);

    Area {
        around: (around_a_place(is_folded), 4.0),
        least: if is_folded { 36.0 } else { 46.0 },
        is_chosen,
        means: Some(Message::Goes(Page::Machine)),
        told: is_folded.then(|| said(words::this_computer(), hint)),
        ..Area::of("this-computer", inner)
    }
    .into()
}

fn heading_of_the_programs(app: &Tasks) -> View {
    let by = match app.sort {
        Sort::By => app.resource.name(),
        Sort::Named => common::name(),
    };
    let ticked = |is_chosen| if is_chosen { Icon::Check } else { Icon::Blank };
    let mut resources: Vec<_> = [
        Resource::Processor,
        Resource::Memory,
        Resource::Graphics,
        Resource::Disk,
        Resource::Network,
    ]
    .into_iter()
    .filter(|resource| *resource != Resource::Network || app.traffic.is_shown())
    .map(|resource| {
        let is_chosen = app.sort == Sort::By && app.resource == resource;

        entry(
            ticked(is_chosen),
            resource.name(),
            Message::SortsBy(resource),
        )
    })
    .collect();

    resources.push(entry(
        ticked(app.sort == Sort::Named),
        common::name(),
        Message::SortsByName,
    ));

    if is_folded(app) {
        let order =
            sign_drops(Icon::Down, vec![resources]).told(format!("{} {by}", words::sorted_by()));

        return Element::stacked(vec![line(), Element::middle(order)]);
    }

    heading(
        "programs",
        vec![
            fill("programs-name", Element::label(words::programs())),
            drops(by, vec![resources]).told(words::sorted_by()),
        ],
    )
}

fn heading(key: &str, all: Vec<View>) -> View {
    Area {
        around: (12.0, 0.0),
        least: 30.0,
        ..Area::of(format!("heading:{key}"), Element::row(all))
    }
    .into()
}

fn program(app: &Tasks, task: &Task) -> View {
    let is_chosen = app.page == Page::Task(task.key.clone());
    let (tone, quiet) = tones(is_chosen);
    let is_folded = is_folded(app);
    let is_hung = task.is_hung();
    let number = app.resource.told_if_any(app.resource.of(&task.numbers));
    let number = Some(number).filter(|number| app.seen.is_measured && !number.is_empty());

    let inner = if is_folded {
        Element::middle(if is_hung {
            icon(Icon::Warning, 18.0, Tone::Warning)
        } else {
            picture_of(task, FACE)
        })
    } else {
        let mut lines = vec![text(&task.name, Size::Plain, tone, false)];

        if is_hung {
            lines.push(small(words::does_not_answer(), Tone::Warning));
        }

        let mut row = vec![
            picture_of(task, FACE),
            fill(
                format!("name:{:?}", task.key),
                Element::Several(Way::Flush, lines),
            ),
        ];

        if is_hung {
            row.push(icon(Icon::Warning, 16.0, Tone::Warning));
        } else {
            row.extend(number.clone().map(|number| small(number, quiet)));
        }

        Element::row(row)
    };
    let hint = if is_hung {
        Some(words::does_not_answer().to_owned())
    } else {
        number
    };

    Area {
        around: (around_a_place(is_folded), 2.0),
        least: if is_hung && !is_folded { 46.0 } else { 34.0 },
        is_chosen,
        means: Some(Message::Goes(Page::Task(task.key.clone()))),
        menu: Some(menu_of(app, task)),
        told: is_folded.then(|| said(&task.name, hint)),
        ..Area::of(format!("task:{:?}", task.key), inner)
    }
    .into()
}

fn menu_of(app: &Tasks, task: &Task) -> Menus<Message> {
    let (key, name) = (task.key.clone(), task.name.clone());
    let is_paused = !task.processes.is_empty() && task.processes.iter().all(is_paused);
    let victim = task
        .can_be_ended()
        .then(|| victim_of_a_task(task, app.seen.person));

    Rc::new(move || {
        let goes = entry(
            Icon::Arrow,
            words::go_to(name.clone()),
            Message::Goes(Page::Task(key.clone())),
        );
        let (sign, told, deed) = if is_paused {
            (Icon::Play, words::go_on(), Deed::GoesOn)
        } else {
            (Icon::Pause, words::pause(), Deed::Pauses)
        };

        let acts = victim.clone().map(|victim| {
            vec![
                entry(sign, told, Message::DoesToAll(key.clone(), deed)),
                entry(Icon::Close, common::close(), Message::Closes(key.clone())),
                entry(Icon::Prohibited, words::end(), Message::AsksToEnd(victim)),
            ]
        });

        [vec![goes]].into_iter().chain(acts).collect()
    })
}

fn place(
    app: &Tasks,
    (key, sign, name): (&str, Icon, &str),
    page: Page,
    end: Option<(String, Tone)>,
) -> View {
    let is_chosen = app.page == page;
    let (tone, _) = tones(is_chosen);
    let is_folded = is_folded(app);

    let inner = if is_folded {
        let tone = match &end {
            Some((_, Tone::Warning)) => Tone::Warning,
            _ if is_chosen => tone,
            _ => Tone::Faint,
        };

        Element::middle(icon(sign, 18.0, tone))
    } else {
        let mut row = vec![
            icon(sign, 18.0, if is_chosen { tone } else { Tone::Faint }),
            fill(format!("{key}:name"), text(name, Size::Plain, tone, false)),
        ];

        row.extend(end.clone().map(|(told, tone)| small(told, tone)));
        Element::row(row)
    };

    Area {
        around: (around_a_place(is_folded), 2.0),
        least: 34.0,
        is_chosen,
        means: Some(Message::Goes(page)),
        told: is_folded.then(|| said(name, end.map(|(told, _)| told))),
        ..Area::of(key, inner)
    }
    .into()
}

const fn around_a_place(is_folded: bool) -> f32 {
    if is_folded { 10.0 } else { 12.0 }
}

fn said(name: &str, more: Option<String>) -> String {
    match more {
        Some(more) => format!("{name} \u{b7} {more}"),
        None => name.to_owned(),
    }
}

const fn tones(is_chosen: bool) -> (Tone, Tone) {
    if is_chosen {
        (Tone::Accent, Tone::Accent)
    } else {
        (Tone::Plain, Tone::Faint)
    }
}
