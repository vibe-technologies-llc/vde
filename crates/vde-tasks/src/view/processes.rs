use std::{collections::HashMap, rc::Rc};

use vde_load::{Process, Who};
use vde_toolkit::{
    Area, Choice, Element, Ground, Many, Menus, Room, Tone, Typing, Way, Wide,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};

use super::{AROUND, SIDEBAR};
use crate::{
    acting::Deed,
    app::{Message, Page, SEARCH, Sort, Tasks, is_paused, victim_of_a_process},
    naming::{Resource, called, priority_told},
    parts::{
        View, button, cell, cell_with_a_sign, dangerous, drops, entry, fill, fixed, icon, line,
        picture_of, small, text, title,
    },
    roster::Task,
    tree::Row,
    words,
};

const TALL: f32 = 32.0;
const BESIDE: f32 = 8.0;
const FOLDS: f32 = 18.0;
const FACE: f32 = 18.0;
const NAME_BESIDE_ITS_COMMAND: f32 = 250.0;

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

        self == Self::OfAll && room_beside_the_sidebar(app) >= ROOM_FOR_THE_COMMAND
    }

    fn columns(self, app: &Tasks) -> Vec<Column> {
        const ROOM_FOR_THE_DISK: f32 = 560.0;
        const ROOM_FOR_THE_PERSON: f32 = 760.0;

        let room = room_beside_the_sidebar(app);
        let is_for_all = self == Self::OfAll;

        [
            (Column::Number, true),
            (Column::Person, is_for_all && room >= ROOM_FOR_THE_PERSON),
            (Column::Of(Resource::Processor), true),
            (Column::Of(Resource::Memory), true),
            (Column::Of(Resource::Graphics), app.has_graphics()),
            (Column::Of(Resource::Disk), room >= ROOM_FOR_THE_DISK),
        ]
        .into_iter()
        .filter_map(|(column, is_shown)| is_shown.then_some(column))
        .collect()
    }
}

impl Column {
    const fn wide(self) -> f32 {
        match self {
            Self::Number => 60.0,
            Self::Person => 90.0,
            Self::Of(Resource::Processor) => 92.0,
            Self::Of(Resource::Disk) => 88.0,
            Self::Of(_) => 82.0,
        }
    }
}

pub fn view(app: &Tasks) -> View {
    let all: Vec<&Process> = app.seen.processes().collect();
    let rows = app.rows_among(&all, &app.sought);

    let kinds = [(words::as_a_list(), false), (words::as_a_tree(), true)]
        .map(|(name, is_a_tree)| Choice {
            text: name.to_owned(),
            tone: Tone::Plain,
            means: Message::IsATree(is_a_tree),
        })
        .into();
    let head = Element::row(vec![
        fill("title", title(words::all_processes())),
        fixed(
            "kinds",
            app.grown_by_the_text(132.0),
            Element::Segmented(kinds, Some(usize::from(app.choices.is_a_tree))),
        ),
        fixed(
            "search-room",
            app.grown_by_the_text(230.0),
            Element::Typing(Typing {
                key: SEARCH.to_owned(),
                text: app.sought.clone(),
                unless_typed: words::name_number_or_command().to_owned(),
                icon: Some(Icon::Search),
                takes_the_keys: false,
                is_wide: false,
                selects: None,
                typed: Rc::new(Message::Searches),
                entered: None,
            }),
        ),
    ]);

    let found: HashMap<Who, (&Task, &Process)> = app
        .seen
        .tasks
        .iter()
        .flat_map(|task| {
            task.processes
                .iter()
                .map(move |process| (process.who, (task, process)))
        })
        .collect();
    let made: Rc<[View]> = rows
        .iter()
        .filter_map(|row| {
            let (task, process) = found.get(&row.who)?;

            Some(Element::around(
                BESIDE,
                0.0,
                self::row(app, process, row, Table::OfAll, Some(task)),
            ))
        })
        .collect();
    let count = made.len();

    let list = Element::scrolled(
        "processes",
        Element::Many(Many {
            count,
            wide: None,
            tall: TALL,
            is_a_table: true,
            made: Rc::new(move |at| made.get(at).cloned().unwrap_or(Element::Spread)),
            picks: None,
            naming: None,
        }),
    );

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
        list,
    ];

    column.extend(
        app.laid_open
            .and_then(|who| app.seen.process(who))
            .map(|process| Element::around(AROUND, 8.0, details(app, process, Ground::Card))),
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
            text(words::command(), Size::Small, Tone::Faint, true),
        ));
    } else {
        row.push(name_of_the_names(app));
    }

    row.extend(table.columns(app).into_iter().map(|column| match column {
        Column::Number => fixed(
            "head:number",
            column.wide(),
            cell(words::number().to_owned(), column.wide(), Tone::Faint, true),
        ),

        Column::Person => fixed(
            "head:person",
            column.wide(),
            Element::around(
                12.0,
                0.0,
                text(words::person(), Size::Small, Tone::Faint, true),
            ),
        ),

        Column::Of(resource) => {
            let is_chosen = app.sort == Sort::By && app.resource == resource;

            Area {
                wide: Wide::Fixed(column.wide()),
                means: Some(Message::SortsBy(resource)),
                ..Area::of(
                    format!("head:{resource:?}"),
                    cell_with_a_sign(
                        resource.name().to_owned(),
                        column.wide(),
                        if is_chosen { Tone::Accent } else { Tone::Faint },
                        true,
                        is_chosen.then_some(Icon::Down),
                    ),
                )
            }
            .into()
        }
    }));

    Area {
        around: (AROUND, 0.0),
        least: 30.0,
        ..Area::of("heads", Element::row(row))
    }
    .into()
}

fn room_beside_the_sidebar(app: &Tasks) -> f32 {
    app.width - app.grown_by_the_text(SIDEBAR)
}

fn name_of_the_names(app: &Tasks) -> View {
    let is_chosen = app.sort == Sort::Named;
    let tone = if is_chosen { Tone::Accent } else { Tone::Faint };

    let mut inner = vec![text(words::process(), Size::Small, tone, true)];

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

pub fn row(app: &Tasks, process: &Process, row: &Row, table: Table, task: Option<&Task>) -> View {
    let is_chosen = app.laid_open == Some(process.who);
    let tone = if is_chosen { Tone::Accent } else { Tone::Plain };
    let quiet = if is_chosen { Tone::Accent } else { Tone::Faint };
    let who = process.who;

    let mut inner = Vec::new();

    if app.choices.is_a_tree && app.sought.trim().is_empty() {
        inner.extend(branch(row, quiet));
    }

    inner.extend(task.map(|task| picture_of(task, FACE)));
    inner.push(fill(
        format!("process-name:{who:?}"),
        text(named(process), Size::Plain, tone, false),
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
                small(command_of(process), quiet),
            ),
        ];
    }

    for column in table.columns(app) {
        let wide = column.wide();

        inner.push(match column {
            Column::Number => cell(who.pid.to_string(), wide, quiet, false),

            Column::Person => fixed(
                format!("person:{who:?}"),
                wide,
                Element::around(12.0, 0.0, small(person_told(app, process), quiet)),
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

fn branch(row: &Row, tone: Tone) -> Vec<View> {
    const DEEPER: f32 = 16.0;
    const DEEPEST: usize = 12;

    let who = row.who;
    let mut parts = Vec::new();

    if row.depth > 0 {
        parts.push(fixed(
            format!("deeper:{who:?}"),
            DEEPER * row.depth.min(DEEPEST) as f32,
            Element::gap(1.0),
        ));
    }

    parts.push(if row.has_children {
        let sign = match (row.is_folded, vde_words::spoken().is_leftward()) {
            (false, _) => Icon::Down,
            (true, false) => Icon::Right,
            (true, true) => Icon::Left,
        };

        Area {
            wide: Wide::Fixed(FOLDS),
            means: Some(Message::Folds(who)),
            ..Area::of(format!("folds:{who:?}"), icon(sign, 14.0, tone))
        }
        .into()
    } else {
        fixed(format!("no-folds:{who:?}"), FOLDS, Element::gap(14.0))
    });

    parts
}

fn amount_told(process: &Process, resource: Resource) -> (String, bool) {
    const UNKNOWN: &str = "\u{2013}";

    let amount = match resource {
        Resource::Processor => Some(process.processor),
        Resource::Memory => Some(process.memory as f32),
        Resource::Graphics => process.graphics.map(|drawn| drawn.busy),

        Resource::Disk => process
            .disk
            .map(|moved| (moved.inward + moved.outward) as f32),

        Resource::Network => None,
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
    let victim = victim_of_a_process(process);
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

        if is_own {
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
    let can_be_changed = person_told(app, process) == words::you();

    let does = |deed| can_be_changed.then_some(Message::Does(who, deed));
    let is_paused = is_paused(process);

    let priorities = [
        (words::high(), -5),
        (words::normal(), 0),
        (words::low(), 10),
        (words::lowest(), 19),
    ]
    .into_iter()
    .map(|(name, nice)| {
        let sign = if name == priority_told(process) {
            Icon::Check
        } else {
            Icon::Blank
        };

        entry(sign, name, Message::Does(who, Deed::Gives(nice)))
    })
    .collect();
    let priority = if can_be_changed {
        drops(priority_told(process), vec![priorities])
    } else {
        small(priority_told(process), Tone::Plain)
    };

    let first = Element::row(vec![
        fill("command", Element::prose(command.clone(), Tone::Plain)),
        Element::bar_button(Icon::Copy, Some(Message::Copies(command))).told(common::copy()),
    ]);
    let second = Element::row(vec![
        small(words::priority(), Tone::Faint),
        priority,
        small(
            words::threads_count(u64::from(process.threads)),
            Tone::Faint,
        ),
        Element::Spread,
        button(
            Some(if is_paused { Icon::Play } else { Icon::Pause }),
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
        dangerous(
            "end-process",
            words::end(),
            can_be_changed.then(|| Message::AsksToEnd(victim_of_a_process(process))),
        ),
    ]);

    Area {
        ground,
        around: (14.0, 8.0),
        ..Area::of("details", Element::Several(Way::Close, vec![first, second]))
    }
    .into()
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
        app.seen
            .people
            .get(&process.person)
            .cloned()
            .unwrap_or_else(|| process.person.to_string())
    }
}
