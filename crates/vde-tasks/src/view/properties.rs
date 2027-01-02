use std::{rc::Rc, time::Duration};

use vde_load::{Process, Thread};
use vde_toolkit::{
    Area, Choice, Element, Many, Tone, Way,
    page_head::{PageHead, Quiet},
    soft_graph::{SoftGraph, small as small_graph},
    widgets::{Icon, Size},
};
use vde_words::common;

use super::{
    details::state_told, has_room, in_even_rows, inset, paged, processes, room_for_numbers,
    scrolled, warning,
};
use crate::{
    acting::Victim,
    app::{Message, Tasks},
    graph::{Graph, Stretch, curve_of},
    menus::{self, command_of},
    naming::{Resource, began_at, called, priority_told},
    parts::{
        View, at_the_end, button, dangerous, dangerous_with_the_password, drops, fill, fixed, icon,
        picture_of, small, text,
    },
    roster::{Key, Pane, Task, numbers_of},
    rows::Subject,
    threads::Watched,
    words,
};

pub fn of_a_task(app: &Tasks, task: &Task) -> View {
    let subject = Subject::Task(task.key.clone());
    let mut all = Vec::new();

    if task.is_hung() && !app.is_waited_for(&task.key) {
        all.push(inset(hung(app, task, &subject)));
    }

    all.push(inset(curves(app, Some(&task.key), &subject)));
    all.push(inset(priority_and_command(app, &subject)));

    if !task.panes.is_empty() {
        all.push(Element::close(vec![
            inset(Element::label(words::windows())),
            Element::stacked(task.panes.iter().map(|pane| window(task, pane)).collect()),
        ]));
    }

    if !task.processes.is_empty() {
        all.push(Element::close(vec![
            inset(processes_or_threads(app)),
            if app.shows_the_threads {
                inset(threads_if_any(app))
            } else {
                processes::rows_of_a_task(app, &shown_resources(app))
            },
        ]));
    }

    let windows = (!task.panes.is_empty()).then(|| words::windows_count(task.panes.len() as u64));
    let count =
        (!task.processes.is_empty()).then(|| words::processes_count(task.processes.len() as u64));
    let since = task
        .began()
        .map(|began| words::since(began_at(began, app.seen.on_for, &app.dates)));

    let about = [windows, count, since].into_iter().flatten().collect();
    let closes = matches!(task.key, Key::Program(_)).then(|| {
        button(
            None,
            common::close(),
            Some(Message::Closes(subject.clone())),
        )
    });

    let head = head(app, task, &task.name, about, (closes, &subject));

    paged(
        app,
        head,
        vec![scrolled("properties", Element::column(all))],
    )
}

pub fn of_one(app: &Tasks, process: &Process) -> View {
    let subject = Subject::Process(process.who);
    let Some(task) = app.task_of(&subject) else {
        return Element::Spread;
    };

    let about = vec![
        format!("{} {}", words::number(), process.who.pid),
        words::since(began_at(process.who.began, app.seen.on_for, &app.dates)),
    ];
    let all = vec![
        inset(curves(app, None, &subject)),
        inset(priority_and_command(app, &subject)),
        inset(threads_if_any(app)),
    ];

    paged(
        app,
        head(app, task, &called(process), about, (None, &subject)),
        vec![scrolled("properties-of-one", Element::column(all))],
    )
}

fn head(
    app: &Tasks,
    task: &Task,
    name: &str,
    about: Vec<String>,
    (closes, subject): (Option<View>, &Subject),
) -> PageHead<Message> {
    let lines = vec![
        Element::as_tall_as(18.0, text(name, Size::Plain, Tone::Plain, true)),
        Element::as_tall_as(16.0, small(about.join(" \u{b7} "), Tone::Faint)),
    ];
    let mut commands: Vec<View> = closes.into_iter().collect();

    if let Some(victim) = app.victim_of(subject) {
        let asks = Message::AsksToEnd(subject.clone());

        commands.push(end_button("end", words::end(), &victim, asks));
    }

    PageHead {
        before: vec![
            Quiet {
                has_words: false,
                ..Quiet::of("back", Icon::Back, words::back(), Some(Message::GoesBack))
            }
            .element(),
            picture_of(task, 32.0),
        ],
        name: fill("named", Element::Several(Way::Flush, lines)),
        about: String::new(),
        commands: vec![Element::apart(8, commands), Element::blank(8.0, 1.0)],
    }
}

fn end_button(key: &str, words: &str, victim: &Victim, means: Message) -> View {
    if victim.is_of_others {
        dangerous_with_the_password(key, words, Some(means))
    } else {
        dangerous(key, words, Some(means))
    }
}

fn hung(app: &Tasks, task: &Task, subject: &Subject) -> View {
    let waits = button(None, words::wait(), Some(Message::Waits(task.key.clone())));
    let ends = app.victim_of(subject).map(|victim| {
        end_button(
            "end-it",
            words::end_it(),
            &victim,
            Message::Ends(victim.clone()),
        )
    });

    warning(
        app,
        "hung",
        words::hung_title(task.name.clone()),
        words::hung_body().to_owned(),
        std::iter::once(waits).chain(ends).collect(),
    )
}

fn shown_resources(app: &Tasks) -> Vec<Resource> {
    let mut left = room_for_numbers(app);

    app.resources()
        .filter(|resource| *resource != Resource::Network || app.traffic.is_shown())
        .take_while(|resource| {
            left -= processes::wide_of(app, *resource);
            left >= 0.0
        })
        .collect()
}

fn curves(app: &Tasks, key: Option<&Key>, subject: &Subject) -> View {
    const TALL: f32 = 40.0;
    const NARROWEST: f32 = 112.0;
    const ABOVE: f32 = 1.4;

    let stretch = Stretch::of_a_small_one(app.now());
    let whole = app.seen.machine.memory.total as f32;
    let numbers = numbers_of(app.processes_of(subject));

    let all: Vec<View> = app
        .resources()
        .filter(|resource| *resource != Resource::Network || app.traffic.is_shown())
        .map(|resource| {
            let past: Vec<(Duration, vde_load::Moment)> = match key {
                Some(key) => app.past_of(key, resource, stretch.reaches()),
                None => app.of_one.of_the_last(stretch.reaches(), app.seen.at),
            };
            let highest = past
                .iter()
                .map(|(_, moment)| resource.of(moment))
                .fold(0.0, f32::max);

            let most = match resource {
                Resource::Memory => (highest * ABOVE).clamp(1.0, whole.max(1.0)),
                _ => app.most_told(highest, resource),
            };
            let graph = SoftGraph {
                curve: curve_of(&past, stretch, |moment| resource.of(moment)),
                most,
                ..SoftGraph::default()
            };
            let number = if app.seen.is_measured {
                resource.told(resource.of(&numbers))
            } else {
                String::new()
            };

            fill(
                format!("curve:{resource:?}"),
                Element::Several(
                    Way::Flush,
                    vec![
                        Element::row(vec![
                            small(resource.name(), Tone::Faint),
                            Element::Spread,
                            text(number, Size::Small, Tone::Plain, true),
                        ]),
                        Element::gap(4.0),
                        small_graph(graph, (None, TALL), app.kept(Graph::Of(resource))),
                    ],
                ),
            )
        })
        .collect();

    in_even_rows(app, NARROWEST, all)
}

fn priority_and_command(app: &Tasks, subject: &Subject) -> View {
    const ROOM_FOR_ONE_ROW: f32 = 520.0;

    let Some(process) = app.main_process_of(subject) else {
        return Element::gap(1.0);
    };
    let told = priority_told(process);

    let priority = Element::row(vec![
        small(words::priority(), Tone::Faint),
        if app.victim_of(subject).is_some() {
            drops(told, menus::priorities(app, subject))
        } else {
            small(told, Tone::Plain)
        },
    ]);
    let command = Element::row(vec![
        small(words::command(), Tone::Faint),
        fill(
            "command",
            text(command_of(process), Size::Fixed, Tone::Plain, false).told(command_of(process)),
        ),
        Element::bar_button(Icon::Copy, Some(Message::CopiesTheCommand(subject.clone())))
            .told(words::copy_the_command()),
    ]);

    if has_room(app, ROOM_FOR_ONE_ROW) {
        Element::row(vec![priority, fill("command-told", command)])
    } else {
        Element::close(vec![priority, command])
    }
}

fn window(task: &Task, pane: &Pane) -> View {
    let title = [&pane.title, &task.name]
        .into_iter()
        .find(|title| !title.trim().is_empty())
        .cloned()
        .unwrap_or_default();
    let mut row = vec![
        icon(Icon::Window, 16.0, Tone::Faint),
        fill(
            format!("window-title:{}", pane.identifier),
            Element::text(title),
        ),
    ];

    if pane.is_hung {
        row.push(small(words::does_not_answer(), Tone::Warning));
    }

    row.push(Element::text(words::switch_to()));

    Area {
        around: (8.0, 2.0),
        least: 32.0,
        means: Some(Message::Shows(pane.identifier.clone())),
        ..Area::of(format!("window:{}", pane.identifier), Element::row(row))
    }
    .into()
}

fn processes_or_threads(app: &Tasks) -> View {
    let choices = [
        (words::processes(), Message::ShowsTheThreads(false)),
        (words::threads(), Message::ShowsTheThreads(true)),
    ]
    .map(|(name, means)| Choice {
        text: name.to_owned(),
        tone: Tone::Plain,
        means,
    })
    .into();

    Element::row(vec![
        Element::at_most(
            app.grown_by_the_text(260.0),
            Element::Segmented(choices, Some(usize::from(app.shows_the_threads))),
        ),
        Element::Spread,
    ])
}

fn threads_if_any(app: &Tasks) -> View {
    app.threads
        .as_ref()
        .map_or_else(|| Element::gap(1.0), |watched| threads(app, watched))
}

fn threads(app: &Tasks, watched: &Watched) -> View {
    const TALL: f32 = 22.0;
    const ROOM_FOR_WIDE_STATES: f32 = 520.0;

    let state_wide = app.grown_by_the_text(if has_room(app, ROOM_FOR_WIDE_STATES) {
        136.0
    } else {
        112.0
    });
    let share_wide = app.grown_by_the_text(72.0);

    let line = move |name: View, state: View, share: View| {
        Element::row(vec![
            fill("thread-name", name),
            fixed("thread-state", state_wide, state),
            fixed("thread-share", share_wide, share),
        ])
    };
    let head = |words: &str| text(words, Size::Small, Tone::Faint, true);

    let heads = line(
        head(words::thread()),
        head(words::state()),
        at_the_end(vec![head(Resource::Processor.name())]),
    );
    let all: Rc<[Thread]> = watched.threads.as_slice().into();
    let list = Element::Many(Many {
        count: all.len(),
        wide: None,
        tall: TALL,
        is_a_table: true,
        made: Rc::new(move |at| {
            all.get(at).map_or(Element::Spread, |thread| {
                let share = thread
                    .processor
                    .map(|share| Resource::Processor.told(share))
                    .unwrap_or_default();
                let inner = line(
                    small(&thread.name, Tone::Plain),
                    small(state_told(thread.state), Tone::Faint),
                    at_the_end(vec![small(share, Tone::Plain)]),
                );

                Area {
                    least: TALL,
                    ..Area::of(format!("thread:{}", thread.number), inner)
                }
                .into()
            })
        }),
        picks: None,
        naming: None,
        named: None,
    });

    Element::stacked(vec![Element::gap(4.0), heads, Element::gap(4.0), list])
}
