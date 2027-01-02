use std::{
    fs::{self, File},
    io::{self, Read as _, Write as _},
    ops::Deref,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use vde_tether::{
    CarryEnded, Engine, Event, PublicKey, Refused, Sending, TransferId, gathered,
    words::{FileOffer, Refusal, StopReason},
};

use crate::{
    between::Between,
    sides::{Folder, Side, Three, computer_again, eventually, link},
};

pub fn written(path: &Path, bytes: usize, seed: u8) {
    const PIECE: usize = 1 << 20;

    let mut file = File::create(path).unwrap();
    let mut state = u64::from(seed) + 1;
    let mut piece = vec![0; PIECE];

    for at in (0..bytes).step_by(PIECE) {
        for eight in piece.as_chunks_mut::<8>().0 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *eight = state.to_le_bytes();
        }

        file.write_all(&piece[..PIECE.min(bytes - at)]).unwrap();
    }
}

fn are_the_same(one: &Path, other: &Path) -> bool {
    let [mut one, mut other] = [one, other].map(|path| File::open(path).unwrap());
    let [mut here, mut there] = [(); 2].map(|()| vec![0; 1 << 20]);

    loop {
        let length = one.read(&mut here).unwrap();

        if length == 0 {
            return other.read(&mut there).unwrap() == 0;
        }

        if other.read_exact(&mut there[..length]).is_err() || here[..length] != there[..length] {
            return false;
        }
    }
}

pub fn send(from: &Engine, to: &PublicKey, paths: &[impl AsRef<Path>]) -> TransferId {
    let transfer = TransferId::by_chance().unwrap();

    send_as(from, to, paths, transfer).unwrap();
    transfer
}

fn send_as(
    from: &Engine,
    to: &PublicKey,
    paths: &[impl AsRef<Path>],
    transfer: TransferId,
) -> Result<(), Refused> {
    let (items, source) = gathered(paths).unwrap();

    from.send(
        to,
        Sending {
            transfer,
            offered_as: FileOffer::Files,
            items,
            source: Box::new(source),
        },
    )
}

pub fn is_offered<E>(side: &Side<E>, transfer: TransferId) {
    side.waits(|event| {
        matches!(event, Event::Offered { offer, .. } if offer.transfer == transfer).then_some(())
    });
}

pub fn how_it_ended<E>(side: &Side<E>, transfer: TransferId) -> CarryEnded {
    side.waits_for(Duration::from_secs(100), |event| match event {
        Event::CarryEnded {
            transfer: ended,
            how,
            ..
        } if *ended == transfer => Some(how.clone()),
        _ => None,
    })
    .expect("it ends")
}

fn how_both_ended<E>(side: &Side<E>, [first, second]: [TransferId; 2]) -> [CarryEnded; 2] {
    let (mut first_ended, mut second_ended) = (None, None);

    side.waits_for(Duration::from_secs(100), |event| {
        if let Event::CarryEnded { transfer, how, .. } = event {
            if *transfer == first {
                first_ended = Some(how.clone());
            } else if *transfer == second {
                second_ended = Some(how.clone());
            }
        }

        first_ended
            .clone()
            .zip(second_ended.clone())
            .map(<[CarryEnded; 2]>::from)
    })
    .expect("both end")
}

fn has_gone_on<E>(side: &Side<E>, transfer: TransferId, beyond: u64) {
    side.waits(|event| match event {
        Event::Carried {
            transfer: carried,
            bytes,
            ..
        } if *carried == transfer && *bytes > beyond => Some(()),
        _ => None,
    });
}

#[test]
fn files_and_folders_go_both_ways_and_overwrite_nothing() {
    let three = Three::paired();
    let [from, to] = [Folder::new(), Folder::new()];
    let (phone, computer) = (&three.phone, &three.computer);

    fs::create_dir_all(from.path().join("trip/empty")).unwrap();
    written(&from.path().join("trip/one.jpg"), 300_000, 1);
    written(&from.path().join("trip/none.txt"), 0, 2);
    written(&from.path().join("note.txt"), 1000, 3);
    fs::write(to.path().join("note.txt"), "mine").unwrap();

    let paths = ["trip", "note.txt"].map(|name| from.path().join(name));
    let up = send(&phone.engine, &computer.engine.key(), &paths);

    is_offered(computer, up);
    computer.engine.accept_into(up, to.path()).unwrap();

    assert_eq!(
        how_it_ended(computer, up),
        CarryEnded::Arrived {
            names: vec!["note (2).txt".to_owned(), "trip".to_owned()]
        }
    );
    assert_eq!(how_it_ended(phone, up), CarryEnded::Sent);

    let down = send(&computer.engine, &phone.engine.key(), &paths);

    is_offered(phone, down);
    phone.engine.accept_into(down, to.path()).unwrap();

    assert!(matches!(
        how_it_ended(phone, down),
        CarryEnded::Arrived { .. }
    ));
    assert_eq!(how_it_ended(computer, down), CarryEnded::Sent);
    assert_eq!(
        to.names(),
        [
            "note (2).txt",
            "note (3).txt",
            "note.txt",
            "trip",
            "trip (2)"
        ]
    );
    assert_eq!(fs::read(to.path().join("note.txt")).unwrap(), b"mine");
    assert!(to.path().join("trip (2)/empty").is_dir());
    assert!(are_the_same(
        &from.path().join("trip/one.jpg"),
        &to.path().join("trip (2)/one.jpg")
    ));
}

#[test]
fn a_large_file_goes_up_after_ten_cuts_and_arrives_as_it_was() {
    let Three {
        phone,
        between,
        computer,
    } = Three::paired();

    goes_on_after_ten_cuts(&phone, &between, &computer);
}

#[test]
fn a_large_file_comes_down_after_ten_cuts_and_arrives_as_it_was() {
    let Three {
        phone,
        between,
        computer,
    } = Three::paired();

    goes_on_after_ten_cuts(&computer, &between, &phone);
}

fn goes_on_after_ten_cuts<G, T>(giver: &Side<G>, between: &Between, taker: &Side<T>)
where
    G: Deref<Target = Engine>,
    T: Deref<Target = Engine>,
{
    const BYTES: usize = 256 << 20;
    const CUTS: u64 = 10;

    let [from, to] = [Folder::new(), Folder::new()];
    let path = from.path().join("film.mkv");

    written(&path, BYTES, 4);

    let before = between.carried();
    let transfer = send(&giver.engine, &taker.engine.key(), &[&path]);

    is_offered(taker, transfer);
    taker.engine.accept_into(transfer, to.path()).unwrap();

    for cut in 1..=CUTS {
        let at = before + cut * BYTES as u64 / (CUTS + 2);

        between.cut_after(at.saturating_sub(between.carried()).max(1));

        while between.is_going_to_cut() {
            thread::sleep(Duration::from_millis(1));
        }
    }

    let arrived = how_it_ended(taker, transfer);

    assert!(matches!(arrived, CarryEnded::Arrived { .. }), "{arrived:?}");
    assert_eq!(how_it_ended(giver, transfer), CarryEnded::Sent);
    assert_eq!(to.names(), ["film.mkv"]);
    assert!(are_the_same(&path, &to.path().join("film.mkv")));

    let twice = between.carried() - before - BYTES as u64;

    assert!(twice < BYTES as u64 / 3, "{twice} bytes were sent twice");
}

#[test]
fn either_side_calls_a_transfer_off_and_nothing_of_it_is_left() {
    for is_by_the_giver in [true, false] {
        let three = Three::paired();
        let [from, to] = [Folder::new(), Folder::new()];
        let path = from.path().join("film.mkv");

        written(&path, 64 << 20, 5);
        three.between.slow_down_to(8 << 20);

        let (giver, taker) = (&three.phone, &three.computer);

        let transfer = send(&giver.engine, &taker.engine.key(), &[&path]);

        is_offered(taker, transfer);
        taker.engine.accept_into(transfer, to.path()).unwrap();
        has_gone_on(taker, transfer, 100_000);

        let here = CarryEnded::StoppedHere {
            why: StopReason::CalledOff,
        };
        let there = CarryEnded::StoppedByThem {
            why: StopReason::CalledOff,
        };

        if is_by_the_giver {
            giver.engine.call_off(transfer).unwrap();

            assert_eq!(how_it_ended(giver, transfer), here);
            assert_eq!(how_it_ended(taker, transfer), there);
        } else {
            taker.engine.call_off(transfer).unwrap();

            assert_eq!(how_it_ended(taker, transfer), here);
            assert_eq!(how_it_ended(giver, transfer), there);
        }

        eventually("the folder is empty", || to.names().is_empty());
    }
}

#[test]
fn files_are_refused_with_a_reason() {
    let three = Three::paired();
    let from = Folder::new();
    let path = from.path().join("note.txt");

    written(&path, 10, 6);

    let transfer = send(&three.phone.engine, &three.computer.engine.key(), &[&path]);

    is_offered(&three.computer, transfer);
    three
        .computer
        .engine
        .refuse(transfer, Refusal::ByThePerson)
        .unwrap();

    assert_eq!(
        how_it_ended(&three.phone, transfer),
        CarryEnded::RefusedByThem {
            why: Refusal::ByThePerson
        }
    );
}

#[test]
fn a_file_that_changes_on_its_way_is_not_passed_off_as_whole() {
    let three = Three::paired();
    let [from, to] = [Folder::new(), Folder::new()];
    let path = from.path().join("log.txt");

    written(&path, 32 << 20, 7);
    three.between.slow_down_to(8 << 20);

    let transfer = send(&three.phone.engine, &three.computer.engine.key(), &[&path]);

    is_offered(&three.computer, transfer);
    three
        .computer
        .engine
        .accept_into(transfer, to.path())
        .unwrap();
    has_gone_on(&three.computer, transfer, 100_000);
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(1 << 20)
        .unwrap();

    assert!(matches!(
        how_it_ended(&three.phone, transfer),
        CarryEnded::StoppedHere { .. }
    ));
    assert!(matches!(
        how_it_ended(&three.computer, transfer),
        CarryEnded::StoppedByThem { .. }
    ));

    eventually("the folder is empty", || to.names().is_empty());
}

#[test]
fn a_computer_that_begins_anew_goes_on_where_the_file_stood() -> io::Result<()> {
    const BYTES: usize = 48 << 20;

    let Three {
        phone,
        between,
        computer,
    } = Three::paired();
    let [from, to] = [Folder::new(), Folder::new()];
    let path = from.path().join("film.mkv");

    written(&path, BYTES, 8);
    between.slow_down_to(48 << 20);

    let before = between.carried();
    let transfer = send(&phone.engine, &computer.engine.key(), &[&path]);

    is_offered(&computer, transfer);
    computer.engine.accept_into(transfer, to.path()).unwrap();
    has_gone_on(&computer, transfer, BYTES as u64 / 2);

    let shelf = computer.shelf.clone();

    drop(computer);

    let computer = computer_again(shelf, &between, "Desk");

    is_offered(&computer, transfer);
    computer.engine.accept_into(transfer, to.path()).unwrap();

    assert!(matches!(
        how_it_ended(&computer, transfer),
        CarryEnded::Arrived { .. }
    ));
    assert_eq!(how_it_ended(&phone, transfer), CarryEnded::Sent);
    assert!(are_the_same(&path, &to.path().join("film.mkv")));
    assert!(between.carried() - before < BYTES as u64 * 5 / 4);
    Ok(())
}

#[test]
fn a_word_passes_a_file_by() {
    let three = Three::paired();
    let [from, to] = [Folder::new(), Folder::new()];
    let path = from.path().join("film.mkv");

    written(&path, 200 << 20, 9);

    let transfer = send(&three.phone.engine, &three.computer.engine.key(), &[&path]);

    is_offered(&three.computer, transfer);
    three
        .computer
        .engine
        .accept_into(transfer, to.path())
        .unwrap();
    has_gone_on(&three.computer, transfer, 1);

    let mut took: Vec<Duration> = (0..20)
        .map(|number| {
            let begun = Instant::now();

            three.phone_tells(link(number));
            three.computer.hears_link();
            begun.elapsed()
        })
        .collect();

    took.sort();

    assert!(took[10] < Duration::from_millis(20), "{took:?}");

    three.phone.engine.call_off(transfer).unwrap();
}

#[test]
fn two_transfers_of_the_same_name_at_once_both_arrive_whole() {
    let three = Three::paired();
    let [from_one, from_two, to] = [Folder::new(), Folder::new(), Folder::new()];
    let one = from_one.path().join("same.bin");
    let two = from_two.path().join("same.bin");

    written(&one, 4 << 20, 10);
    written(&two, 4 << 20, 11);

    let first = send(&three.phone.engine, &three.computer.engine.key(), &[&one]);
    let second = send(&three.phone.engine, &three.computer.engine.key(), &[&two]);

    is_offered(&three.computer, first);
    is_offered(&three.computer, second);
    three.computer.engine.accept_into(first, to.path()).unwrap();
    three
        .computer
        .engine
        .accept_into(second, to.path())
        .unwrap();

    let arrived = how_both_ended(&three.computer, [first, second]);
    let sent = how_both_ended(&three.phone, [first, second]);

    assert!(matches!(
        arrived,
        [CarryEnded::Arrived { .. }, CarryEnded::Arrived { .. }]
    ));
    assert_eq!(sent, [CarryEnded::Sent, CarryEnded::Sent]);
    assert_eq!(to.names(), ["same (2).bin", "same.bin"]);

    let landed_one = to.path().join("same.bin");
    let landed_two = to.path().join("same (2).bin");

    assert!(
        (are_the_same(&one, &landed_one) && are_the_same(&two, &landed_two))
            || (are_the_same(&one, &landed_two) && are_the_same(&two, &landed_one))
    );
}
