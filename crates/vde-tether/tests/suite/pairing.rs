use std::{net::SocketAddr, sync::Arc, time::Duration};

use vde_tether::{
    Code, CodeEnded, Computer, Event, NotPaired, OneTimeSecret, Phone, PublicKey, Settings,
    words::Kind,
};

use crate::{
    between::Between,
    sides::{
        Side, code_of, computer_behind, computer_with, link, pair, phone, phone_with, settings,
    },
};

fn why_not(phone: &Side<Phone>) -> NotPaired {
    phone.waits(|event| match event {
        Event::NotPaired { why } => Some(*why),
        _ => None,
    })
}

fn how_it_ended(computer: &Side<Computer>) -> CodeEnded {
    computer.waits(|event| match event {
        Event::CodeEnded { why } => Some(*why),
        _ => None,
    })
}

fn computer_whose_codes_live(lives: Duration) -> Side<Computer> {
    computer_with(
        Arc::default(),
        Settings {
            places: None,
            code_lives: lives,
            ..settings("Desk", Kind::Computer)
        },
    )
}

fn here(code: Code, port: u16) -> Code {
    let here: SocketAddr = ([127, 0, 0, 1], port).into();

    Code {
        addresses: vde_tether::Few::first([here.ip()]),
        port: here.port(),
        ..code
    }
}

#[test]
fn as_soon_as_the_computer_is_near_the_phone_knows_what_it_allows() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let phone = phone("Pocket");

    phone.engine.pair(code_of(&computer));

    let allows = phone.waits(|event| match event {
        Event::Near { other, .. } => phone
            .engine
            .known()
            .into_iter()
            .find(|known| known.key == *other)
            .map(|known| known.allows),
        _ => None,
    });

    assert_eq!(allows, settings("Desk", Kind::Computer).may);
}

#[test]
fn a_phone_and_a_computer_know_each_other_after_one_code() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let phone = phone("Pocket");

    between.write_down();
    pair(&phone, &computer);

    let [desk] = &phone.engine.known()[..] else {
        panic!("the phone knows one computer");
    };
    let [pocket] = &computer.engine.known()[..] else {
        panic!("the computer knows one phone");
    };

    assert_eq!(desk.key, computer.engine.key());
    assert_eq!(pocket.key, phone.engine.key());
    assert_eq!((desk.name.as_str(), desk.kind), ("Desk", Kind::Computer));
    assert_eq!((pocket.name.as_str(), pocket.kind), ("Pocket", Kind::Phone));

    phone
        .engine
        .tell(&desk.key, link("https://a.example"))
        .unwrap();

    assert_eq!(computer.hears_link(), "https://a.example");

    for never_in_the_open in [
        &b"Desk"[..],
        b"Pocket",
        pocket.key.bytes(),
        desk.key.bytes(),
    ] {
        assert!(!between.has_seen(never_in_the_open));
    }
}

#[test]
fn one_wrong_secret_ends_the_code_for_everybody() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let code = code_of(&computer);
    let guesser = phone("Guesser");
    let right = phone("Right");

    guesser.engine.pair(Code {
        secret: OneTimeSecret::by_chance().unwrap(),
        ..code.clone()
    });

    assert_eq!(how_it_ended(&computer), CodeEnded::WrongTry);
    assert_eq!(why_not(&guesser), NotPaired::WrongSecret);

    right.engine.pair(code);

    assert_eq!(why_not(&right), NotPaired::CodeIsOver);
    assert!(computer.engine.known().is_empty());
}

#[test]
fn who_has_the_wrong_key_gets_no_answer_and_spends_no_code() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let code = code_of(&computer);
    let stranger = phone("Stranger");
    let right = phone("Right");

    stranger.engine.pair(Code {
        computer: PublicKey::new([9; 32]),
        ..code.clone()
    });

    assert_eq!(why_not(&stranger), NotPaired::OtherComputer);

    right.engine.pair(code);

    assert_eq!(how_it_ended(&computer), CodeEnded::Used);

    right.comes_near();
}

#[test]
fn a_code_pairs_one_phone_and_no_other() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let code = code_of(&computer);
    let [first, second] = ["First", "Second"].map(phone);

    first.engine.pair(code.clone());
    first.comes_near();
    second.engine.pair(code);

    assert_eq!(why_not(&second), NotPaired::CodeIsUsed);
    assert_eq!(computer.engine.known().len(), 1);
    assert!(first.engine.is_near(&computer.engine.key()));
}

#[test]
fn a_code_is_over_after_its_time_or_when_it_is_taken_back() {
    let computer = computer_whose_codes_live(Duration::from_millis(200));
    let phone = phone("Pocket");
    let code = here(code_of(&computer), computer.engine.port());

    assert_eq!(how_it_ended(&computer), CodeEnded::TooOld);

    phone.engine.pair(code);

    assert_eq!(why_not(&phone), NotPaired::CodeIsOver);

    let computer = computer_whose_codes_live(Duration::from_mins(2));
    let code = here(code_of(&computer), computer.engine.port());

    computer.engine.take_invitation_back();

    assert_eq!(how_it_ended(&computer), CodeEnded::TakenBack);

    phone.engine.pair(code);

    assert_eq!(why_not(&phone), NotPaired::CodeIsOver);
}

#[test]
fn nobody_answers_and_the_phone_says_so_or_is_called_off() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let code = code_of(&computer);
    let phone = phone("Pocket");

    between.keep_quiet(true);
    phone.engine.pair(code);
    phone.engine.call_pairing_off();

    assert_eq!(why_not(&phone), NotPaired::CalledOff);
}

#[test]
fn a_line_that_breaks_at_any_moment_of_pairing_does_not_spoil_the_code() {
    for bytes in [1, 60, 100, 200, 300, 400] {
        let between = Between::new();
        let computer = computer_behind(&between, "Desk");
        let phone = phone("Pocket");

        between.cut_after(bytes);
        pair(&phone, &computer);

        assert!(!between.is_going_to_cut(), "{bytes}");
        assert_eq!(computer.engine.known().len(), 1);
        assert_eq!(phone.engine.known().len(), 1);
    }
}

#[test]
fn who_stands_in_between_and_changes_a_byte_pairs_nobody() {
    for bytes in [3, 20, 80, 150, 180] {
        let between = Between::new();
        let computer = computer_behind(&between, "Desk");
        let phone = phone("Pocket");

        between.spoil_after(bytes);
        phone.engine.pair(code_of(&computer));

        let paired = phone.waits(|event| match event {
            Event::Paired { other } => Some(Some(other.key)),
            Event::NotPaired { .. } => Some(None),
            _ => None,
        });

        match paired {
            Some(key) => assert_eq!(key, computer.engine.key()),
            None => assert!(computer.engine.known().is_empty(), "{bytes}"),
        }
    }
}

#[test]
fn a_phone_paired_again_stays_one_phone() {
    let between = Between::new();
    let computer = computer_behind(&between, "Desk");
    let phone = phone("Pocket");

    pair(&phone, &computer);
    phone.engine.pair(code_of(&computer));
    computer.waits(|event| matches!(event, Event::Paired { .. }).then_some(()));

    phone
        .engine
        .tell(&computer.engine.key(), link("still here"))
        .unwrap();

    assert_eq!(computer.hears_link(), "still here");
    assert_eq!(computer.engine.known().len(), 1);
    assert_eq!(phone.engine.known().len(), 1);
}

#[test]
#[ignore = "it needs a network that carries multicast"]
fn a_computer_is_found_by_what_it_announces() {
    let computer = computer_with(
        Arc::default(),
        Settings {
            places: None,
            is_on_the_network: true,
            ..settings("Desk", Kind::Computer)
        },
    );
    let phone = phone_with(Settings {
        is_on_the_network: true,
        ..settings("Pocket", Kind::Phone)
    });

    phone.engine.pair(Code {
        addresses: vde_tether::Few::default(),
        ..code_of(&computer)
    });
    phone.comes_near();

    assert!(phone.engine.is_near(&computer.engine.key()));
}
