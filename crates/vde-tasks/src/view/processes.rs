use std::{collections::HashSet, rc::Rc};

use vde_load::{Flow, Process};
use vde_toolkit::{
    Branch, Element, Tone,
    page_head::{PageHead, parting},
    widgets::{Icon, named},
};
use vde_words::common;

use super::{
    act, all_else, ends_a_task, nothing_found, paged, parted_from, room, runs_a_new_task,
    table::{Cell, Column, Comes, Named, heads, list, row, unscrolled},
};
use crate::{
    acting::Deed,
    app::{Message, Page, Tasks},
    heat::Heat,
    menus::{are_paused, can_be_logged_out, is_efficient, spares},
    naming::{Resource, kind_of, name_of},
    parts::{View, sign_of},
    roster::{Seen, Task},
    rows::{Band, Row, Rows, SYSTEM, Sort, Subject, What, whose},
    words,
};

const UNKNOWN: &str = "\u{2013}";

pub fn columns(app: &Tasks) -> Vec<Resource> {
    const LEFT_FOR_THE_NAME: f32 = 184.0;
    const AROUND_THE_ROWS: f32 = 32.0;

    let sorted = match app.sort {
        Sort::By(resource) => Some(resource),
        _ => None,
    };
    let mut left = room(app) - AROUND_THE_ROWS - app.grown_by_the_text(LEFT_FOR_THE_NAME);

    let is_known = |resource: &Resource| match resource {
        Resource::Graphics => app.has_graphics(),
        Resource::Network => app.traffic.is_shown(),
        _ => true,
    };
    let by_worth = sorted
        .into_iter()
        .chain(Resource::ALL.into_iter().filter(|one| Some(*one) != sorted));

    let shown: Vec<Resource> = by_worth
        .filter(is_known)
        .take_while(|resource| {
            left -= wide_of(app, *resource);
            left >= 0.0
        })
        .collect();

    Resource::ALL
        .into_iter()
        .filter(|resource| shown.contains(resource))
        .collect()
}

pub fn wide_of(app: &Tasks, resource: Resource) -> f32 {
    app.grown_by_the_text(match resource {
        Resource::Processor | Resource::Graphics => 88.0,
        Resource::Memory => 92.0,
        Resource::Disk | Resource::Network => 96.0,
    })
}

pub fn view(app: &Tasks) -> View {
    let subject = app.acted_on();
    let is_of_users = app.page == Page::Users;
    let mut commands = vec![runs_a_new_task(app), parting()];

    if is_of_users {
        commands.push(logs_out(app, subject.as_ref()));
    } else {
        commands.push(spares_a_task(app, subject.as_ref()));
        commands.push(ends_a_task(app, subject.as_ref()));
    }

    commands.push(all_else(app));

    let (name, first) = if is_of_users {
        (words::users(), words::user_column())
    } else {
        (words::processes(), common::name())
    };
    let resources = columns(app);
    let whole = app.seen.numbers();

    let columns: Vec<Column> = resources
        .iter()
        .map(|resource| Column {
            name: resource.name(),
            sort: Sort::By(*resource),
            wide: wide_of(app, *resource),
            is_at_the_end: true,
            total: Some(if app.seen.is_measured {
                resource.told(resource.of(&whole))
            } else {
                String::new()
            }),
        })
        .collect();

    let mut below = parted_from(heads(app, (first, Sort::Named), &columns));

    below.push(if app.rows.all.is_empty() && !app.sought.is_empty() {
        nothing_found()
    } else {
        rows(app, resources)
    });
    paged(app, PageHead::of(name, commands), below)
}

fn spares_a_task(app: &Tasks, subject: Option<&Subject>) -> View {
    let victim = subject.and_then(|subject| app.victim_of(subject));
    let entry = subject
        .filter(|_| victim.is_some())
        .map(|subject| spares(subject, &app.processes_of(subject)));
    let tone = match &entry {
        Some(entry) if matches!(entry.means, Message::Does(_, Deed::Gives(0))) => Tone::Accent,
        _ => Tone::Plain,
    };

    act(
        app,
        ("efficiency", Icon::Leaf, words::efficiency_mode()),
        entry.map(|entry| entry.means),
        tone,
    )
}

fn logs_out(app: &Tasks, subject: Option<&Subject>) -> View {
    let person = subject.and_then(|subject| match subject {
        Subject::Person(person) if can_be_logged_out(app, *person) => Some(*person),
        _ => None,
    });

    act(
        app,
        ("log-out", Icon::SignOut, common::log_out()),
        person.map(Message::AsksToLogOut),
        Tone::Plain,
    )
}

fn rows(app: &Tasks, resources: Vec<Resource>) -> View {
    let key = if app.page == Page::Users {
        "users"
    } else {
        "processes"
    };
    let shown = listed(app, &resources);

    list(app, key, shown.rows.all.len(), move |at| shown.row(at))
}

pub fn rows_of_a_task(app: &Tasks, resources: &[Resource]) -> View {
    let shown = listed(app, resources);

    unscrolled(app, shown.rows.all.len(), move |at| shown.row(at))
}

fn listed(app: &Tasks, resources: &[Resource]) -> Listed {
    Listed {
        rows: Rc::clone(&app.rows),
        is_a_tree: matches!(app.page, Page::Processes | Page::Users),
        chosen: app.place_of_the_chosen(),
        unfolding: app.rows_just_unfolded(),
        columns: resources
            .iter()
            .map(|resource| (*resource, wide_of(app, *resource)))
            .collect(),
        whole_memory: app.seen.machine.memory.total,
        people: app
            .people
            .iter()
            .map(|one| (one.person, one.is_locked))
            .collect(),
    }
}

struct Listed {
    rows: Rc<Rows>,
    is_a_tree: bool,
    chosen: Option<usize>,
    unfolding: HashSet<usize>,
    columns: Vec<(Resource, f32)>,
    whole_memory: u64,
    people: Vec<(u32, bool)>,
}

impl Listed {
    fn row(&self, at: usize) -> View {
        let (Some(row), Some(subject)) = (self.rows.all.get(at), self.rows.subject(at)) else {
            return Element::Spread;
        };

        let comes = row.parent.map(|_| Comes {
            who: named(("a row unfolds", &subject)),
            is_there: !self.unfolding.contains(&at),
        });
        let named = self.named(row);

        let branch = Branch {
            name: named.name.clone(),
            depth: row.depth,
            parent: row.parent,
            unfolds: row
                .unfolds
                .map(|is_unfolded| (is_unfolded, Message::Unfolds(subject))),
            tick: None,
        };

        self::row(
            branch,
            named,
            self.cells(row),
            (self.chosen == Some(at), (!self.is_a_tree).then_some(8.0)),
            comes,
        )
    }

    fn named(&self, row: &Row) -> Named {
        let seen = &self.rows.seen;

        match row.what {
            What::Band(band, count) => Named {
                picture: None,
                sign: Icon::Blank,
                name: match band {
                    Band::Apps => words::programs(),
                    Band::Background => words::in_the_background(),
                }
                .to_owned(),
                beside: count.to_string(),
                mark: None,
                is_a_heading: true,
            },

            What::Task(at) => {
                let task = &seen.tasks[at];
                let processes: Vec<&Process> = task.processes.iter().collect();

                Named {
                    mark: if task.is_hung() {
                        Some((Icon::Warning, Some(words::does_not_answer()), Tone::Warning))
                    } else {
                        mark_of(&processes)
                    },
                    ..of_a_task(task, row.many)
                }
            }

            What::Part(person, at) => {
                let task = &seen.tasks[at];
                let processes: Vec<&Process> = task
                    .processes
                    .iter()
                    .filter(|process| whose(process) == person)
                    .collect();

                Named {
                    mark: mark_of(&processes),
                    ..of_a_task(task, row.many)
                }
            }

            What::Pane(at, pane) => {
                let task = &seen.tasks[at];
                let pane = &task.panes[pane];

                let title = if pane.title.trim().is_empty() {
                    &task.name
                } else {
                    &pane.title
                };

                Named {
                    picture: None,
                    sign: Icon::Window,
                    name: title.clone(),
                    beside: String::new(),
                    mark: pane.is_hung.then_some((
                        Icon::Warning,
                        Some(words::does_not_answer()),
                        Tone::Warning,
                    )),
                    is_a_heading: false,
                }
            }

            What::Process(at, process) => {
                let task = &seen.tasks[at];

                of_a_process(task, &task.processes[process])
            }

            What::Person(person) => Named {
                picture: None,
                sign: if person == SYSTEM {
                    Icon::Settings
                } else {
                    Icon::Person
                },
                name: name_of_a_person(seen, person),
                beside: match self.people.iter().find(|(known, _)| *known == person) {
                    Some((_, true)) => words::signed_in_locked().to_owned(),
                    Some((_, false)) => words::signed_in().to_owned(),
                    None => String::new(),
                },
                mark: None,
                is_a_heading: false,
            },
        }
    }

    fn cells(&self, row: &Row) -> Vec<(f32, Cell)> {
        let is_told = !matches!(row.what, What::Band(..) | What::Pane(..));
        let seen = &self.rows.seen;

        self.columns
            .iter()
            .filter(|_| is_told)
            .map(|(resource, wide)| {
                let amount = resource.of(&row.numbers);

                let told = if !seen.is_measured {
                    String::new()
                } else if self.is_unknown(row, *resource) {
                    UNKNOWN.to_owned()
                } else {
                    resource.told(amount)
                };
                let heat = Heat::of(*resource, amount, self.whole_memory);

                (*wide, Cell::Amount(told, heat))
            })
            .collect()
    }

    fn is_unknown(&self, row: &Row, resource: Resource) -> bool {
        let seen = &self.rows.seen;
        let is_told = |process: &Process| is_known(process, resource, seen.person);

        match row.what {
            What::Task(at) => !seen.tasks[at].processes.iter().any(is_told),
            What::Process(at, process) => !is_told(&seen.tasks[at].processes[process]),

            What::Part(person, at) => !seen.tasks[at]
                .processes
                .iter()
                .any(|process| whose(process) == person && is_told(process)),

            What::Person(person) => !seen
                .processes()
                .any(|process| whose(process) == person && is_told(process)),

            What::Band(..) | What::Pane(..) => true,
        }
    }
}

fn is_known(process: &Process, resource: Resource, person: u32) -> bool {
    let is_own = process.person == person;

    match resource {
        Resource::Processor | Resource::Memory => true,
        Resource::Graphics => is_own || process.graphics.is_some(),
        Resource::Disk => is_own || process.disk.is_some(),
        Resource::Network => process
            .network
            .is_some_and(|flow: Flow| !flow.whole().is_nan()),
    }
}

fn of_a_task(task: &Task, many: usize) -> Named {
    Named {
        picture: task.picture.clone(),
        sign: sign_of(&task.key),
        name: task.name.clone(),
        beside: if many > 1 {
            many.to_string()
        } else {
            String::new()
        },
        mark: None,
        is_a_heading: false,
    }
}

pub fn of_a_process(task: &Task, process: &Process) -> Named {
    Named {
        picture: task.picture.clone(),
        sign: sign_of(&task.key),
        name: kind_of(process).unwrap_or_else(|| name_of(process).to_owned()),
        beside: process.who.pid.to_string(),
        mark: mark_of(&[process]),
        is_a_heading: false,
    }
}

fn mark_of(processes: &[&Process]) -> Option<(Icon, Option<&'static str>, Tone)> {
    if are_paused(processes) {
        Some((Icon::Pause, Some(words::status_paused()), Tone::Warning))
    } else if is_efficient(processes) {
        Some((Icon::Leaf, None, Tone::Success))
    } else {
        None
    }
}

pub fn name_of_a_person(seen: &Seen, person: u32) -> String {
    if person == SYSTEM {
        words::system().to_owned()
    } else {
        seen.called(person)
    }
}
