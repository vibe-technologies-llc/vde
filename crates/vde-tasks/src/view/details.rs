use std::rc::Rc;

use vde_load::{Process, State};
use vde_toolkit::{
    Branch, Element, Tone,
    page_head::{PageHead, parting},
    widgets::Icon,
};
use vde_words::common;

use super::{
    act, all_else, ends_a_task, nothing_found, paged, parted_from,
    processes::{name_of_a_person, of_a_process},
    room, runs_a_new_task,
    table::{Cell, Column, Named, heads, list, row},
};
use crate::{
    app::{Message, Tasks},
    heat::Heat,
    naming::{Resource, name_of, priority_told},
    parts::View,
    roster::Seen,
    rows::{Row, Sort, What, whose},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Number,
    State,
    Person,
    Processor,
    Memory,
    Threads,
    Priority,
}

impl Shown {
    const ALL: [Self; 7] = [
        Self::Number,
        Self::State,
        Self::Person,
        Self::Processor,
        Self::Memory,
        Self::Threads,
        Self::Priority,
    ];
    const BY_WORTH: [Self; 7] = [
        Self::Processor,
        Self::Memory,
        Self::Number,
        Self::State,
        Self::Person,
        Self::Priority,
        Self::Threads,
    ];

    const fn sort(self) -> Sort {
        match self {
            Self::Number => Sort::Number,
            Self::State => Sort::State,
            Self::Person => Sort::Person,
            Self::Processor => Sort::By(Resource::Processor),
            Self::Memory => Sort::By(Resource::Memory),
            Self::Threads => Sort::Threads,
            Self::Priority => Sort::Priority,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Number => words::number(),
            Self::State => words::status(),
            Self::Person => words::user_column(),
            Self::Processor => words::processor(),
            Self::Memory => words::memory(),
            Self::Threads => words::threads(),
            Self::Priority => words::priority(),
        }
    }

    fn wide(self, app: &Tasks) -> f32 {
        match self {
            Self::Number => app.grown_by_the_text(70.0),
            Self::State => app.grown_by_the_text(98.0),
            Self::Person => app.grown_by_the_text(80.0),
            Self::Processor | Self::Threads => app.grown_by_the_text(76.0),
            Self::Memory => app.grown_by_the_text(88.0),
            Self::Priority => app.grown_by_the_text(84.0),
        }
    }

    const fn is_at_the_end(self) -> bool {
        matches!(
            self,
            Self::Number | Self::Processor | Self::Memory | Self::Threads
        )
    }

    fn cell(self, process: &Process, row: &Row, seen: &Seen) -> Cell {
        let amount = |resource: Resource| {
            let amount = resource.of(&row.numbers);

            Cell::Amount(
                if seen.is_measured {
                    resource.told(amount)
                } else {
                    String::new()
                },
                Heat::of(resource, amount, seen.machine.memory.total),
            )
        };

        match self {
            Self::Number => Cell::Number(process.who.pid.to_string()),
            Self::State => Cell::Word(state_told(process.state).to_owned(), Tone::Faint),

            Self::Person => Cell::Word(name_of_a_person(seen, whose(process)), Tone::Faint),

            Self::Processor => amount(Resource::Processor),
            Self::Memory => amount(Resource::Memory),
            Self::Threads => Cell::Number(process.threads.to_string()),
            Self::Priority => Cell::Word(priority_told(process).to_owned(), Tone::Plain),
        }
    }
}

fn shown(app: &Tasks) -> Vec<Shown> {
    const LEFT_FOR_THE_NAME: f32 = 180.0;
    const AROUND_THE_ROWS: f32 = 16.0;

    let mut left = room(app) - AROUND_THE_ROWS - app.grown_by_the_text(LEFT_FOR_THE_NAME);

    let fitting: Vec<Shown> = Shown::BY_WORTH
        .into_iter()
        .take_while(|column| {
            left -= column.wide(app);
            left >= 0.0
        })
        .collect();

    Shown::ALL
        .into_iter()
        .filter(|column| fitting.contains(column))
        .collect()
}

pub fn view(app: &Tasks) -> View {
    let subject = app.acted_on();
    let commands = vec![
        runs_a_new_task(app),
        parting(),
        act(
            app,
            ("properties", Icon::Info, words::properties()),
            subject.clone().map(Message::ShowsTheProperties),
            Tone::Plain,
        ),
        ends_a_task(app, subject.as_ref()),
        all_else(app),
    ];
    let shown: Vec<(Shown, f32)> = shown(app)
        .into_iter()
        .map(|column| (column, column.wide(app)))
        .collect();

    let columns: Vec<Column> = shown
        .iter()
        .map(|(column, wide)| Column {
            name: column.name(),
            sort: column.sort(),
            wide: *wide,
            is_at_the_end: column.is_at_the_end(),
            total: None,
        })
        .collect();

    let mut below = parted_from(heads(app, (common::name(), Sort::Named), &columns));

    below.push(if app.rows.all.is_empty() && !app.sought.is_empty() {
        nothing_found()
    } else {
        let rows = Rc::clone(&app.rows);
        let chosen = app.place_of_the_chosen();

        list(app, "details", rows.all.len(), move |at| {
            let Some(row) = rows.all.get(at) else {
                return Element::Spread;
            };

            one(row, &rows.seen, &shown, chosen == Some(at))
        })
    });
    paged(app, PageHead::of(words::details(), commands), below)
}

fn one(shown: &Row, seen: &Seen, columns: &[(Shown, f32)], is_chosen: bool) -> View {
    let What::Process(at, process) = shown.what else {
        return Element::Spread;
    };
    let task = &seen.tasks[at];

    let process = &task.processes[process];

    let named = Named {
        name: name_of(process).to_owned(),
        beside: String::new(),
        ..of_a_process(task, process)
    };
    let branch = Branch {
        name: named.name.clone(),
        depth: 0,
        parent: None,
        unfolds: None,
        tick: None,
    };
    let cells = columns
        .iter()
        .map(|(column, wide)| (*wide, column.cell(process, shown, seen)))
        .collect();

    row(branch, named, cells, (is_chosen, Some(12.0)), None)
}

pub fn state_told(state: State) -> &'static str {
    match state {
        State::Runs => words::thread_runs(),
        State::Rests => words::thread_waits(),
        State::WaitsForADisk => words::thread_waits_for_a_drive(),
        State::IsPaused => words::thread_paused(),
        State::HasEnded => words::thread_ended(),
    }
}
