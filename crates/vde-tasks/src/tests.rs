use std::{
    collections::HashSet,
    fs,
    process::{Child, Command},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_load::{
    Belongs, Drawn, Drive, Engine, Flow, Graphics, Key as Led, Link, Load, Machine, Memory, Moment,
    Process, Program, State, Thread, Wants, Who,
};
use vde_programs::Entry;
use vde_toolkit::{
    App, Desk, Offscreen, Pick, Stepping,
    config::Settings,
    widgets::{Measure, Shape},
};

use crate::{
    acting::Deed,
    app::{Message, Page, Tasks},
    graph::{Stretch, curve_of},
    journal::{Line, Told},
    menus,
    naming::{Resource, called, kind_of},
    people::SignedIn,
    roster::{Group, Key, Pane, Seen, Task, grouped, numbers_of},
    rows::{Band, SYSTEM, Sort, Subject, What},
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
        processes,
        ..Load::default()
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
        using(a_part_of_heron(4302, "renderer"), 0.024, 0.38, 0.0),
        using(a_part_of_heron(4377, "gpu-process"), 0.006, 0.21, 0.01),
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
                cached: 4 * GIGABYTE,
                swap: 8 * GIGABYTE,
                swapped: GIGABYTE / 5,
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
            drives: vec![
                Drive {
                    id: Arc::from("nvme0n1"),
                    name: Arc::from("Kestrel 990"),
                    size: 1000 * GIGABYTE,
                    flow: Flow {
                        inward: f64::from(48e6 * wave(2.3)),
                        outward: f64::from(9e6 * wave(3.1)),
                    },
                    busy: 0.12,
                    free: Some(588 * GIGABYTE),
                },
                Drive {
                    id: Arc::from("sda"),
                    name: Arc::from("Harbour drive"),
                    size: 4000 * GIGABYTE,
                    free: Some(1200 * GIGABYTE),
                    ..Drive::default()
                },
            ],
            links: vec![Link {
                id: Arc::from("enp5s0"),
                is_wireless: false,
                megabits: Some(2500),
                flow: Flow {
                    inward: f64::from(3.2e6 * wave(4.1)),
                    outward: f64::from(4e5 * wave(2.1)),
                },
            }],
        },
        tasks,
        on_for: Duration::from_secs(13_200),
        person: 1000,
        people: Arc::new([(1000, "mara".to_owned())].into()),
        wants: Wants::EVERYTHING,
        traffic_trouble: None,
    }
}

fn a_part_of_heron(pid: u32, kind: &str) -> Process {
    let whole = of("heron", process(pid, 4188, "heron"));

    Process {
        command: Arc::from(["/usr/bin/heron".to_owned(), format!("--type={kind}")]),
        ..whole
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
    let moment = |memory| Moment {
        memory,
        ..Moment::default()
    };
    let past = [
        (Duration::from_secs(30), moment(10.0)),
        (Duration::from_secs(0), moment(20.0)),
    ];
    let stretch = Stretch::of(60.0, Duration::from_secs(60));

    let curve = curve_of(&past, stretch, |moment| moment.memory);

    assert_eq!(curve.at(0.25), None);
    assert!(
        curve
            .at(0.75)
            .is_some_and(|memory| (10.0..20.0).contains(&memory))
    );
    assert_eq!(curve.at(1.0), Some(20.0));
    assert_eq!(curve.highest(), 20.0);
}

#[test]
fn a_program_is_kept_together_by_what_the_engine_found() {
    let found = programs(vec![of("heron", process(10, 1, "heron"))]);

    assert_eq!(found[0].key, Led::Group("/heron".to_owned()));
}

fn opened(page: Page) -> Offscreen<Tasks> {
    let mut window = Offscreen::of(
        Tasks::default(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.app_mut().traffic.is_allowed = true;
    window.is_sized(1100, 900);
    window.says(Message::Seen(Box::new(seen(Instant::now(), 3))));
    window.says(Message::Goes(page));
    window
}

fn listed(app: &Tasks) -> Vec<String> {
    let seen = &app.rows.seen;

    app.rows
        .all
        .iter()
        .map(|row| match row.what {
            What::Band(Band::Apps, count) => format!("Apps {count}"),
            What::Band(Band::Background, count) => format!("Background {count}"),
            What::Task(at) => seen.tasks[at].name.clone(),
            What::Pane(at, pane) => format!("  {}", seen.tasks[at].panes[pane].title),

            What::Process(at, process) => {
                format!("  {}", seen.tasks[at].processes[process].who.pid)
            }

            What::Person(person) => seen.called(person),
            What::Part(_, at) => format!("  {}", seen.tasks[at].name),
        })
        .collect()
}

fn drawn_in(window: &Offscreen<Tasks>) -> Vec<String> {
    window
        .shapes()
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { text, .. } => Some(text.as_str().to_owned()),
            _ => None,
        })
        .collect()
}

fn places_of(window: &Offscreen<Tasks>, told: &str) -> Vec<(f32, f32)> {
    window
        .shapes()
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text.as_str() == told => Some((*x, *y)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_column_of_the_details_stands_below_its_own_heading() {
    let mut window = opened(Page::Details);

    for wide in [560, 800, 1000, 1400] {
        window.is_sized(wide, 700);

        let [(status, _)] = places_of(&window, words::status())[..] else {
            continue;
        };
        let waiting = places_of(&window, words::thread_waits());

        assert!(!waiting.is_empty(), "{wide}");
        assert!(
            waiting.iter().all(|(x, _)| (x - status).abs() < 1.5),
            "{wide}: {status} {waiting:?}"
        );
    }

    window.is_sized(1000, 700);

    let drawn = drawn_in(&window);

    for heading in [words::number(), words::threads(), words::priority()] {
        assert!(drawn.iter().any(|told| told == heading), "{heading}");
    }
}

#[test]
fn a_narrow_window_still_tells_processor_memory_and_disk() {
    let mut window = opened(Page::Processes);

    window.is_sized(560, 700);

    let drawn = drawn_in(&window);

    for heading in [words::processor(), words::memory(), words::disk()] {
        assert!(drawn.iter().any(|told| told == heading), "{heading}");
    }
}

#[test]
fn services_lie_equally_far_apart_whether_they_have_a_switch_or_not() {
    let mut window = opened(Page::Services);

    window.says(Message::Services(Whose::Yours, services().into()));

    let mut rows: Vec<f32> = services()
        .iter()
        .flat_map(|service| places_of(&window, &service.name))
        .map(|(_, y)| y)
        .collect();

    rows.sort_by(f32::total_cmp);

    let apart: Vec<f32> = rows.windows(2).map(|two| two[1] - two[0]).collect();

    assert_eq!(apart.len(), services().len() - 1);
    assert!(apart.iter().all(|one| *one == apart[0]), "{apart:?}");
}

#[test]
fn a_page_keeps_its_heading_in_place_when_nothing_is_found() {
    for page in [
        Page::Processes,
        Page::Details,
        Page::Startup,
        Page::Services,
    ] {
        let mut window = opened(page.clone());

        let heading = |window: &mut Offscreen<Tasks>| {
            window.shapes().iter().find_map(|shape| match shape {
                Shape::Text { text, y, .. } if text.as_str() == words::run_new_task() => Some(*y),
                _ => None,
            })
        };
        let before = heading(&mut window);

        window.says(Message::Searches("nothing of it".to_owned()));

        assert!(before.is_some(), "{page:?}");
        assert_eq!(heading(&mut window), before, "{page:?}");
    }
}

#[test]
fn processes_are_found_by_name_number_and_command_and_sorted_by_any_column() {
    let mut window = opened(Page::Details);

    let found = |window: &mut Offscreen<Tasks>, sought: &str| {
        window.says(Message::Searches(sought.to_owned()));
        listed(window.app())
            .iter()
            .map(|pid| pid.trim().parse().unwrap())
            .collect::<Vec<u32>>()
    };

    assert_eq!(found(&mut window, "").len(), 12);
    assert_eq!(found(&mut window, "CC1"), [6188]);
    assert_eq!(found(&mut window, "70"), [7001]);
    assert_eq!(found(&mut window, "--type=renderer"), [4302]);
    assert!(found(&mut window, "nothing of it").is_empty());

    window.says(Message::SortsBy(Sort::Number));

    let upwards = found(&mut window, "");

    window.says(Message::SortsBy(Sort::Number));

    let downwards = found(&mut window, "");

    assert!(upwards.is_sorted());
    assert!(downwards.iter().rev().is_sorted());
}

#[test]
fn an_app_unfolds_into_its_windows_and_then_its_processes() {
    let mut window = opened(Page::Processes);

    let closed = listed(window.app());

    assert_eq!(closed[0], "Apps 4");
    assert_eq!(closed[1], "Clipwright");
    assert_eq!(closed[5], "Background 3");
    assert_eq!(closed.len(), 9);

    window.says(Message::Unfolds(Subject::Task(program("heron"))));

    let opened = listed(window.app());
    let at = opened.iter().position(|row| row == "Heron").unwrap();

    assert_eq!(opened[at + 1], "  Huts above the Arden valley");
    assert!(opened[at + 2].starts_with("  Night trains"));
    assert_eq!(opened[at + 3..at + 6], ["  4302", "  4188", "  4377"]);

    window.says(Message::Unfolds(Subject::Band(Band::Apps)));

    assert_eq!(listed(window.app()).len(), 5);
}

#[test]
fn rows_come_up_softly_when_they_unfold_and_are_simply_there_from_then_on() {
    let mut window = opened(Page::Processes);

    window.says(Message::Unfolds(Subject::Task(program("heron"))));

    let heron = window
        .app()
        .rows
        .place_of(&Subject::Task(program("heron")))
        .unwrap();

    assert_eq!(
        window.app().rows_just_unfolded(),
        (heron + 1..heron + 6).collect()
    );

    for second in 1..=2 {
        let later = seen(window.app().seen.at + Duration::from_secs(1), 3);

        assert!(!window.app().rows_just_unfolded().is_empty(), "{second}");

        window.says(Message::Seen(Box::new(later)));
    }

    assert!(window.app().rows_just_unfolded().is_empty());
}

#[test]
fn a_search_lays_open_just_what_it_finds_within_an_app() {
    let mut window = opened(Page::Processes);

    window.says(Message::Searches("4377".to_owned()));

    assert_eq!(listed(window.app()), ["Apps 1", "Heron", "  4377"]);

    window.says(Message::Searches("night trains".to_owned()));

    assert_eq!(listed(window.app()).len(), 3);

    window.says(Message::Searches("hero".to_owned()));

    assert_eq!(listed(window.app()), ["Apps 1", "Heron"]);
}

#[test]
fn a_click_only_chooses_and_the_chosen_row_stays_chosen_wherever_it_goes() {
    let mut window = opened(Page::Processes);
    let heron = Subject::Task(program("heron"));

    let at = window.app().rows.place_of(&heron).unwrap();

    window.says(Message::Picks(Pick::Only(at)));

    assert_eq!(window.app().page, Page::Processes);
    assert_eq!(window.app().chosen, Some(heron.clone()));

    window.says(Message::SortsBy(Sort::Named));
    window.says(Message::SortsBy(Sort::Named));

    let moved = window.app().place_of_the_chosen().unwrap();

    assert_ne!(moved, at);
    assert_eq!(window.app().rows.subject(moved), Some(heron));

    window.says(Message::Picks(Pick::Open(moved)));

    assert_eq!(window.app().page, Page::Task(program("heron")));
}

#[test]
fn the_right_click_offers_what_can_be_done_with_what_is_chosen() {
    let window = opened(Page::Processes);
    let app = window.app();

    let offered = |subject: &Subject| -> Vec<String> {
        menus::of(app, subject)
            .into_iter()
            .flatten()
            .map(|entry| entry.text)
            .collect()
    };
    let heron = offered(&Subject::Task(program("heron")));
    let system = offered(&Subject::Task(Key::System));

    for told in [
        words::switch_to(),
        words::pause(),
        words::efficiency_mode(),
        words::priority(),
        words::open_file_location(),
        words::copy_the_command(),
        words::go_to_details(),
        words::properties(),
        words::end(),
    ] {
        assert!(heron.iter().any(|one| one == told), "{told}");
    }

    assert!(!system.iter().any(|one| one == words::end()));
    assert!(system.iter().any(|one| one == words::properties()));
    assert_eq!(
        offered(&Subject::Band(Band::Apps))[0],
        words::run_new_task()
    );
}

#[test]
fn only_what_a_page_shows_is_read() {
    let mut window = opened(Page::Processes);
    let wants = |window: &mut Offscreen<Tasks>, page: Page| {
        window.says(Message::Goes(page));
        window.app().wants()
    };

    let of_all = wants(&mut window, Page::Processes);
    let details = wants(&mut window, Page::Details);
    let memory = wants(&mut window, Page::Machine(Resource::Memory));
    let disk = wants(&mut window, Page::Machine(Resource::Disk));

    assert!(of_all.memory && of_all.disk && of_all.graphics && !of_all.chip && !of_all.room);
    assert!(details.memory && !details.disk && !details.graphics);
    assert!(memory.memory && !memory.disk && !memory.chip);
    assert!(disk.disk && disk.room && !disk.memory);
    assert!(wants(&mut window, Page::Machine(Resource::Processor)).chip);
    assert_eq!(wants(&mut window, Page::Startup), Wants::default());

    window.is_sized(560, 600);

    let narrow = wants(&mut window, Page::Processes);

    assert!(narrow.processes && !narrow.graphics);
}

#[test]
fn what_is_not_read_keeps_the_list_and_leaves_a_gap_in_the_curves() {
    let now = Instant::now();
    let mut window = opened(Page::Processes);

    window.says(Message::Goes(Page::Startup));
    window.says(Message::Seen(Box::new(Seen {
        tasks: Vec::new(),
        wants: Wants::default(),
        ..seen(now + Duration::from_secs(1), 4)
    })));

    let app = window.app();

    assert_eq!(app.seen.processes().count(), 12);
    assert_eq!(
        app.past
            .of_the_last(Duration::from_secs(60), app.seen.at)
            .len(),
        2
    );
    assert_eq!(
        app.past_of(&program("heron"), Resource::Memory, Duration::from_secs(60))
            .len(),
        1
    );
}

#[test]
fn a_tick_draws_only_the_numbers_that_changed() {
    let mut window = opened(Page::Processes);

    let now = window.app().seen.at;
    let first = window.shapes();
    let mut later = seen(now, 3);

    for (id, processor) in [("heron", 0.3), ("darkroom", 0.2), ("terminal", 0.1)] {
        let task = later
            .tasks
            .iter_mut()
            .find(|task| task.key == program(id))
            .unwrap();

        task.numbers.processor = processor;
    }

    window.says(Message::Seen(Box::new(later)));

    let second = window.shapes();
    let changed = first
        .iter()
        .zip(&second)
        .filter(|(one, other)| one != other)
        .count();

    assert_eq!(first.len(), second.len());
    assert_eq!(changed, 3);
}

#[test]
fn people_are_listed_with_what_they_run_and_logged_out_only_once_it_is_asked() {
    let mut window = opened(Page::Users);
    let mut with_another = seen(Instant::now(), 3);

    with_another.people = Arc::new([(1000, "mara".to_owned()), (1001, "jonas".to_owned())].into());

    for task in &mut with_another.tasks {
        for process in &mut task.processes {
            match &*process.name {
                "tidepool" => process.person = 1001,
                "vde-session" => process.person = 0,
                _ => {}
            }
        }
    }

    window.says(Message::Seen(Box::new(with_another)));
    window.says(Message::SignedIn(Arc::new([SignedIn {
        person: 1001,
        name: "jonas".to_owned(),
        is_locked: true,
    }])));

    let rows = &window.app().rows;
    let people: Vec<Subject> = (0..rows.all.len())
        .filter_map(|at| rows.subject(at))
        .collect();

    assert_eq!(people, [1000, 1001, SYSTEM].map(Subject::Person));
    assert!(drawn_in(&window).contains(&words::signed_in_locked().to_owned()));

    window.says(Message::AsksToLogOut(1001));

    assert!(drawn_in(&window).contains(&words::log_out_title("jonas")));

    window.says(Message::LogsOut(1001));
    window.hears_what_is_posted();

    assert!(drawn_in(&window).contains(&words::not_logged_out().to_owned()));
}

#[test]
fn the_processes_of_a_browser_are_called_by_what_they_do() {
    let told = |name: &str, words: &[&str]| {
        kind_of(&Process {
            command: words.iter().map(ToString::to_string).collect(),
            ..process(7, 1, name)
        })
    };
    let chromium = |kind: &str| told("heron", &["/usr/lib/heron", kind]);

    assert_eq!(told("heron", &["/usr/lib/heron"]), None);
    assert_eq!(chromium("--type=renderer").as_deref(), Some("Web page"));
    assert_eq!(chromium("--type=gpu-process").as_deref(), Some("GPU"));
    assert_eq!(chromium("--type=something").as_deref(), Some("something"));
    assert_eq!(
        told(
            "heron",
            &["heron --type=utility --utility-sub-type=network.mojom.NetworkService --lang=en"]
        )
        .as_deref(),
        Some("Network")
    );
    assert_eq!(
        told(
            "fox",
            &["/usr/lib/fox", "-contentproc", "-childID", "3", "tab"]
        )
        .as_deref(),
        Some("Web page")
    );
    assert_eq!(
        called(&a_part_of_heron(9, "renderer")),
        "heron \u{b7} Web page"
    );
}

struct Sleeper(Child);

impl Sleeper {
    fn new() -> Self {
        Self(Command::new("sleep").arg("600").spawn().unwrap())
    }

    fn told(&self) -> Vec<String> {
        let told = fs::read_to_string(format!("/proc/{}/stat", self.0.id())).unwrap();
        let (_, after) = told.rsplit_once(')').unwrap();

        after.split_ascii_whitespace().map(str::to_owned).collect()
    }

    fn process(&self) -> Process {
        Process {
            who: Who {
                pid: self.0.id(),
                began: self.told()[19].parse().unwrap(),
            },
            person: rustix::process::getuid().as_raw(),
            ..of("sleeper", process(0, 1, "sleep"))
        }
    }

    fn comes_to(&self, place: usize, wanted: &str) -> bool {
        (0..200).any(|_| {
            thread::sleep(Duration::from_millis(5));
            self.told()[place] == wanted
        })
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_process_is_paused_resumed_spared_and_ended() {
    const STATE: usize = 0;
    const NICE: usize = 16;

    let mut sleeper = Sleeper::new();

    let process = sleeper.process();
    let task = Subject::Task(program("sleeper"));
    let mut window = opened(Page::Processes);

    window.says(Message::Seen(Box::new(Seen {
        person: process.person,
        ..seen_of(vec![process])
    })));

    window.says(Message::Does(task.clone(), Deed::Pauses));

    assert!(sleeper.comes_to(STATE, "T"));

    window.says(Message::Does(task.clone(), Deed::GoesOn));

    assert!(sleeper.comes_to(STATE, "S"));

    window.says(Message::Does(task.clone(), Deed::Gives(19)));

    assert!(sleeper.comes_to(NICE, "19"));

    let victim = window.app().victim_of(&task).unwrap();

    window.says(Message::Ends(victim));

    assert!(!sleeper.0.wait().unwrap().success());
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
    let mut window = opened(Page::Task(program("heron")));
    let whose =
        |window: &Offscreen<Tasks>| window.app().threads.as_ref().map(|watched| watched.who.pid);

    assert_eq!(whose(&window), None);

    window.says(Message::ShowsTheThreads(true));

    assert_eq!(whose(&window), Some(4188));

    let tab = Subject::Process(Who {
        pid: 4302,
        began: 7,
    });
    let at = window.app().rows.place_of(&tab).unwrap();

    window.says(Message::Picks(Pick::Only(at)));

    assert_eq!(whose(&window), Some(4302));

    window.says(Message::ShowsTheThreads(false));

    assert_eq!(whose(&window), None);

    window.says(Message::Picks(Pick::Open(at)));

    assert_eq!(whose(&window), Some(4302));

    window.says(Message::GoesBack);

    assert_eq!(window.app().page, Page::Task(program("heron")));
    assert_eq!(whose(&window), None);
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
    let mut window = opened(Page::Processes);
    let mut mixed = seen(Instant::now(), 3);

    let heron = mixed
        .tasks
        .iter_mut()
        .find(|task| task.key == program("heron"))
        .unwrap();

    heron.processes[1].person = 0;
    window.says(Message::Seen(Box::new(mixed)));

    let victim = |id: &str| window.app().victim_of(&Subject::Task(program(id))).unwrap();

    assert!(victim("heron").is_of_others);
    assert_eq!(victim("heron").processes.len(), 3);
    assert!(!victim("darkroom").is_of_others);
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
    window.says(Message::Does(Subject::Process(who), Deed::Gives(10)));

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
        (Stepping::Back, Page::Processes),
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

    app.update(Message::Goes(Page::Machine(Resource::Network)), &mut desk);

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

    assert!(crate::view::columns(&app).contains(&Resource::Network));

    app.update(
        Message::Seen(Box::new(Seen {
            traffic_trouble: Some(vde_work::TrafficTrouble::NotCounted),
            ..seen(Instant::now(), 0)
        })),
        &mut desk,
    );

    assert!(!crate::view::columns(&app).contains(&Resource::Network));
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

    let known = |resource| app.past_of(&heron, resource, Duration::from_secs(60)).len();

    assert_eq!(known(Resource::Network), 3);
    assert_eq!(known(Resource::Memory), 4);
}

pub fn seen_with_many(at: Instant, second: u32) -> Seen {
    const PROGRAMS: u32 = 60;
    const PROCESSES: u32 = 400;

    let wave = |pid: u32| (((second + pid) as f32 / 5.0).sin() + 1.0) / 2.0;
    let processes: Vec<Process> = (0..PROCESSES)
        .map(|nth| {
            let pid = 1000 + nth;
            let is_busy = nth % 20 == 0;
            let id = format!("app-{}", nth % PROGRAMS);

            Process {
                processor: if is_busy { 0.02 * wave(pid) } else { 0.0 },
                memory: 50_000_000 + u64::from(nth) * 100_000,
                disk: Some(Flow::default()),
                network: Some(Flow::default()),
                ..of(&id, process(pid, 1, &id))
            }
        })
        .collect();
    let panes: Vec<Pane> = (0..PROGRAMS / 3)
        .map(|nth| {
            let id = format!("app-{nth}");

            pane(&nth.to_string(), &id, &id, Some(1000 + nth))
        })
        .collect();

    let tasks = grouped(programs(processes), &panes, &[])
        .into_iter()
        .map(|group| task_of(group, &[]))
        .collect();

    Seen {
        tasks,
        ..seen(at, second)
    }
}

#[test]
#[ignore = "times a tick with 400 processes: run with --release and --nocapture"]
fn what_a_tick_with_many_processes_costs() {
    const TICKS: u32 = 120;

    let mut window = Offscreen::of(
        Tasks::default(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );
    let begun = Instant::now();

    window.app_mut().traffic.is_allowed = true;
    window.is_sized(1280, 800);
    window.says(Message::Seen(Box::new(seen_with_many(begun, 0))));
    window.says(Message::Goes(Page::Processes));
    window.shapes();

    let mut took: Vec<(Duration, usize)> = (1..=TICKS)
        .map(|second| {
            let seen = Box::new(seen_with_many(
                begun + Duration::from_secs(second.into()),
                second,
            ));
            let before = window.shapes();
            let began = Instant::now();

            window.says(Message::Seen(seen));

            let after = window.shapes();
            let took = began.elapsed();
            let changed = after
                .iter()
                .zip(&before)
                .filter(|(one, other)| format!("{one:?}") != format!("{other:?}"))
                .count();

            (took, changed)
        })
        .collect();

    took.sort();
    println!(
        "a tick: median {:?}, worst {:?}; {} shapes changed",
        took[took.len() / 2].0,
        took[took.len() - 1].0,
        took[took.len() / 2].1
    );
}

#[test]
fn tasks_pages_pass_the_window_check() {
    for page in [
        Page::Processes,
        Page::Details,
        Page::Startup,
        Page::Users,
        Page::Services,
    ] {
        let mut window = opened(page);

        window.check().assert_clean();
    }
}
