use std::{collections::HashMap, rc::Rc};

use vde_load::{Flow, Process, State, Thread, Who};
use vde_toolkit::{
    Area, BarButton, Element, Ground, Leads, Many, Menus, Room, Tone, Typing, Way, Wide,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};

use super::{AROUND, has_room, room};
use crate::{
    acting::Deed,
    app::{Message, Page, SEARCH, Sort, Tasks, is_paused, victim_of_a_process},
    listing::listed,
    naming::{Resource, called, priority_told},
    parts::{
        AS_TALL_AS_A_CELL, View, at_the_end, button, cell, cell_with_a_sign, dangerous,
        dangerous_with_the_password, drops, entry, fill, fixed, icon, line, picture_of, small,
        text, title, wrapping,
    },
    roster::Task,
    threads::Watched,
    words,
};

const TALLEST_COMMAND: f32 = 80.0;
const TALL: f32 = 32.0;
const BESIDE: f32 = 8.0;
pub const AROUND_THE_ROWS: f32 = 4.0;
const FACE: f32 = 18.0;
const NAME_BESIDE_ITS_COMMAND: f32 = 250.0;
const ROOM_FOR_ONE_ROW: f32 = 520.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    OfAll,
    OfAProgram,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    Number,
    Person,
    Of(Resource),
}

impl Table {
    fn tells_the_command(self, app: &Tasks) -> bool {
        const ROOM_FOR_THE_COMMAND: f32 = 1000.0;

        self == Self::OfAll && has_room(app, ROOM_FOR_THE_COMMAND)
    }

    const fn beside(self) -> f32 {
        match self {
            Self::OfAll => AROUND,
            Self::OfAProgram => AROUND_THE_ROWS + AROUND - BESIDE,
        }
    }

    fn columns(self, app: &Tasks) -> Vec<Column> {
        const LEFT_FOR_THE_NAME: f32 = 170.0;

        let sorted = match app.sort {
            Sort::By => Some(Column::Of(app.resource)),
            Sort::Named => None,
        };
        let by_worth = [
            Column::Of(Resource::Processor),
            Column::Of(Resource::Memory),
            Column::Of(Resource::Graphics),
            Column::Number,
            Column::Of(Resource::Disk),
            Column::Of(Resource::Network),
            Column::Person,
        ];
        let can_be_shown = |column: &Column| match column {
            Column::Person => self == Self::OfAll,
            Column::Of(Resource::Graphics) => app.has_graphics(),
            Column::Of(Resource::Network) => app.traffic.is_shown(),
            _ => true,
        };

        let mut left = room(app) - app.grown_by_the_text(LEFT_FOR_THE_NAME) - 2.0 * AROUND;

        let mut shown: Vec<Column> = sorted
            .into_iter()
            .chain(
                by_worth
                    .into_iter()
                    .filter(|column| Some(*column) != sorted),
            )
            .filter(can_be_shown)
            .take_while(|column| {
                left -= app.grown_by_the_text(column.wide());
                left >= 0.0
            })
            .collect();

        shown.sort_by_key(|column| column.place());
        shown
    }
}

impl Column {
    const fn place(self) -> u8 {
        match self {
            Self::Number => 0,
            Self::Person => 1,
            Self::Of(Resource::Processor) => 2,
            Self::Of(Resource::Memory) => 3,
            Self::Of(Resource::Graphics) => 4,
            Self::Of(Resource::Disk) => 5,
            Self::Of(Resource::Network) => 6,
        }
    }

    const fn wide(self) -> f32 {
        match self {
            Self::Number => 60.0,
            Self::Person => 90.0,
            Self::Of(Resource::Processor) => 92.0,
            Self::Of(Resource::Disk | Resource::Network) => 88.0,
            Self::Of(_) => 82.0,
        }
    }
}

pub fn shows_the_network(app: &Tasks) -> bool {
    Table::OfAll
        .columns(app)
        .contains(&Column::Of(Resource::Network))
}

pub fn view(app: &Tasks) -> View {
    let is_in_one_row = has_room(app, ROOM_FOR_ONE_ROW);
    let search = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.sought.clone(),
        unless_typed: words::name_number_or_command().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: !is_in_one_row,
        selects: None,
        typed: Rc::new(Message::Searches),
        entered: None,
    });
    let name = title(words::all_processes());

    let head = if is_in_one_row {
        Element::row(vec![
            fill("title", name),
            fixed("search-room", app.grown_by_the_text(230.0), search),
        ])
    } else {
        Element::close(vec![name, search])
    };

    let tasks: HashMap<Who, &Task> = app
        .seen
        .tasks
        .iter()
        .flat_map(|task| {
            task.processes
                .iter()
                .map(move |process| (process.who, task))
        })
        .collect();
    let made: Rc<[View]> = listed(app.seen.processes(), &app.ranks, &app.sought)
        .into_iter()
        .map(|process| {
            let task = tasks.get(&process.who).copied();

            Element::around(BESIDE, 0.0, row(app, process, Table::OfAll, task))
        })
        .collect();
    let count = made.len();

    let found = if count == 0 && !app.sought.is_empty() {
        Element::around(AROUND, 8.0, wrapping(words::nothing_found(), Tone::Faint))
    } else {
        Element::Many(Many {
            count,
            wide: None,
            tall: TALL,
            is_a_table: true,
            made: Rc::new(move |at| made.get(at).cloned().unwrap_or(Element::Spread)),
            picks: None,
            naming: None,
            named: None,
        })
    };

    let mut column = vec![
        Element::with_room(
            Room {
                before: AROUND,
                after: AROUND,
                above: AROUND,
                below: 8.0,
            },
            head,
        ),
        heads(app, Table::OfAll),
        line(),
        Element::gap(4.0),
        Element::scrolled("processes", found),
    ];

    column.extend(
        app.laid_open
            .and_then(|who| app.seen.process(who))
            .map(|process| Element::around(AROUND, 8.0, details(app, process, Ground::Strip))),
    );
    Element::stacked(column)
}

pub fn heads(app: &Tasks, table: Table) -> View {
    let mut row = Vec::new();

    if table.tells_the_command(app) {
        row.push(fixed(
            "head:name-room",
            NAME_BESIDE_ITS_COMMAND,
            name_of_the_names(app),
        ));
        row.push(fill(
            "head:command",
            text(words::command(), Size::Small, Tone::Faint, true).as_tall(AS_TALL_AS_A_CELL),
        ));
    } else {
        row.push(name_of_the_names(app));
    }

    row.extend(table.columns(app).into_iter().map(|column| {
        let wide = app.grown_by_the_text(column.wide());

        match column {
            Column::Number => fixed(
                "head:number",
                wide,
                cell(words::number().to_owned(), wide, Tone::Faint, true),
            ),

            Column::Person => fixed(
                "head:person",
                wide,
                Element::around(
                    12.0,
                    0.0,
                    text(words::person(), Size::Small, Tone::Faint, true)
                        .as_tall(AS_TALL_AS_A_CELL),
                ),
            ),

            Column::Of(resource) => {
                let is_chosen = app.sort == Sort::By && app.resource == resource;

                Area {
                    wide: Wide::Fixed(wide),
                    means: Some(Message::SortsBy(resource)),
                    ..Area::of(
                        format!("head:{resource:?}"),
                        cell_with_a_sign(
                            resource.name().to_owned(),
                            wide,
                            if is_chosen { Tone::Accent } else { Tone::Faint },
                            true,
                            is_chosen.then_some(Icon::Down),
                        ),
                    )
                }
                .into()
            }
        }
    }));

    Area {
        around: (table.beside(), 0.0),
        least: 30.0,
        ..Area::of("heads", Element::row(row))
    }
    .into()
}

fn name_of_the_names(app: &Tasks) -> View {
    let is_chosen = app.sort == Sort::Named;
    let tone = if is_chosen { Tone::Accent } else { Tone::Faint };

    let mut inner =
        vec![text(words::process(), Size::Small, tone, true).as_tall(AS_TALL_AS_A_CELL)];

    if is_chosen {
        inner.push(icon(Icon::Up, 12.0, tone));
    }

    inner.push(Element::Spread);

    Area {
        means: Some(Message::SortsByName),
        ..Area::of("head:name", Element::row(inner))
    }
    .into()
}

pub fn row(app: &Tasks, process: &Process, table: Table, task: Option<&Task>) -> View {
    let is_chosen = app.laid_open == Some(process.who);
    let tone = if is_chosen { Tone::Accent } else { Tone::Plain };
    let quiet = if is_chosen { Tone::Accent } else { Tone::Faint };
    let who = process.who;

    let mut inner = Vec::new();

    inner.extend(task.map(|task| picture_of(task, FACE)));
    inner.push(fill(
        format!("process-name:{who:?}"),
        text(named(process), Size::Plain, tone, false).as_tall(AS_TALL_AS_A_CELL),
    ));

    if table.tells_the_command(app) {
        inner = vec![
            fixed(
                format!("process-name-room:{who:?}"),
                NAME_BESIDE_ITS_COMMAND,
                Element::row(inner),
            ),
            fill(
                format!("process-command:{who:?}"),
                small(command_of(process), quiet).as_tall(AS_TALL_AS_A_CELL),
            ),
        ];
    }

    for column in table.columns(app) {
        let wide = app.grown_by_the_text(column.wide());

        inner.push(match column {
            Column::Number => cell(who.pid.to_string(), wide, quiet, false),

            Column::Person => fixed(
                format!("person:{who:?}"),
                wide,
                Element::around(
                    12.0,
                    0.0,
                    small(person_told(app, process), quiet).as_tall(AS_TALL_AS_A_CELL),
                ),
            ),

            Column::Of(resource) => {
                let (told, is_worth_seeing) = amount_told(process, resource);
                let tone = if is_worth_seeing { tone } else { quiet };

                cell(told, wide, tone, false)
            }
        });
    }

    Area {
        around: (AROUND - BESIDE, 0.0),
        least: TALL,
        is_chosen,
        means: Some(Message::LaysOpen(who)),
        menu: Some(menu_of(app, process, task)),
        ..Area::of(format!("process:{who:?}"), Element::row(inner))
    }
    .into()
}

fn amount_told(process: &Process, resource: Resource) -> (String, bool) {
    const UNKNOWN: &str = "\u{2013}";

    let moved = |flow: Option<Flow>| flow.map(|flow| (flow.inward + flow.outward) as f32);

    let amount = match resource {
        Resource::Processor => Some(process.processor),
        Resource::Memory => Some(process.memory as f32),
        Resource::Graphics => process.graphics.map(|drawn| drawn.busy),
        Resource::Disk => moved(process.disk),
        Resource::Network => moved(process.network),
    };

    match amount {
        Some(_) if resource == Resource::Memory => (sized(process.memory), true),

        Some(amount) => (
            resource.told(amount),
            !resource.told_if_any(amount).is_empty(),
        ),

        None => (UNKNOWN.to_owned(), false),
    }
}

fn menu_of(app: &Tasks, process: &Process, task: Option<&Task>) -> Menus<Message> {
    let who = process.who;
    let command = command_of(process);
    let is_own = process.person == app.seen.person;
    let is_paused = is_paused(process);
    let victim = victim_of_a_process(process, app.seen.person);
    let can_be_reached = who.pid > 1;
    let task = task.map(|task| (task.name.clone(), task.key.clone()));

    Rc::new(move || {
        let mut about = vec![entry(
            Icon::Copy,
            words::copy_the_command(),
            Message::Copies(command.clone()),
        )];

        about.extend(task.clone().map(|(name, key)| {
            entry(
                Icon::Arrow,
                words::go_to(name),
                Message::Goes(Page::Task(key)),
            )
        }));

        let mut groups = vec![about];

        if is_own || can_be_reached {
            let (sign, name, deed) = if is_paused {
                (Icon::Play, words::go_on(), Deed::GoesOn)
            } else {
                (Icon::Pause, words::pause(), Deed::Pauses)
            };

            groups.push(vec![
                entry(sign, name, Message::Does(who, deed)),
                entry(
                    Icon::Prohibited,
                    words::end(),
                    Message::AsksToEnd(victim.clone()),
                ),
            ]);
        }

        groups
    })
}

fn command_of(process: &Process) -> String {
    if process.command.is_empty() {
        process.name.to_string()
    } else {
        process.command.join(" ")
    }
}

pub fn details(app: &Tasks, process: &Process, ground: Ground) -> View {
    let who = process.who;
    let command = command_of(process);
    let is_own = !app.is_of_another(process);

    let can_be_signalled = is_own || who.pid > 1;

    let does = |deed| can_be_signalled.then_some(Message::Does(who, deed));
    let is_paused = is_paused(process);

    let priorities = [
        (words::high(), -5),
        (words::normal(), 0),
        (words::low(), 10),
        (words::lowest(), 19),
    ]
    .into_iter()
    .map(|(name, nice)| {
        let sign = match (name == priority_told(process), is_own) {
            (true, _) => Icon::Check,
            (false, true) => Icon::Blank,
            (false, false) => Icon::Lock,
        };

        entry(sign, name, Message::Does(who, Deed::Gives(nice)))
    })
    .collect();
    let priority = if can_be_signalled {
        drops(priority_told(process), vec![priorities])
    } else {
        small(priority_told(process), Tone::Plain)
    };

    let told = Element::no_taller_than(
        TALLEST_COMMAND,
        "command-told",
        Element::prose(command.clone(), Tone::Plain),
    );
    let first = Element::row(vec![
        fill("command", told),
        Element::bar_button(Icon::Copy, Some(Message::Copies(command))).told(common::copy()),
    ]);
    let mut second = vec![
        small(words::priority(), Tone::Faint),
        priority,
        threads_button(app, process),
        Element::Spread,
    ];
    let pauses_sign = match (is_own, is_paused) {
        (false, _) => Icon::Lock,
        (true, true) => Icon::Play,
        (true, false) => Icon::Pause,
    };
    let ends =
        can_be_signalled.then(|| Message::AsksToEnd(victim_of_a_process(process, app.seen.person)));

    let buttons = vec![
        button(
            Some(pauses_sign),
            if is_paused {
                words::go_on()
            } else {
                words::pause()
            },
            does(if is_paused {
                Deed::GoesOn
            } else {
                Deed::Pauses
            }),
        ),
        if is_own {
            dangerous("end-process", words::end(), ends)
        } else {
            dangerous_with_the_password("end-process", words::end(), ends)
        },
    ];
    let mut rows = if has_room(app, ROOM_FOR_ONE_ROW) {
        second.extend(buttons);
        vec![first, Element::row(second)]
    } else {
        vec![first, Element::row(second), at_the_end(buttons)]
    };

    rows.extend(
        app.threads
            .as_ref()
            .filter(|watched| watched.who == who)
            .map(|watched| threads(app, watched)),
    );

    Area {
        ground,
        around: (14.0, 8.0),
        ..Area::of("details", Element::Several(Way::Close, rows))
    }
    .into()
}

fn threads_button(app: &Tasks, process: &Process) -> View {
    let is_open = app.opened_threads == Some(process.who);

    Element::BarButton(BarButton {
        icon: Some(if is_open { Icon::Above } else { Icon::Below }),
        swatch: None,
        text: words::threads_count(u64::from(process.threads)),
        is_chosen: is_open,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means: Some(Message::ShowsTheThreads(process.who)),
        menu: None,
    })
}

fn threads(app: &Tasks, watched: &Watched) -> View {
    const TALL: f32 = 22.0;
    const SHARE_OF_THE_WINDOW: f32 = 0.2;
    const LEAST_AND_MOST: (f32, f32) = (66.0, 242.0);
    const BESIDE_A_BAR: f32 = 10.0;

    let state_wide = app.grown_by_the_text(if has_room(app, ROOM_FOR_ONE_ROW) {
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
        cell(
            Resource::Processor.name().to_owned(),
            share_wide,
            Tone::Faint,
            true,
        ),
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
                    cell(share, share_wide, Tone::Plain, false),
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
    let (least, most) = LEAST_AND_MOST;

    let tallest = (app.height * SHARE_OF_THE_WINDOW).clamp(least, most);

    let room_of_the_heads = Room {
        before: 0.0,
        after: if watched.threads.len() as f32 * TALL > tallest {
            BESIDE_A_BAR
        } else {
            0.0
        },
        above: 0.0,
        below: 0.0,
    };

    Element::stacked(vec![
        Element::with_room(room_of_the_heads, heads),
        Element::no_taller_than(tallest, format!("threads:{}", watched.who.pid), list),
    ])
}

fn state_told(state: State) -> &'static str {
    match state {
        State::Runs => words::thread_runs(),
        State::Rests => words::thread_waits(),
        State::WaitsForADisk => words::thread_waits_for_a_drive(),
        State::IsPaused => words::thread_paused(),
        State::HasEnded => words::thread_ended(),
    }
}

fn named(process: &Process) -> String {
    let name = called(process);

    if is_paused(process) {
        format!("{name} \u{b7} {}", words::paused())
    } else {
        name
    }
}

fn person_told(app: &Tasks, process: &Process) -> String {
    if process.person == app.seen.person {
        words::you().to_owned()
    } else {
        app.seen.called(process.person)
    }
}

#[cfg(test)]
mod tests {
    use super::{Column, Table};
    use crate::{
        app::{Sort, Tasks},
        naming::Resource,
    };

    const PROCESSOR: Column = Column::Of(Resource::Processor);
    const MEMORY: Column = Column::Of(Resource::Memory);
    const DISK: Column = Column::Of(Resource::Disk);

    fn columns(width: f32, resource: Resource, sort: Sort) -> Vec<Column> {
        let mut app = Tasks::default();

        (app.width, app.resource, app.sort) = (width, resource, sort);
        Table::OfAll.columns(&app)
    }

    #[test]
    fn columns_give_way_in_order_of_worth_as_the_window_narrows() {
        let at = |width| columns(width, Resource::Processor, Sort::By);

        assert_eq!(
            at(1400.0),
            [Column::Number, Column::Person, PROCESSOR, MEMORY, DISK]
        );
        assert_eq!(at(720.0), [Column::Number, PROCESSOR, MEMORY]);
        assert_eq!(at(480.0), [PROCESSOR, MEMORY]);
    }

    #[test]
    fn the_column_that_is_sorted_by_stays_however_narrow_the_window_is() {
        assert_eq!(columns(480.0, Resource::Disk, Sort::By), [PROCESSOR, DISK]);
        assert_eq!(
            columns(480.0, Resource::Disk, Sort::Named),
            [PROCESSOR, MEMORY]
        );
    }
}
