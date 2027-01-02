use vde_bridge::{PhoneError, PhoneEvent, PlayerCommand, Word};

use crate::both::Both;

fn word(event: PhoneEvent) -> Option<Word> {
    match event {
        PhoneEvent::Told { word, .. } => Some(word),
        _ => None,
    }
}

#[test]
fn a_scanned_code_pairs_and_what_was_copied_comes_back_as_an_echo() {
    let mut both = Both::paired();

    both.desk.asks("echo yes");
    both.desk.asks("clipboard ready\\nnow");

    let copied = both.pocket.hears("what was copied", word);

    both.pocket
        .phone
        .tell(
            both.computer,
            Word::Clipboard {
                text: "one\ntwo".to_owned(),
            },
        )
        .unwrap();

    let echoed = both.pocket.hears("the echo", word);

    assert_eq!(
        copied,
        Word::Clipboard {
            text: "ready\nnow".to_owned()
        }
    );
    assert_eq!(both.desk.says("clipboard "), "one\\ntwo");
    assert_eq!(
        echoed,
        Word::Clipboard {
            text: "echo: one\ntwo".to_owned()
        }
    );
}

#[test]
fn a_notice_with_its_picture_and_what_plays_are_answered_by_the_phone() {
    let mut both = Both::paired();

    let picture = both.folder.at("face.png");
    let tell = |word| both.pocket.phone.tell(both.computer, word).unwrap();

    std::fs::write(&picture, [9; 5000]).unwrap();
    both.desk.asks(&format!(
        "notice-picture mail-1 {} Ada|See you at eight?",
        picture.display()
    ));
    both.desk.asks("playing A song|A band");

    let Word::NoticeShown { notice } = both.pocket.hears("the notice", word) else {
        panic!("no notice");
    };
    let shown = notice.picture.unwrap();
    let Word::Plays { player } = both.pocket.hears("what plays", word) else {
        panic!("nothing plays");
    };

    both.pocket.hears("the picture", |event| {
        matches!(event, PhoneEvent::PictureArrived { picture, .. } if picture == shown)
            .then_some(())
    });

    assert_eq!((notice.key.as_str(), notice.buttons.len()), ("mail-1", 2));
    assert_eq!(player.title, "A song");
    assert_eq!(both.pocket.phone.picture(shown), Some(vec![9; 5000]));

    tell(Word::NoticeAnswered {
        key: notice.key,
        button: 2,
        answer: "Yes, at eight".to_owned(),
    });
    tell(Word::PlayerOrdered {
        key: player.key,
        command: PlayerCommand::SeekTo { position_ms: 9000 },
    });

    assert_eq!(both.desk.says("answered "), "mail-1 2 Yes, at eight");
    assert_eq!(both.desk.says("ordered "), "a-computer seek 9000");

    tell(Word::PointerMoved {
        right: -3,
        down: 12,
    });
    tell(Word::PointerPressed {
        button: 0x110,
        is_down: true,
    });
    tell(Word::PointerPressed {
        button: 0x110,
        is_down: false,
    });
    tell(Word::Scrolled {
        right: 0,
        down: -256,
        is_over: true,
    });
    tell(Word::KeyPressed {
        key: 106,
        is_down: true,
    });
    tell(Word::KeyPressed {
        key: 106,
        is_down: false,
    });
    tell(Word::Typed {
        text: "hello".to_owned(),
    });

    assert_eq!(both.desk.says("moved "), "-3 12");
    assert_eq!(both.desk.says("button "), "272 down");
    assert_eq!(both.desk.says("button "), "272 up");
    assert_eq!(both.desk.says("scrolled "), "0 -256 over");
    assert_eq!(both.desk.says("key "), "106 down");
    assert_eq!(both.desk.says("key "), "106 up");
    assert_eq!(both.desk.says("typed "), "hello");
}

#[test]
fn a_computer_that_went_away_and_came_back_is_found_again_and_gets_what_waited() {
    let mut both = Both::paired();

    both.desk.asks("go-away");
    both.desk.says("gone");
    both.pocket.hears("that the computer is away", |event| {
        matches!(event, PhoneEvent::Away { .. }).then_some(())
    });
    both.pocket
        .phone
        .tell(
            both.computer,
            Word::Link {
                address: "https://example.org".to_owned(),
            },
        )
        .unwrap();

    both.desk.asks("come-back");

    assert_eq!(both.desk.says("link "), "https://example.org");
    assert!(both.pocket.phone.is_near(both.computer));
}

#[test]
fn what_the_computer_does_not_allow_is_refused_on_the_phone_and_forgetting_reaches_it() {
    let mut both = Both::paired();
    let typed = Word::Typed {
        text: "ls".to_owned(),
    };

    both.desk.asks("allow send-files");
    both.pocket.hears("what is allowed now", |event| {
        matches!(event, PhoneEvent::Changed { computer } if computer.allows.len() == 1)
            .then_some(())
    });

    assert!(matches!(
        both.pocket.phone.tell(both.computer, typed),
        Err(PhoneError::NotAllowed { .. })
    ));

    both.desk.asks("forget");
    both.pocket.hears("that it is forgotten", |event| {
        matches!(event, PhoneEvent::ForgottenBy { .. }).then_some(())
    });
}

#[test]
fn an_errand_says_its_word_beside_the_app_that_is_running() {
    let both = Both::paired();
    let errand = both.pocket.on_an_errand();

    errand
        .phone
        .tell(
            both.computer,
            Word::Link {
                address: "https://example.org/shared".to_owned(),
            },
        )
        .unwrap();

    assert_eq!(both.desk.says("link "), "https://example.org/shared");
    assert!(both.pocket.phone.is_near(both.computer));

    errand.phone.stop();
}
