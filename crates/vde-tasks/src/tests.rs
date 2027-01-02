use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_load::{
    Belongs, Drawn, Engine, Flow, Graphics, Key as Led, Load, Machine, Memory, Process, Program,
    State, Thread, Who,
};
use vde_programs::Entry;
use vde_toolkit::{App, Desk, Offscreen, Stepping, config::Settings, widgets::Measure};

use crate::{
    acting::Deed,
    app::{Message, Page, Tasks, victim_of_a_task},
    graph::Curve,
    journal::{Line, Told},
    listing::listed,
    naming::Resource,
    roster::{Group, Key, Pane, Seen, Task, grouped, numbers_of},
    services::{Order, Service, Shown, Standing, Whose},
    threads::Watched,
    words,
};

const GIGABYTE: u64 = 1_000_000_000;

pub fn process(pid: u32, parent: u32, name: &str) -> Process {
    Process {
        who: Who { pid, began: 7 },
        parent,
        person: 1000,
        name: Arc::from(name),
        command: Arc::from([format!("/usr/bin/{name}")]),
        belongs: Arc::default(),
        state: State::Rests,
        nice: 0,
        is_real_time: false,
        threads: 4,
        processor: 0.01,
        memory: 50_000_000,
        disk: None,
        network: None,
        graphics: None,
    }
}

fn of(id: &str, process: Process) -> Process {
    Process {
        belongs: Arc::new(Belongs::Program {
            id: id.to_owned(),
            group: format!("/{id}"),
        }),
        ..process
    }
}

fn entry(id: &str, name: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        ..Entry::of_a_command(name.to_owned(), id.to_owned())
    }
}

fn pane(identifier: &str, app_id: &str, title: &str, process: Option<u32>) -> Pane {
    Pane {
        identifier: identifier.to_owned(),
        title: title.to_owned(),
        app_id: app_id.to_owned(),
        process,
        desk: Some(1),
        is_hung: false,
    }
}

fn programs(processes: Vec<Process>) -> Vec<Program> {
    Load {
        machine: Machine::default(),
        processes,
    }
    .into_programs()
}

fn numbers_in(groups: &[Group], key: &Key) -> Vec<u32> {
    groups
        .iter()
        .find(|group| group.key == *key)
        .map(|group| {
            group
                .processes
                .iter()
                .map(|process| process.who.pid)
                .collect()
        })
        .unwrap_or_default()
}

fn program(id: &str) -> Key {
    Key::Program(id.to_owned())
}

fn task_of(group: Group, entries: &[Entry]) -> Task {
    let name = match &group.key {
        Key::Desktop => words::desktop(),
        Key::System => words::system(),

        Key::Program(id) => entries
            .iter()
            .find(|entry| entry.id == *id)
            .map_or(id.as_str(), |entry| entry.name.as_str()),
    };

    Task {
        name: name.to_owned(),
        picture: None,
        numbers: numbers_of(&group.processes),
        key: group.key,
        panes: group.panes,
        processes: group.processes,
    }
}

pub fn seen(at: Instant, second: u32) -> Seen {
    let wave = |slow: f32| ((second as f32 / slow).sin() + 1.0) / 2.0;
    let using = |process: Process, processor: f32, memory: f64, graphics: f32| Process {
        processor: processor * (0.6 + 0.4 * wave(5.0)),
        memory: (memory * GIGABYTE as f64) as u64,
        disk: Some(Flow {
            inward: f64::from(processor * 60e6 * wave(3.0)),
            outward: f64::from(processor * 20e6),
        }),
        network: Some(Flow {
            inward: f64::from(processor * 40e6 * wave(4.1)),
            outward: f64::from(processor * 2e6),
        }),
        graphics: (graphics > 0.0).then_some(Drawn {
            busy: graphics,
            memory: GIGABYTE / 2,
        }),
        ..process
    };
    let processes = vec![
        using(process(840, 1, "vde-session"), 0.0, 0.01, 0.0),
        using(process(841, 840, "vde-compositor"), 0.02, 0.21, 0.04),
        using(process(902, 1, "pipewire"), 0.004, 0.04, 0.0),
        using(
            of("clipwright", process(3904, 1, "clipwright")),
            0.18,
            3.1,
            0.14,
        ),
        using(of("heron", process(4188, 1, "heron")), 0.02, 0.61, 0.05),
        using(of("heron", process(4302, 4188, "heron")), 0.024, 0.38, 0.0),
        using(of("heron", process(4377, 4188, "heron")), 0.006, 0.21, 0.0),
        using(of("darkroom", process(5120, 1, "darkroom")), 0.04, 1.2, 0.0),
        using(
            of("terminal", process(2210, 1, "terminal")),
            0.001,
            0.06,
            0.0,
        ),
        using(of("terminal", process(2231, 2210, "fish")), 0.0, 0.01, 0.0),
        Process {
            nice: 10,
            ..using(of("terminal", process(6188, 2231, "cc1")), 0.06, 0.18, 0.0)
        },
        using(of("tidepool", process(7001, 1, "tidepool")), 0.0, 0.14, 0.0),
    ];
    let processes: Vec<Process> = processes
        .into_iter()
        .map(|process| {
            if &*process.name == "pipewire" {
                Process {
                    belongs: Arc::new(Belongs::Service("pipewire.service".to_owned())),
                    is_real_time: true,
                    ..process
                }
            } else {
                process
            }
        })
        .collect();
    let whole = numbers_of(&processes);
    let panes = vec![
        pane("1", "clipwright", "Summer by the lake", Some(3904)),
        pane("2", "heron", "Huts above the Arden valley", Some(4188)),
        pane(
            "3",
            "heron",
            "Night trains to the coast, spring timetable and fares for groups",
            Some(4188),
        ),
        pane("4", "darkroom", "Harbour at first light.dng", Some(5120)),
        pane("5", "terminal", "make -j8", Some(2210)),
    ];
    let entries: Vec<Entry> = [
        ("clipwright", "Clipwright"),
        ("heron", "Heron"),
        ("darkroom", "Darkroom"),
        ("terminal", "Terminal"),
        ("tidepool", "Tidepool"),
    ]
    .map(|(id, name)| entry(id, name))
    .into();

    let tasks = grouped(programs(processes), &panes, &entries)
        .into_iter()
        .map(|group| task_of(group, &entries))
        .collect();

    Seen {
        at,
        is_measured: true,
        machine: Machine {
            processor: whole.processor,
            cores: (0..16)
                .map(|core| (0.6 * wave(3.0 + core as f32 * 0.7)).powi(2) + 0.02)
                .collect(),
            memory: Memory {
                used: 9_800_000_000 + (wave(20.0) * 4e8) as u64,
                total: 16 * GIGABYTE,
                ..Memory::default()
            },
            processor_name: Arc::from("Arden 7 8-Core"),
            clock: Some(4_200_000_000),
            warmth: Some(54.0),
            graphics: vec![Graphics {
                name: Arc::from("Lumen RX 76"),
                busy: Some(0.22 * (0.5 + wave(7.0))),
                used: Some(31 * GIGABYTE / 10),
                total: Some(8 * GIGABYTE),
                warmth: Some(43.0),
                clock: Some(2_400_000_000),
                power: Some(64.0),
                engines: vec![
                    (Engine::Drawing, 0.22 * (0.5 + wave(7.0))),
                    (Engine::Video, 0.08),
                    (Engine::Computing, 0.0),
                    (Engine::Copying, 0.01),
                ],
                ..Graphics::default()
            }],
            disk: Flow {
                inward: f64::from(48e6 * wave(2.3)),
                outward: 3e6,
            },
            network: Flow {
                inward: f64::from(3.2e6 * wave(4.1)),
                outward: 2e5,
            },
        },
        tasks,
        on_for: Duration::from_secs(13_200),
        free: Some(312 * GIGABYTE),
        person: 1000,
        people: Arc::default(),
        traffic_trouble: None,
    }
}

pub fn services() -> Vec<Service> {
    let service = |unit: &str, name: &str, standing, begins| Service {
        whose: Whose::Yours,
        unit: format!("{unit}.service"),
        name: name.to_owned(),
        standing,
        since: (standing == Standing::Runs).then_some(1_700_000_000_000_000),
        begins_with_the_session: begins,
    };

    vec![
        service("cast", "Screen sharing", Standing::HasFailed, None),
        service("pipewire", "Sound", Standing::Runs, Some(true)),
        service("tidepool", "Tidepool sync", Standing::Runs, Some(true)),
        service("shares", "Network shares", Standing::Rests, Some(true)),
        service(
            "dbus-broker",
            "D-Bus user message bus",
            Standing::Runs,
            None,
        ),
    ]
}

#[test]
fn a_program_is_one_however_often_it_was_begun_and_its_windows_are_with_it() {
    let entries = [entry("org.example.Heron", "Heron")];
    let twice = |pid, group: &str| Process {
        belongs: Arc::new(Belongs::Program {
            id: "org.example.Heron".to_owned(),
            group: group.to_owned(),
        }),
        ..process(pid, 1, "heron")
    };
    let panes = [
        pane("1", "heron", "One", Some(10)),
        pane("2", "Heron", "Of X11", None),
    ];

    let groups = grouped(
        programs(vec![twice(10, "/a"), twice(20, "/b")]),
        &panes,
        &entries,
    );

    assert_eq!(groups.len(), 1);
    assert_eq!(numbers_in(&groups, &program("org.example.Heron")), [10, 20]);
    assert_eq!(groups[0].panes.len(), 2);
}

#[test]
fn a_program_begun_in_a_terminal_is_told_apart_with_all_below_it() {
    let entries = [entry("terminal", "Terminal"), entry("editor", "Editor")];
    let processes = vec![
        of("terminal", process(10, 1, "terminal")),
        of("terminal", process(11, 10, "fish")),
        of("terminal", process(12, 11, "editor")),
        of("terminal", process(13, 12, "helper")),
        of("terminal", process(14, 11, "make")),
    ];
    let panes = [
        pane("1", "terminal", "fish", Some(10)),
        pane("2", "editor", "A letter", Some(12)),
    ];

    let groups = grouped(programs(processes), &panes, &entries);

    assert_eq!(numbers_in(&groups, &program("terminal")), [10, 11, 14]);
    assert_eq!(numbers_in(&groups, &program("editor")), [12, 13]);
    assert!(groups.iter().all(|group| group.panes.len() == 1));
}

#[test]
fn a_program_that_calls_its_window_otherwise_stays_whole() {
    let entries = [entry("heron", "Heron")];
    let processes = vec![
        of("heron", process(10, 1, "sh")),
        of("heron", process(11, 10, "heron-bin")),
    ];
    let panes = [pane("1", "heron-browser", "A page", Some(11))];

    let groups = grouped(programs(processes), &panes, &entries);

    assert_eq!(groups.len(), 1);
    assert_eq!(numbers_in(&groups, &program("heron")), [10, 11]);
}

#[test]
fn what_is_of_the_desktop_or_the_system_is_no_program_to_be_ended() {
    let seen = seen(Instant::now(), 0);

    for key in [Key::Desktop, Key::System] {
        let task = seen.task(&key).unwrap();

        assert!(!task.processes.is_empty(), "{key:?}");
        assert!(!task.can_be_ended(), "{key:?}");
    }

    assert!(seen.task(&program("heron")).unwrap().can_be_ended());
}

#[test]
fn a_window_whose_process_is_not_known_yet_is_shown_all_the_same() {
    let groups = grouped(Vec::new(), &[pane("1", "heron", "One", Some(10))], &[]);

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].key, program("heron"));
}

#[test]
fn no_process_is_lost_or_counted_twice() {
    let seen = seen(Instant::now(), 3);
    let all: Vec<u32> = seen.processes().map(|process| process.who.pid).collect();
    let apart: HashSet<u32> = all.iter().copied().collect();

    assert_eq!(all.len(), 12);
    assert_eq!(apart.len(), 12);
}

#[test]
fn a_graph_knows_what_was_at_any_moment_and_nothing_of_before_it_began() {
    let moment = |memory| vde_load::Moment {
        memory,
        ..vde_load::Moment::default()
    };
    let past = [
        (Duration::from_secs(30), moment(10.0)),
        (Duration::from_secs(0), moment(20.0)),
    ];
    let curve = Curve::of(&past, Resource::Memory, Duration::from_secs(60));

    assert_eq!(curve.at(0.25), None);
    assert_eq!(curve.at(0.75), Some(15.0));
    assert_eq!(curve.at(1.0), Some(20.0));
    assert_eq!(curve.highest(), 20.0);
}

#[test]
fn a_program_is_kept_together_by_what_the_engine_found() {
    let found = programs(vec![of("heron", process(10, 1, "heron"))]);

    assert_eq!(found[0].key, Led::Group("/heron".to_owned()));
}

#[test]
fn processes_are_listed_by_what_they_use_and_found_by_name_number_and_command() {
    let all = [
        process(1, 0, "init"),
        process(5, 1, "shell"),
        process(9, 5, "make"),
    ];
    let ranks = HashMap::from([(all[2].who, 0), (all[1].who, 1)]);

    let found = |sought: &str| -> Vec<u32> {
        listed(all.iter(), &ranks, sought)
            .into_iter()
            .map(|process| process.who.pid)
            .collect()
    };

    assert_eq!(found(""), [9, 5, 1]);
    assert_eq!(found("MAKE"), [9]);
    assert_eq!(found("5"), [5]);
    assert_eq!(found("/usr/bin"), [9, 5, 1]);
    assert!(found("nothing of it").is_empty());
}

#[test]
fn a_log_is_shown_within_the_window_and_is_given_up_once_it_is_left() {
    let mut app = Tasks::default();
    let mut desk = Desk::default();
    let unit = "tidepool.service".to_owned();

    app.update(Message::ShowsTheLog(Whose::Yours, unit.clone()), &mut desk);

    let opening = app.log.as_ref().unwrap().opening;

    assert_eq!(app.page, Page::Log(Whose::Yours, unit.clone()));
    assert!(app.stays_at_the_end(&format!("log:{opening}")));

    app.update(Message::Goes(Page::Services), &mut desk);

    assert!(app.log.is_none());

    app.update(Message::ShowsTheLog(Whose::Yours, unit), &mut desk);
    app.update(
        Message::Logged(opening, told("of the log that was left")),
        &mut desk,
    );

    assert!(app.log.as_ref().unwrap().is_empty());

    let opening = app.log.as_ref().unwrap().opening;

    app.update(Message::Logged(opening, told("of this log")), &mut desk);

    assert_eq!(app.log.as_ref().unwrap().shown()[0].1.text, "of this log");
}

fn told(text: &str) -> Told {
    Told::Lines(vec![Line {
        at: None,
        from: "standin".into(),
        priority: 6,
        text: text.to_owned(),
    }])
}

#[test]
fn the_threads_of_a_process_are_read_only_while_they_are_seen() {
    let mut app = Tasks::default();
    let mut desk = Desk::default();
    let who = seen(Instant::now(), 0).processes().next().unwrap().who;
    let other = Who { pid: 1, ..who };

    app.update(Message::Goes(Page::Processes), &mut desk);
    app.update(Message::LaysOpen(who), &mut desk);

    assert!(app.threads.is_none());

    app.update(Message::ShowsTheThreads(who), &mut desk);

    assert_eq!(app.threads.as_ref().unwrap().who, who);

    app.update(Message::LaysOpen(other), &mut desk);

    assert!(app.threads.is_none());

    app.update(Message::ShowsTheThreads(other), &mut desk);
    app.update(Message::Goes(Page::Machine), &mut desk);

    assert!(app.threads.is_none());
}

#[test]
fn the_busiest_thread_is_on_top_and_rows_move_only_now_and_then() {
    let mut watched = Watched::of(Who { pid: 0, began: 0 }, Desk::default().post());
    let told = |shares: [f32; 3]| {
        (1..)
            .zip(shares)
            .map(|(number, share)| Thread {
                number,
                name: String::new(),
                state: State::Rests,
                processor: Some(share),
            })
            .collect()
    };
    let order = |watched: &Watched| -> Vec<u32> {
        watched.threads.iter().map(|thread| thread.number).collect()
    };

    watched.hears(told([0.1, 0.3, 0.2]));

    assert_eq!(order(&watched), [2, 3, 1]);

    for _ in 0..4 {
        watched.hears(told([0.9, 0.0, 0.0]));

        assert_eq!(order(&watched), [2, 3, 1]);
    }

    watched.hears(told([0.9, 0.0, 0.0]));

    assert_eq!(order(&watched), [1, 2, 3]);
}

#[test]
fn what_is_another_persons_needs_the_password_and_ones_own_does_not() {
    let mut mixed = seen(Instant::now(), 0);

    let heron = mixed
        .tasks
        .iter_mut()
        .find(|task| task.key == program("heron"))
        .unwrap();

    heron.processes[1].person = 0;

    let victim = victim_of_a_task(mixed.task(&program("heron")).unwrap(), mixed.person);
    let own = victim_of_a_task(mixed.task(&program("darkroom")).unwrap(), mixed.person);

    assert!(victim.is_of_others);
    assert_eq!(victim.processes.len(), 3);
    assert!(!own.is_of_others);
}

#[test]
fn a_service_the_computer_needs_is_offered_no_switch() {
    let service = |whose, unit: &str| Service {
        whose,
        unit: unit.to_owned(),
        name: String::new(),
        standing: Standing::Runs,
        since: None,
        begins_with_the_session: None,
    };

    assert!(!service(Whose::TheSystems, "systemd-logind.service").can_be_turned());
    assert!(!service(Whose::TheSystems, "vde-dm.service").can_be_turned());
    assert!(service(Whose::TheSystems, "cups.service").can_be_turned());
    assert!(!service(Whose::Yours, "dbus-broker.service").can_be_turned());
    assert!(service(Whose::Yours, "pipewire.service").can_be_turned());
}

fn seen_of(processes: Vec<Process>) -> Seen {
    let tasks = grouped(programs(processes), &[], &[])
        .into_iter()
        .map(|group| task_of(group, &[]))
        .collect();

    Seen {
        tasks,
        person: 1000,
        ..Seen::default()
    }
}

fn of_a_service(unit: &str, person: u32, process: Process) -> Process {
    Process {
        belongs: Arc::new(Belongs::Service(unit.to_owned())),
        person,
        ..process
    }
}

pub fn seen_with_others() -> Seen {
    let mut seen = seen_of(vec![
        of_a_service("pipewire.service", 1001, process(30, 1, "pipewire")),
        of_a_service("dbus-broker.service", 1001, process(31, 1, "broker")),
        of_a_service("backup-of-pictures.service", 1002, process(32, 1, "copy")),
    ]);

    seen.people = Arc::new([(1001, "ada".to_owned()), (1002, "ben".to_owned())].into());
    seen
}

#[test]
fn services_of_others_are_listed_with_whose_they_are_and_one_that_was_stopped_stays() {
    let yours = of_a_service("sync.service", 1000, process(20, 1, "sync"));
    let theirs = of_a_service("sync.service", 1001, process(30, 1, "sync"));
    let their_bus = of_a_service("dbus-broker.service", 1001, process(31, 1, "broker"));
    let all_seen = |processes: Vec<Process>| {
        let mut seen = seen_of(processes);

        seen.people = Arc::new([(1001, "ada".to_owned())].into());
        Box::new(seen)
    };
    let mut app = Tasks::default();
    let mut desk = Desk::default();
    let listed = |app: &Tasks| {
        app.services_of_others()
            .into_iter()
            .map(|one| {
                (
                    one.person,
                    one.unit.clone(),
                    one.is_running,
                    one.can_be_turned(),
                )
            })
            .collect::<Vec<_>>()
    };

    app.update(
        Message::Seen(all_seen(vec![yours.clone(), theirs, their_bus.clone()])),
        &mut desk,
    );
    app.update(Message::ShowsTheServices(Shown::OfOthers), &mut desk);

    assert_eq!(
        listed(&app),
        [
            (1001, "dbus-broker.service".to_owned(), true, false),
            (1001, "sync.service".to_owned(), true, true),
        ]
    );

    app.update(
        Message::TurnedAnothers(1001, "sync.service".to_owned(), Order::Stop),
        &mut desk,
    );
    app.update(
        Message::Seen(all_seen(vec![yours.clone(), their_bus])),
        &mut desk,
    );

    assert_eq!(
        listed(&app)[1],
        (1001, "sync.service".to_owned(), false, true)
    );

    app.update(Message::Seen(all_seen(vec![yours])), &mut desk);

    assert!(listed(&app).is_empty());
}

#[test]
fn the_priority_of_what_is_another_persons_is_changed_by_the_helper() {
    let theirs = Process {
        person: 0,
        ..process(7001, 1, "tidepool")
    };
    let who = theirs.who;
    let mut window = Offscreen::of(
        Tasks::default(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.says(Message::Seen(Box::new(seen_of(vec![theirs]))));
    window.says(Message::Does(who, Deed::Gives(10)));

    let is_told = (0..200).any(|_| {
        thread::sleep(Duration::from_millis(5));
        window.hears_what_is_posted();
        format!("{:?}", window.shapes()).contains(words::no_helper())
    });

    assert!(is_told);
}

#[test]
fn the_side_buttons_leave_a_log_and_come_back_to_it() {
    let mut app = Tasks::default();
    let mut desk = Desk::default();
    let log = Page::Log(Whose::Yours, "tidepool.service".to_owned());

    app.update(Message::Goes(Page::Services), &mut desk);
    app.update(Message::Goes(log.clone()), &mut desk);

    for (stepping, page) in [
        (Stepping::Back, Page::Services),
        (Stepping::Back, Page::Machine),
        (Stepping::Forward, Page::Services),
        (Stepping::Forward, log),
    ] {
        app.update(Message::Steps(stepping), &mut desk);

        assert_eq!(app.page, page);
    }
}

fn allowed_to_count() -> Tasks {
    let mut app = Tasks::default();

    app.width = 1400.0;
    app.traffic.is_allowed = true;
    app
}

#[test]
fn the_network_of_apps_is_counted_only_while_it_is_looked_at() {
    let mut desk = Desk::default();

    for page in [Page::Processes, Page::Task(program("heron"))] {
        let mut app = allowed_to_count();

        app.update(Message::Goes(page.clone()), &mut desk);

        assert!(app.traffic.is_asked, "{page:?}");
    }

    let mut app = allowed_to_count();

    app.update(Message::Goes(Page::Services), &mut desk);

    assert!(!app.traffic.is_asked);

    app.update(Message::SortsBy(Resource::Network), &mut desk);

    assert!(app.traffic.is_asked);

    let mut app = allowed_to_count();

    app.traffic.is_allowed = false;
    app.update(Message::Goes(Page::Processes), &mut desk);

    assert!(!app.traffic.is_asked);
}

#[test]
fn a_kernel_that_does_not_count_is_told_of_and_the_column_goes() {
    let mut desk = Desk::default();
    let mut app = allowed_to_count();

    app.update(Message::Goes(Page::Processes), &mut desk);

    assert!(crate::view::shows_the_network_in_the_table(&app));

    app.update(
        Message::Seen(Box::new(Seen {
            traffic_trouble: Some(vde_work::TrafficTrouble::NotCounted),
            ..seen(Instant::now(), 0)
        })),
        &mut desk,
    );

    assert!(!crate::view::shows_the_network_in_the_table(&app));
    assert!(!app.traffic.is_asked);
}

#[test]
fn what_an_app_moved_is_the_sum_of_its_processes_and_its_graph_begins_with_the_counting() {
    let now = Instant::now();
    let mut desk = Desk::default();
    let mut app = allowed_to_count();
    let uncounted = |at| {
        let mut seen = seen(at, 1);

        for process in seen.tasks.iter_mut().flat_map(|task| &mut task.processes) {
            process.network = None;
        }

        seen
    };

    app.update(Message::Seen(Box::new(uncounted(now))), &mut desk);

    for second in 1..=3 {
        let at = now + Duration::from_secs(second);

        app.update(Message::Seen(Box::new(seen(at, 1))), &mut desk);
    }

    let heron = program("heron");
    let task = app.seen.task(&heron).unwrap();
    let flow = task.network().unwrap();
    let moved: f64 = task
        .processes
        .iter()
        .map(|process| process.network.unwrap().inward)
        .sum();

    assert!((flow.inward - moved).abs() < 1.0);
    assert!((task.numbers.network - (flow.inward + flow.outward) as f32).abs() < 1.0);
    assert_eq!(app.past_of(&heron, Resource::Network).len(), 3);
    assert_eq!(app.past_of(&heron, Resource::Memory).len(), 4);
}
