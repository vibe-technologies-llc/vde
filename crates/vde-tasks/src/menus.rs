use std::rc::Rc;

use vde_core::{Chord, Key as Pressed, Modifiers};
use vde_load::Process;
use vde_toolkit::{
    Command, Menus,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    acting::Deed,
    app::{Message, Page, Tasks, is_paused},
    naming::priority_told,
    parts::entry,
    rows::{SYSTEM, Subject},
    words,
};

type Told = fn() -> &'static str;
pub type Groups = Vec<Vec<Entry<Message>>>;

const LOWEST: i32 = 19;

pub fn command_of(process: &Process) -> String {
    if process.command.is_empty() {
        process.name.to_string()
    } else {
        process.command.join(" ")
    }
}

pub fn is_efficient(processes: &[&Process]) -> bool {
    !processes.is_empty() && processes.iter().all(|process| process.nice >= LOWEST)
}

pub fn are_paused(processes: &[&Process]) -> bool {
    !processes.is_empty() && processes.iter().all(|process| is_paused(process))
}

pub fn offered(groups: Groups) -> Menus<Message> {
    Rc::new(move || groups.clone())
}

pub fn of_the_chosen(app: &Tasks) -> Groups {
    match app.acted_on() {
        Some(subject) => of(app, &subject),
        None => of_nothing(app),
    }
}

fn of_nothing(app: &Tasks) -> Groups {
    let runs = entry(Icon::Plus, words::run_new_task(), Message::AsksWhatToRun);
    let mut groups = vec![vec![with_keys(runs, "Ctrl+N")]];

    if matches!(app.page, Page::Processes | Page::Users) {
        groups.push(vec![
            entry(Icon::Down, words::expand_all(), Message::UnfoldsAll(true)),
            entry(Icon::Up, words::collapse_all(), Message::UnfoldsAll(false)),
        ]);
    }

    groups
}

pub fn of(app: &Tasks, subject: &Subject) -> Groups {
    match subject {
        Subject::Band(_) => of_nothing(app),
        Subject::Person(person) => of_a_person(app, *person),
        _ => of_what_runs(app, subject),
    }
}

fn of_a_person(app: &Tasks, person: u32) -> Groups {
    let mut groups = vec![unfolds(app, &Subject::Person(person)).into_iter().collect()];

    if can_be_logged_out(app, person) {
        groups.push(vec![entry(
            Icon::SignOut,
            common::log_out(),
            Message::AsksToLogOut(person),
        )]);
    }

    groups
}

fn unfolds(app: &Tasks, subject: &Subject) -> Option<Entry<Message>> {
    let at = app.rows.place_of(subject)?;

    let (sign, told) = if app.rows.all[at].unfolds? {
        (Icon::Up, words::collapse())
    } else {
        (Icon::Down, words::expand())
    };

    Some(entry(sign, told, Message::Unfolds(subject.clone())))
}

pub fn can_be_logged_out(app: &Tasks, person: u32) -> bool {
    person != SYSTEM
        && (person == app.seen.person || app.people.iter().any(|one| one.person == person))
}

fn of_what_runs(app: &Tasks, subject: &Subject) -> Groups {
    let Some(task) = app.task_of(subject) else {
        return of_nothing(app);
    };
    let processes = app.processes_of(subject);
    let victim = app.victim_of(subject);

    let mut first = Vec::new();

    if !matches!(subject, Subject::Process(_)) {
        let window = match subject {
            Subject::Pane(_, identifier) => Some(identifier.clone()),
            _ => task.panes.first().map(|pane| pane.identifier.clone()),
        };
        let can_be_closed = window.is_some() || victim.is_some();

        first.extend(
            window.map(|identifier| {
                entry(Icon::Open, words::switch_to(), Message::Shows(identifier))
            }),
        );
        first.extend(can_be_closed.then(|| {
            entry(
                Icon::Close,
                common::close(),
                Message::Closes(subject.clone()),
            )
        }));
    }

    let mut second = Vec::new();

    second.extend(unfolds(app, subject));

    if victim.is_some() {
        let (sign, told, deed) = if are_paused(&processes) {
            (Icon::Play, words::go_on(), Deed::GoesOn)
        } else {
            (Icon::Pause, words::pause(), Deed::Pauses)
        };

        second.extend([
            entry(sign, told, Message::Does(subject.clone(), deed)),
            spares(subject, &processes),
            Entry {
                chords: vec![Entry::<Message>::LEADS_ON.to_owned()],
                ..entry(
                    Icon::Sliders,
                    words::priority(),
                    Message::OffersThePriorities(subject.clone()),
                )
            },
        ]);
    }

    let mut third = Vec::new();

    if !processes.is_empty() {
        let copies = entry(
            Icon::Copy,
            words::copy_the_command(),
            Message::CopiesTheCommand(subject.clone()),
        );

        third.extend([
            entry(
                Icon::FolderOpen,
                words::open_file_location(),
                Message::ShowsTheFile(subject.clone()),
            ),
            with_keys(copies, "Ctrl+C"),
        ]);

        if app.page != Page::Details {
            third.push(entry(
                Icon::List,
                words::go_to_details(),
                Message::ShowsInDetails(subject.clone()),
            ));
        }
    }

    if !matches!(app.page, Page::One(_)) {
        let properties = entry(
            Icon::Info,
            words::properties(),
            Message::ShowsTheProperties(subject.clone()),
        );

        third.push(with_keys(properties, "Alt+Enter"));
    }

    let ends = victim.map(|_| {
        let ends = entry(
            Icon::Prohibited,
            words::end(),
            Message::AsksToEnd(subject.clone()),
        );

        with_keys(ends, "Del")
    });

    [first, second, third, ends.into_iter().collect()]
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
}

pub fn spares(subject: &Subject, processes: &[&Process]) -> Entry<Message> {
    let is_efficient = is_efficient(processes);
    let (sign, nice) = if is_efficient {
        (Icon::Check, 0)
    } else {
        (Icon::Leaf, LOWEST)
    };

    entry(
        sign,
        words::efficiency_mode(),
        Message::Does(subject.clone(), Deed::Gives(nice)),
    )
}

pub fn priorities(app: &Tasks, subject: &Subject) -> Groups {
    const ALL: [(Told, i32); 4] = [
        (words::high, -5),
        (words::normal, 0),
        (words::low, 10),
        (words::lowest, LOWEST),
    ];

    let Some(process) = app.main_process_of(subject) else {
        return Vec::new();
    };
    let is_own = !app.is_of_another(process);

    let all = ALL
        .into_iter()
        .map(|(name, nice)| {
            let sign = if name() == priority_told(process) {
                Icon::Check
            } else if is_own && nice >= process.nice {
                Icon::Blank
            } else {
                Icon::Lock
            };

            entry(
                sign,
                name(),
                Message::Does(subject.clone(), Deed::Gives(nice)),
            )
        })
        .collect();

    vec![all]
}

pub fn commands(app: &Tasks) -> Vec<Command<Message>> {
    let Some(subject) = app.acted_on() else {
        return Vec::new();
    };
    let on = |command: Command<Message>, held, key| command.on(Chord::new(held, key));
    let mut all = Vec::new();

    if let Subject::Person(person) = subject {
        if can_be_logged_out(app, person) {
            all.push(Command::new(
                Icon::SignOut,
                common::log_out(),
                Message::AsksToLogOut(person),
            ));
        }

        return all;
    }

    if app.task_of(&subject).is_none() {
        return all;
    }

    if !app.processes_of(&subject).is_empty() {
        all.push(on(
            Command::new(
                Icon::Copy,
                words::copy_the_command(),
                Message::CopiesTheCommand(subject.clone()),
            ),
            Modifiers::CONTROL,
            Pressed::Letter('c'),
        ));
    }

    if let Some(victim) = app.victim_of(&subject) {
        let sign = if victim.is_of_others {
            Icon::Lock
        } else {
            Icon::Prohibited
        };

        all.push(on(
            Command::new(sign, words::end(), Message::AsksToEnd(subject.clone())),
            Modifiers::NONE,
            Pressed::Delete,
        ));
    }

    if app.page.listing().is_some() {
        all.push(on(
            Command::new(
                Icon::Info,
                words::properties(),
                Message::ShowsTheProperties(subject),
            ),
            Modifiers::ALT,
            Pressed::Enter,
        ));
    }

    all
}

fn with_keys(entry: Entry<Message>, keys: &str) -> Entry<Message> {
    Entry {
        chords: vec![keys.to_owned()],
        ..entry
    }
}
