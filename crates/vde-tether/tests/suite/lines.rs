use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_tether::{
    Attention, Event, Power, Powers, Refused,
    words::{Battery, PointerMove, Word},
};

use crate::{
    between::Between,
    sides::{
        Three, clip, computer_again, computer_behind, errand_from, eventually, link, pair, phone,
        phone_from,
    },
};

const SOON: Duration = Duration::from_secs(1);

#[test]
fn a_line_that_was_cut_is_back_within_a_second_and_nobody_notices() {
    let three = Three::paired();

    for round in 0..5 {
        let begun = Instant::now();

        three.between.cut();
        three.phone_tells(link(round));

        assert_eq!(three.computer.hears_link(), round.to_string());
        assert!(begun.elapsed() < SOON, "{:?}", begun.elapsed());
    }

    let was_away = three.phone.waits_for(Duration::ZERO, |event| {
        matches!(event, Event::Away { .. }).then_some(())
    });

    assert_eq!(was_away, None);
}

#[test]
fn after_a_silence_the_line_is_back_within_a_second_once_the_app_says_so() {
    let three = Three::paired();

    three.between.keep_quiet(true);
    thread::sleep(Duration::from_millis(200));
    three.between.cut();
    three.between.refuse(true);
    three.between.keep_quiet(false);
    three.phone.goes_away();
    three.computer.goes_away();
    thread::sleep(Duration::from_secs(1));
    three.between.refuse(false);

    let begun = Instant::now();

    three.phone.engine.look_up();
    three.phone.comes_near();
    three.computer.comes_near();

    assert!(begun.elapsed() < SOON, "{:?}", begun.elapsed());
}

#[test]
fn a_line_that_lies_there_dead_is_found_out_when_the_phone_wakes_up() {
    let three = Three::paired();

    three.between.keep_quiet(true);

    let begun = Instant::now();

    three.phone.engine.look_up();
    thread::sleep(Duration::from_millis(600));
    three.between.cut();
    three.between.keep_quiet(false);
    three.phone_tells(link("awake"));

    assert_eq!(three.computer.hears_link(), "awake");
    assert!(begun.elapsed() < 2 * SOON, "{:?}", begun.elapsed());
}

#[test]
fn every_word_arrives_once_and_in_order_however_often_the_line_breaks() {
    const WORDS: usize = 300;

    let three = Three::paired();

    thread::scope(|scope| {
        scope.spawn(|| {
            for cut in 0..12 {
                three.between.cut_after(700 + 131 * cut);
                thread::sleep(Duration::from_millis(60));
            }
        });

        for number in 0..WORDS {
            three.phone_tells(link(format!("up {number}")));
            three.computer_tells(link(format!("down {number}")));
            thread::sleep(Duration::from_millis(2));
        }
    });

    for number in 0..WORDS {
        assert_eq!(three.computer.hears_link(), format!("up {number}"));
        assert_eq!(three.phone.hears_link(), format!("down {number}"));
    }
}

#[test]
fn what_is_told_while_the_other_is_away_waits_and_what_is_of_the_moment_does_not() {
    let three = Three::paired();
    let computer = three.computer.engine.key();
    let moves = PointerMove { right: 1, down: 1 };
    let battery = |percent| Battery {
        percent,
        is_charging: false,
    };

    three.between.refuse(true);
    three.between.cut();
    three.phone.goes_away();
    three.phone_tells(link("later"));
    three.phone_tells(battery(50));
    three.phone_tells(battery(49));

    assert_eq!(
        three.phone.engine.tell(&computer, moves),
        Err(Refused::Away)
    );

    three.between.refuse(false);
    three.phone.engine.look_up();

    assert_eq!(three.computer.hears_link(), "later");

    let told = three.computer.waits(|event| match event {
        Event::Told {
            word: Word::Battery(battery),
            ..
        } => Some(battery.percent),
        _ => None,
    });

    assert_eq!(told, 49);
}

#[test]
fn a_long_word_arrives_whole() {
    let three = Three::paired();
    let long = "żółw ".repeat(100_000);

    three.phone_tells(clip(&long));

    let came = three.computer.waits(|event| match event {
        Event::Told {
            word: Word::Clip(clip),
            ..
        } => Some(clip.text.as_str().to_owned()),
        _ => None,
    });

    assert_eq!(came, long);
}

#[test]
fn what_is_not_allowed_is_neither_sent_nor_taken() {
    let three = Three::paired();
    let computer = three.computer.engine.key();
    let phone = three.phone.engine.key();
    let may = Powers::all().without(Power::OpenLinks);

    three.between.keep_quiet(true);
    three.computer.engine.allow(&phone, may).unwrap();
    three.phone_tells(link("sent before the phone knew"));
    three.between.keep_quiet(false);

    eventually("the phone knows", || {
        three.phone.engine.tell(&computer, link("no"))
            == Err(Refused::NotAllowed {
                power: Power::OpenLinks,
            })
    });
    three.phone_tells(clip("allowed"));

    let first = three.computer.waits(|event| match event {
        Event::Told { word, .. } => Some(word.clone()),
        _ => None,
    });

    assert_eq!(first, clip("allowed").into());
}

#[test]
fn a_phone_that_was_forgotten_is_told_so_near_or_on_its_return() {
    for is_away in [false, true] {
        let three = Three::paired();
        let phone = three.phone.engine.key();

        if is_away {
            three.between.refuse(true);
            three.between.cut();
            three.computer.goes_away();
        }

        three.computer.engine.forget(&phone).unwrap();
        three.between.refuse(false);
        three.phone.engine.look_up();
        three
            .phone
            .waits(|event| matches!(event, Event::ForgottenBy { .. }).then_some(()));

        assert!(three.phone.engine.known().is_empty());
        assert_eq!(
            three.computer.engine.tell(&phone, link("nobody")),
            Err(Refused::Unknown)
        );
    }
}

#[test]
fn a_computer_that_was_forgotten_learns_it_and_the_two_can_pair_again() {
    let three = Three::paired();

    three
        .phone
        .engine
        .forget(&three.computer.engine.key())
        .unwrap();
    three
        .computer
        .waits(|event| matches!(event, Event::ForgottenBy { .. }).then_some(()));

    assert!(three.computer.engine.known().is_empty());

    pair(&three.phone, &three.computer);
    three.phone_tells(link("again"));

    assert_eq!(three.computer.hears_link(), "again");
}

#[test]
fn the_second_line_of_a_phone_takes_the_place_of_the_first_and_no_word_is_lost() {
    let three = Three::paired();
    let shelf = Arc::clone(&three.phone.shelf);

    three.computer_tells(link("to the first"));

    assert_eq!(three.phone.hears_link(), "to the first");

    let second = phone_from(shelf, "Pocket");

    second.comes_near();
    three.computer_tells(link("to the second"));

    assert_eq!(second.hears_link(), "to the second");

    let was_away = three
        .computer
        .waits_for(Duration::from_millis(500), |event| {
            matches!(event, Event::Away { .. }).then_some(())
        });

    assert_eq!(was_away, None);
}

#[test]
fn an_errand_of_the_phone_goes_beside_its_line_and_moves_nothing() {
    let three = Three::paired();
    let computer = three.computer.engine.key();
    let errand = errand_from(Arc::clone(&three.phone.shelf), 7);

    errand.engine.reach(&computer).unwrap();
    errand.comes_near();
    eventually("the errand knows what is allowed", || {
        errand.engine.tell(&computer, link("shared")).is_ok()
    });

    assert_eq!(three.computer.hears_link(), "shared");

    drop(errand);
    three.computer_tells(link("main"));

    assert_eq!(three.phone.hears_link(), "main");
    assert!(three.phone.engine.is_near(&computer));
}

#[test]
fn a_phone_that_rests_hangs_up_and_is_back_when_it_is_looked_at() {
    let three = Three::paired();

    three.phone.engine.attend(Attention::Resting);
    three.phone.goes_away();
    three.computer.goes_away();
    three.computer_tells(link("for later"));
    thread::sleep(Duration::from_millis(300));

    assert!(!three.phone.engine.is_near(&three.computer.engine.key()));

    three.phone.engine.attend(Attention::Front);

    assert_eq!(three.phone.hears_link(), "for later");
}

#[test]
fn a_computer_that_begins_anew_is_found_again_by_its_phone() {
    let Three {
        phone,
        between,
        computer,
    } = Three::paired();
    let key = computer.engine.key();
    let shelf = Arc::clone(&computer.shelf);

    drop(computer);
    phone.goes_away();

    let computer = computer_again(shelf, &between, "Desk");

    assert_eq!(computer.engine.key(), key);

    phone.comes_near();
    eventually("the phone may tell", || {
        phone.engine.tell(&key, link("hello again")).is_ok()
    });

    assert_eq!(computer.hears_link(), "hello again");
}

#[test]
fn several_phones_and_computers_speak_at_once() {
    let between = [Between::new(), Between::new()];
    let computers = [
        computer_behind(&between[0], "Desk"),
        computer_behind(&between[1], "Couch"),
    ];
    let phones = ["One", "Two", "Three"].map(phone);

    for computer in &computers {
        for phone in &phones {
            pair(phone, computer);
        }
    }

    for (at, phone) in phones.iter().enumerate() {
        for computer in &computers {
            phone.engine.tell(&computer.engine.key(), link(at)).unwrap();

            assert_eq!(computer.hears_link(), at.to_string());
        }
    }
}

#[test]
fn a_new_name_reaches_the_other_side() {
    let three = Three::paired();

    three.computer.engine.rename("Attic");

    eventually("the phone knows the new name", || {
        three.phone.engine.known()[0].name.as_str() == "Attic"
    });
}
