use std::{
    env, fs, process,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_core::Edge;
use vde_toolkit::{
    App, Desk, Element, Left, Lifting, Pile,
    config::{Corner, Part, Settings},
};

use super::{Message, Notifications, Rested};
use crate::{
    board::{Board, Said, Sort},
    notice::Notice,
};

fn shown() -> (Notifications, Receiver<Said>) {
    let (says, said) = channel();
    let board = Arc::new(Board::new(says));

    (Notifications::new(board, &Settings::default()), said)
}

fn pinned(app: &Notifications, program: &str, summary: &str, actions: &[&str]) -> u32 {
    let actions: Vec<String> = actions.iter().map(|&action| action.to_owned()).collect();
    let notice = Notice::new(program, summary, "", &actions);
    let notice = Notice {
        reply: notice.answered_by(None),
        ..notice
    };
    let ends = Instant::now() + Duration::from_secs(60);

    app.board.pin(notice, 0, Some(ends))
}

fn left(app: &Notifications) -> Vec<u32> {
    app.board.notices().iter().map(|notice| notice.id).collect()
}

fn titles(element: &Element<Message>) -> Vec<String> {
    match element {
        Element::Pile(Pile { all, .. }) | Element::Several(_, all) => {
            all.iter().flat_map(titles).collect()
        }

        Element::News(news) => vec![news.title.clone()],
        Element::Waiting(_, text) => vec![text.clone()],
        Element::Caption(caption) => vec![format!("{} {}", caption.name, caption.count)],
        _ => Vec::new(),
    }
}

#[test]
fn dismissing_one_notice_keeps_the_others() {
    let (mut app, _said) = shown();
    let first = pinned(&app, "", "First", &[]);
    let second = pinned(&app, "", "Second", &[]);

    app.update(Message::Dismiss(first), &mut Desk::default());

    assert_eq!(left(&app), [second]);
}

#[test]
fn the_newest_lies_nearest_to_the_corner_whichever_it_is() {
    let (mut app, _said) = shown();

    pinned(&app, "", "First", &[]);
    pinned(&app, "", "Second", &[]);

    assert_eq!(titles(&app.view()), ["First", "Second"]);

    app.corner = Corner::TopLeft;

    assert_eq!(titles(&app.view()), ["Second", "First"]);
}

#[test]
fn past_the_most_shown_the_rest_wait_at_the_far_end_from_the_corner() {
    let (mut app, _said) = shown();

    app.at_most = 1;

    pinned(&app, "", "First", &[]);
    pinned(&app, "", "Second", &[]);

    assert_eq!(titles(&app.view()), ["1 more waiting", "First"]);
}

#[test]
fn a_stack_is_opened_by_a_press_and_folded_again() {
    let (mut app, _said) = shown();
    let mut desk = Desk::default();

    pinned(&app, "Chat", "Mira", &[]);
    pinned(&app, "Chat", "Jonas", &[]);

    assert_eq!(titles(&app.view()), ["Jonas"]);

    app.update(Message::Open("Chat".to_owned()), &mut desk);

    assert_eq!(titles(&app.view()), ["Chat 2", "Mira", "Jonas"]);

    app.update(Message::Fold, &mut desk);

    assert_eq!(titles(&app.view()), ["Jonas"]);
}

#[test]
fn time_rests_for_what_the_pointer_is_over_and_for_no_other() {
    let (mut app, _said) = shown();
    let mut desk = Desk::default();
    let first = pinned(&app, "", "First", &[]);
    let second = pinned(&app, "", "Second", &[]);
    let rests = |app: &Notifications, id| {
        app.board.shown(Sort::Notices).into_iter().any(|seen| {
            seen.notice.id == id && matches!(seen.left, Some(vde_toolkit::Left::Rests(_)))
        })
    };

    app.update(Message::Rests(Rested::One(first), true), &mut desk);

    assert!(rests(&app, first) && !rests(&app, second));

    app.update(Message::Rests(Rested::One(first), false), &mut desk);

    assert!(!rests(&app, first));
}

#[test]
fn what_is_typed_into_a_notice_is_sent_to_who_asked_and_the_keys_are_given_back() {
    use vde_toolkit::Wish;

    let (mut app, said) = shown();
    let mut desk = Desk::default();
    let id = pinned(&app, "Chat", "Mira", &["inline-reply", "Reply"]);

    app.update(Message::Begin(id), &mut desk);
    app.update(Message::Write(id, "  Yes, I did  ".to_owned()), &mut desk);

    assert!(matches!(
        app.board.shown(Sort::Notices)[0].left,
        Some(vde_toolkit::Left::Rests(_))
    ));

    app.update(Message::Send(id), &mut desk);

    assert_eq!(
        said.try_iter().next(),
        Some(Said::Replied {
            id,
            text: "Yes, I did".to_owned(),
            to: None
        })
    );
    assert!(left(&app).is_empty());
    assert!(desk.wishes().contains(&Wish::TakeTheKeys(false)));
}

#[test]
fn a_silenced_program_is_written_down_and_leaves_the_screen_for_the_centre() {
    let folder = env::temp_dir().join(format!("vde-notify-silence-{}", process::id()));
    let path = folder.join("settings.toml");

    fs::create_dir_all(&folder).unwrap();

    let (mut app, _said) = shown();

    app.settings_at = Some(path.clone());

    let chat = pinned(&app, "Chat", "Mira", &[]);
    let mail = pinned(&app, "Mail", "New", &[]);

    app.update(Message::Silence("Chat".to_owned()), &mut Desk::default());

    assert_eq!(left(&app), [mail]);
    assert_eq!(app.board.missed()[0].id, chat);

    let until = Instant::now() + Duration::from_secs(5);

    while !Settings::read(&path).is_ok_and(|read| read.notifications.is_silenced("Chat")) {
        assert!(Instant::now() < until);

        thread::sleep(Duration::from_millis(5));
    }

    fs::remove_dir_all(&folder).unwrap();
}

fn resting(app: &Notifications) -> Vec<bool> {
    app.board
        .shown(Sort::Notices)
        .iter()
        .map(|seen| matches!(seen.left, Some(Left::Rests(_))))
        .collect()
}

fn lifts(element: &Element<Message>) -> Vec<Option<(Edge, String)>> {
    match element {
        Element::Pile(Pile { all, .. }) | Element::Several(_, all) => {
            all.iter().flat_map(lifts).collect()
        }

        Element::News(news) => {
            vec![
                news.lift
                    .as_ref()
                    .map(|lift| (lift.toward, lift.told.clone())),
            ]
        }

        _ => Vec::new(),
    }
}

#[test]
fn a_card_that_waits_for_room_keeps_its_time_until_it_is_shown() {
    let (mut app, _said) = shown();

    app.at_most = 1;

    let first = pinned(&app, "One", "First", &[]);

    pinned(&app, "Two", "Second", &[]);
    app.update(Message::Changed, &mut Desk::default());

    assert_eq!(resting(&app), [false, true]);

    app.update(Message::Dismiss(first), &mut Desk::default());

    assert_eq!(resting(&app), [false]);
}

#[test]
fn a_card_that_is_lifted_waits_and_goes_to_the_centre_only_where_it_is_taken() {
    let (mut app, said) = shown();
    let id = pinned(&app, "Chat", "Mira", &[]);
    let mut desk = Desk::default();

    app.update(Message::Lifted(id, Lifting::Off), &mut desk);

    assert_eq!(resting(&app), [true]);

    app.update(Message::Lifted(id, Lifting::PutBack), &mut desk);

    assert_eq!(resting(&app), [false]);
    assert_eq!(left(&app), [id]);

    app.update(Message::Lifted(id, Lifting::Off), &mut desk);
    app.update(Message::Lifted(id, Lifting::Taken), &mut desk);

    assert!(left(&app).is_empty());
    assert_eq!(app.board.how_many_were_missed(), 1);
    assert!(
        said.try_iter()
            .all(|said| !matches!(said, Said::Closed { .. }))
    );
}

#[test]
fn a_card_is_lifted_toward_the_bell_only_where_there_is_one_and_it_would_be_kept() {
    let (mut app, _said) = shown();
    let passing = Notice {
        is_passing: true,
        ..Notice::new("Film", "Saved", "", &[])
    };

    pinned(&app, "Chat", "Mira", &[]);
    app.board.pin(passing, 0, None);

    assert_eq!(
        lifts(&app.view()),
        [Some((Edge::Bottom, "Mira".to_owned())), None]
    );

    let mut settings = Settings::default();

    settings.panel.removes(Part::Time);
    settings.panel.removes(Part::Signs);
    app.settled(&settings, &mut Desk::default());

    assert_eq!(lifts(&app.view()), [None, None]);
}
