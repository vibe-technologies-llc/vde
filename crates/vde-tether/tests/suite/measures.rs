use std::{
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_tether::{
    Attention, CarryEnded, Pace, Settings,
    words::{Kind, PointerMove},
};

use crate::{
    between::Between,
    files::{how_it_ended, is_offered, send, written},
    sides::{Folder, Side, Three, computer_behind, computer_with, link, pair, phone, settings},
};

const A_SECOND_OF_TICKS: f64 = 100.0;

fn cpu_seconds() -> f64 {
    let stat = fs::read_to_string("/proc/self/stat").unwrap();
    let (_, after_the_name) = stat.rsplit_once(')').unwrap();

    after_the_name
        .split_whitespace()
        .skip(11)
        .take(2)
        .map(|ticks| ticks.parse::<f64>().unwrap())
        .sum::<f64>()
        / A_SECOND_OF_TICKS
}

fn told(what: &str, mut took: Vec<Duration>) {
    took.sort();
    println!(
        "{what}: half within {:?}, nine of ten within {:?}, the longest {:?}",
        took[took.len() / 2],
        took[took.len() * 9 / 10],
        took[took.len() - 1]
    );
}

fn beside_each_other() -> (Side<vde_tether::Phone>, Side<vde_tether::Computer>) {
    let computer = computer_with(
        Arc::default(),
        Settings {
            places: None,
            ..settings("Desk", Kind::Computer)
        },
    );
    let phone = phone("Pocket");

    pair(&phone, &computer);
    (phone, computer)
}

#[test]
#[ignore = "it measures, and wants a release build"]
fn how_fast_a_file_goes() {
    const BYTES: usize = 2 << 30;

    let (phone, computer) = beside_each_other();
    let [from, to] = [Folder::new(), Folder::new()];
    let path = from.path().join("film.mkv");

    written(&path, BYTES, 1);

    let cpu = cpu_seconds();
    let begun = Instant::now();
    let transfer = send(&phone.engine, &computer.engine.key(), &[&path]);

    is_offered(&computer, transfer);
    computer.engine.accept_into(transfer, to.path()).unwrap();

    assert!(matches!(
        how_it_ended(&computer, transfer),
        CarryEnded::Arrived { .. }
    ));

    let (took, cpu) = (begun.elapsed().as_secs_f64(), cpu_seconds() - cpu);
    let gigabytes = BYTES as f64 / 1e9;

    println!(
        "{:.2} GB/s, {:.2} s of a core for a GB on both sides together",
        gigabytes / took,
        cpu / gigabytes
    );
}

#[test]
#[ignore = "it measures, and wants a release build"]
fn how_soon_the_line_is_back() {
    const ROUNDS: usize = 20;

    for is_told in [true, false] {
        let three = Three::paired();
        let took = (0..ROUNDS)
            .map(|round| {
                three.between.refuse(true);
                three.between.cut();
                three.phone.goes_away();
                thread::sleep(Duration::from_millis(200 + 37 * round as u64));
                three.between.refuse(false);

                let begun = Instant::now();

                if is_told {
                    three.phone.engine.look_up();
                }

                three.computer.comes_near();
                three.phone.comes_near();
                begun.elapsed()
            })
            .collect();

        told(
            if is_told {
                "back once the app says the network is"
            } else {
                "back in front, nobody saying so"
            },
            took,
        );
    }
}

#[test]
#[ignore = "it measures, and wants a release build"]
fn how_long_a_word_takes() {
    const SLOWLY: u64 = 12 << 20;

    for (what, slowly, has_a_file) in [
        ("a word on an idle line", 0, false),
        ("a word while a file goes as fast as it can", 0, true),
        ("a word on 100 Mbit/s", SLOWLY, false),
        ("a word while a file fills 100 Mbit/s", SLOWLY, true),
    ] {
        let three = Three::paired();
        let [from, to] = [Folder::new(), Folder::new()];
        let path = from.path().join("film.mkv");

        three.between.slow_down_to(slowly);
        written(&path, 2 << 30, 1);

        if has_a_file {
            let transfer = send(&three.phone.engine, &three.computer.engine.key(), &[&path]);

            is_offered(&three.computer, transfer);
            three
                .computer
                .engine
                .accept_into(transfer, to.path())
                .unwrap();
            thread::sleep(Duration::from_millis(100));
        }

        let took = (0..100)
            .map(|number| {
                let begun = Instant::now();

                three.phone_tells(link(number));
                three.computer.hears_link();
                thread::sleep(Duration::from_millis(5));
                begun.elapsed() - Duration::from_millis(5)
            })
            .collect();

        told(what, took);
    }
}

#[test]
#[ignore = "it measures, and wants a release build"]
fn what_an_idle_line_costs() {
    const AN_HOUR: f64 = 3600.0;
    const WATCHED: Duration = Duration::from_secs(15);

    for (what, attention, usual) in [
        ("in front", Attention::Front, Pace::QUICK),
        ("behind", Attention::Behind, Pace::SLOW),
    ] {
        let pace = Pace {
            every: Duration::from_millis(500),
            patience: Duration::from_secs(5),
        };
        let between = Between::new();
        let computer = computer_behind(&between, "Desk");
        let phone = crate::sides::phone_with(Settings {
            quick: pace,
            slow: pace,
            ..settings("Pocket", Kind::Phone)
        });

        pair(&phone, &computer);
        phone.engine.attend(attention);
        thread::sleep(Duration::from_secs(1));

        let before = between.carried();

        thread::sleep(WATCHED);

        let beats = WATCHED.as_secs_f64() / pace.every.as_secs_f64();
        let of_one = (between.carried() - before) as f64 / beats;
        let of_an_hour = AN_HOUR / usual.every.as_secs_f64();

        println!(
            "{what}: a beat and its answer are {of_one:.0} bytes, {:.1} kB an hour",
            of_one * of_an_hour / 1000.0
        );
    }
}

#[test]
#[ignore = "it measures, and wants a release build"]
fn how_soon_a_pointer_moves() {
    let three = Three::paired();
    let took = (0..500)
        .map(|_| {
            let begun = Instant::now();

            three.phone_tells(PointerMove { right: 1, down: 0 });
            three
                .computer
                .waits(|event| matches!(event, vde_tether::Event::Told { .. }).then_some(()));
            begun.elapsed()
        })
        .collect();

    told("a move of the pointer", took);
}
