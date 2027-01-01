use vde_toolkit::{
    Area, Element, Ground, Tone, Way,
    widgets::{Icon, Size},
};
use vde_words::common;

use super::{has_room, in_even_rows, processes, warning};
use crate::{
    acting::Victim,
    app::{Message, Tasks, victim_of_a_task},
    graph::{Curve, most_of, small as small_graph},
    listing::listed,
    naming::{Resource, began_at, both_ways_told},
    parts::{
        View, at_the_end, button, card, dangerous, dangerous_with_the_password, fill, picture_of,
        small, text, title, wrapping,
    },
    roster::{Key, Pane, Task},
    words,
};

pub fn view(app: &Tasks, task: &Task) -> View {
    let mut all = vec![head(app, task)];

    if task.is_hung() && !app.is_waited_for(&task.key) {
        all.push(warning(
            app,
            "hung",
            words::hung_title(task.name.clone()),
            words::hung_body().to_owned(),
            vec![
                button(None, words::wait(), Some(Message::Waits(task.key.clone()))),
                end_button(app, task, "end-it", words::end_it(), Message::Ends),
            ],
        ));
    }

    all.push(tiles(app, task));

    if !task.panes.is_empty() {
        all.push(Element::close(vec![
            Element::label(words::windows()),
            card(
                "windows",
                task.panes
                    .iter()
                    .map(|pane| window(app, task, pane))
                    .collect(),
            ),
        ]));
    }

    if !task.processes.is_empty() {
        all.push(table(app, task));
    }

    Element::column(all)
}

fn end_button(
    app: &Tasks,
    task: &Task,
    key: &str,
    words: &str,
    means: fn(Victim) -> Message,
) -> View {
    let victim = victim_of_a_task(task, app.seen.person);
    let needs_the_password = victim.is_of_others;
    let means = task.can_be_ended().then(|| means(victim));

    if needs_the_password {
        dangerous_with_the_password(key, words, means)
    } else {
        dangerous(key, words, means)
    }
}

fn head(app: &Tasks, task: &Task) -> View {
    const ROOM_FOR_THE_BUTTONS_BESIDE: f32 = 520.0;

    let is_in_one_row = has_room(app, ROOM_FOR_THE_BUTTONS_BESIDE);
    let mut about = Vec::new();

    if !task.panes.is_empty() {
        about.push(words::windows_count(task.panes.len() as u64));
    }

    if !task.processes.is_empty() {
        about.push(words::processes_count(task.processes.len() as u64));
    }

    about.extend(
        task.began()
            .map(|began| words::since(began_at(began, app.seen.on_for, &app.dates))),
    );

    let about = about.join(" \u{b7} ");
    let about = if is_in_one_row {
        small(about, Tone::Faint)
    } else {
        wrapping(about, Tone::Faint)
    };
    let mut row = vec![
        picture_of(task, 36.0),
        fill(
            "program-head",
            Element::Several(Way::Flush, vec![title(&task.name), about]),
        ),
    ];
    let mut buttons = Vec::new();

    if matches!(task.key, Key::Program(_)) {
        buttons.push(button(
            None,
            common::close(),
            Some(Message::Closes(task.key.clone())),
        ));
        buttons.push(end_button(
            app,
            task,
            "end-program",
            words::end(),
            Message::AsksToEnd,
        ));
    }

    if is_in_one_row || buttons.is_empty() {
        row.extend(buttons);
        Element::row(row)
    } else {
        Element::close(vec![Element::row(row), at_the_end(buttons)])
    }
}

fn tiles(app: &Tasks, task: &Task) -> View {
    const TALL: f32 = 24.0;
    const NARROWEST: f32 = 140.0;

    let long = app.span.long();
    let whole = app.seen.machine.memory.total as f32;

    let tiles: Vec<View> = [
        Resource::Processor,
        Resource::Memory,
        Resource::Graphics,
        Resource::Disk,
        Resource::Network,
    ]
    .into_iter()
    .filter(|resource| match resource {
        Resource::Graphics => app.has_graphics(),
        Resource::Network => app.traffic.is_shown(),
        _ => true,
    })
    .map(|resource| {
        let curve = Curve::of(&app.past_of(&task.key, resource), resource, long);
        let most = match resource {
            Resource::Memory => (curve.highest() * 1.4).min(whole),
            _ => most_of(resource, &curve, whole),
        };
        let is_known = resource != Resource::Network || task.network().is_some();
        let number = if app.seen.is_measured && is_known {
            resource.told(resource.of(&task.numbers))
        } else {
            String::new()
        };

        Area {
            ground: Ground::Card,
            around: (12.0, 8.0),
            least: 78.0,
            told: task
                .network()
                .filter(|_| resource == Resource::Network)
                .map(both_ways_told),
            ..Area::of(
                format!("tile:{resource:?}"),
                Element::Several(
                    Way::Flush,
                    vec![
                        small(resource.name(), Tone::Faint),
                        text(number, Size::Plain, Tone::Plain, true),
                        Element::gap(4.0),
                        small_graph(curve, most, TALL, false),
                    ],
                ),
            )
        }
        .into()
    })
    .collect();

    in_even_rows(app, NARROWEST, tiles)
}

fn window(app: &Tasks, task: &Task, pane: &Pane) -> View {
    const ROOM_FOR_THE_DESKTOP: f32 = 500.0;

    let title = [&pane.title, &task.name]
        .into_iter()
        .find(|title| !title.trim().is_empty())
        .cloned()
        .unwrap_or_default();
    let mut row = vec![
        picture_of(task, 16.0),
        fill(
            format!("window-title:{}", pane.identifier),
            Element::text(title),
        ),
    ];

    if pane.is_hung {
        row.push(small(words::does_not_answer(), Tone::Warning));
    }

    if has_room(app, ROOM_FOR_THE_DESKTOP) {
        row.push(small(
            pane.desk.map_or_else(
                || words::on_all_desktops().to_owned(),
                |desk| words::on_desktop(desk.to_string()),
            ),
            Tone::Faint,
        ));
    }

    row.push(button(
        Some(Icon::Open),
        words::show(),
        Some(Message::Shows(pane.identifier.clone())),
    ));

    Area {
        around: (14.0, 3.0),
        least: 36.0,
        ..Area::of(format!("window:{}", pane.identifier), Element::row(row))
    }
    .into()
}

fn table(app: &Tasks, task: &Task) -> View {
    let mut all = vec![
        Element::label(words::processes()),
        processes::heads(app, processes::Table::OfAProgram),
    ];
    let mut table = Vec::with_capacity(task.processes.len());

    for process in listed(task.processes.iter(), &app.ranks, "") {
        table.push(processes::row(
            app,
            process,
            processes::Table::OfAProgram,
            None,
        ));

        if app.laid_open == Some(process.who) {
            table.push(processes::details(app, process, Ground::Well));
        }
    }

    all.push(
        Area {
            ground: Ground::Card,
            around: (processes::AROUND_THE_ROWS, processes::AROUND_THE_ROWS),
            ..Area::of("table", Element::stacked(table))
        }
        .into(),
    );
    Element::close(all)
}
