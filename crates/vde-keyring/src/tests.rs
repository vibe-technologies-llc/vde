use std::{
    collections::VecDeque,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Secret, Stroke};
use vde_password::Checker;
use vde_toolkit::{
    App, Offscreen, Wish,
    config::Settings,
    widgets::{Icon, Measure, Shape},
};
use vde_vault::{
    By, Bytes, Change, Heed, Id, Item, Listed, LocksWithin, OnADay, Outcome, PASSING, Place, Read,
    Recipe, Reply, Request, Ring, RingChange, Rule, Stands, Trouble, USUAL, Vault,
};
use vde_wallets::{Desktop, Wallet, kept_in};

use crate::{
    app::{
        Asks, CLIPBOARD_KEEPS, Editing, Keyring, Message, Page, Stage, UNDO_LASTS, Unlocking,
        row_key,
    },
    error::{NotBroughtBack, NotBroughtOver, Refusal},
    keeper::{
        Answer, Errand, Hands, InTheWallet, Keeper, Purpose, Reach, Who,
        written_for_the_person_alone,
    },
    model::{Order, group_of_a_program},
};

const MAIL_SECRET: &str = "correct-horse-mail";
const TOKEN_SECRET: &str = "ghp-made-up-token";
const THUNDERBIRD: &str = "/usr/bin/thunderbird";
const GH: &str = "/usr/bin/gh";
const FIREFOX: &str = "/usr/bin/firefox";

struct Window {
    face: Offscreen<Keyring>,
}

struct Scripted {
    replies: VecDeque<Reply>,
    told: Sender<String>,
}

struct Scripts {
    lines: VecDeque<Vec<Reply>>,
    told: Sender<String>,
}

impl Window {
    fn of_nothing() -> Self {
        let face = Offscreen::of(
            Keyring::default(),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        let mut window = Self { face };

        assert_eq!(window.errands(), [Errand::Looks]);

        window
    }

    fn with(listed: Listed) -> Self {
        let mut window = Self::of_nothing();

        window.answers(Answer::Listed(listed));
        window.wishes();
        window
    }

    fn app(&self) -> &Keyring {
        self.face.app()
    }

    fn says(&mut self, message: Message) {
        self.face.says(message);
    }

    fn answers(&mut self, answer: Answer) {
        self.says(Message::Answered(answer));
    }

    fn strikes(&mut self, key: Key, modifiers: Modifiers) {
        let text = match key {
            Key::Letter(letter) if modifiers.is_empty() => letter.to_string(),
            _ => String::new(),
        };
        let event = KeyEvent {
            key,
            on_a_latin_layout: None,
            modifiers,
            text,
            shifted: None,
            stroke: Stroke::Press,
        };

        self.face.types(&event);
    }

    fn errands(&mut self) -> Vec<Errand> {
        std::mem::take(&mut self.face.app_mut().errands)
    }

    fn wishes(&mut self) -> Vec<Wish> {
        self.face.wishes()
    }

    fn drawn(&self) -> String {
        let written: String = self
            .face
            .shapes()
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } if text.chars().count() == 1 => Some(text.to_string()),
                _ => None,
            })
            .collect();

        format!("{:?} {written}", self.face.shapes())
    }

    fn shows_whole(&self, secret: &str) -> bool {
        format!("{:?}", self.face.shapes()).contains(secret)
    }

    fn reveals(&mut self, place: &Place, value: &str) {
        self.says(Message::Shows(place.clone()));
        self.answers(Answer::Revealed(
            place.clone(),
            Purpose::Show,
            Bytes::of(value.as_bytes()),
        ));
    }
}

impl Keeper for Scripted {
    fn asks(&mut self, request: &Request) -> vde_vault::Result<Reply> {
        let asked = match request {
            Request::Opens { is_checked, .. } => format!("opens checked={is_checked}"),
            other => format!("{other:?}"),
        };

        self.told.send(asked).unwrap();
        self.replies.pop_front().ok_or(vde_vault::Error::NoVault)
    }
}

impl Reach for Scripts {
    fn opens_the_door(&mut self) -> vde_vault::Result<Box<dyn Keeper>> {
        self.told.send("connects".to_owned()).unwrap();

        let replies = self.lines.pop_front().ok_or(vde_vault::Error::NoVault)?;

        Ok(Box::new(Scripted {
            replies: replies.into(),
            told: self.told.clone(),
        }))
    }

    fn shuts_out_the_others(&mut self) {
        self.told.send("shuts out".to_owned()).unwrap();
    }
}

fn item(id: u64, label: &str, by: &str) -> Item {
    Item {
        id: Id(id),
        label: label.to_owned(),
        by: by.to_owned(),
        content: "text/plain".to_owned(),
        attributes: [("server".to_owned(), "imap.example.org".to_owned())].into(),
        made: 1_700_000_000,
        changed: 1_700_000_000 + id,
        ..Item::default()
    }
}

fn listed() -> Listed {
    let mut mail = item(1, "Mail password", THUNDERBIRD);

    mail.readers = [(FIREFOX.to_owned(), 1_700_000_000)].into();

    Listed {
        rings: vec![
            Ring {
                id: USUAL.to_owned(),
                items: vec![
                    mail,
                    item(2, "Calendar", THUNDERBIRD),
                    item(3, "Token for github.com", GH),
                ],
                ..Ring::default()
            },
            Ring {
                id: "work".to_owned(),
                label: "Work".to_owned(),
                items: vec![item(4, "Office door", THUNDERBIRD)],
                ..Ring::default()
            },
            Ring {
                id: PASSING.to_owned(),
                ..Ring::default()
            },
        ],
        usual: USUAL.to_owned(),
        lately: vec![Read {
            at: 1_700_000_500,
            program: FIREFOX.to_owned(),
            item: Id(1),
            label: "Mail password".to_owned(),
            came_of_it: Outcome::PersonSaidNo,
        }],
        ..Listed::default()
    }
}

fn place(ring: &str, id: u64) -> Place {
    Place {
        ring: ring.to_owned(),
        item: Id(id),
    }
}

fn mail() -> Place {
    place(USUAL, 1)
}

fn calendar() -> Place {
    place(USUAL, 2)
}

fn forgets(places: &[Place]) -> Errand {
    Errand::Tells(
        places
            .iter()
            .map(|place| Request::Changes {
                place: place.clone(),
                change: Change::IsForgotten,
            })
            .collect(),
    )
}

fn stands(is_open: bool, wants_the_former_password: bool) -> Stands {
    Stands {
        recipe: Recipe::fresh().unwrap(),
        is_new: false,
        is_open,
        wants_the_former_password,
        trouble: None,
    }
}

pub fn made_wallets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../vde-wallets/tests/wallets")
}

fn hands(lines: Vec<Vec<Reply>>) -> (Hands, Receiver<String>) {
    let (told, heard) = channel();
    let hands = Hands::over(Scripts {
        lines: lines.into(),
        told,
    });

    (hands, heard)
}

fn checker_that_takes(right: &str, name: &str) -> (Checker, PathBuf) {
    let folder = env::temp_dir().join(format!("vde-keyring-{name}-{}", process::id()));
    let program = folder.join("checker");

    fs::create_dir_all(&folder).unwrap();
    fs::write(
        &program,
        format!("#!/bin/sh\n[ \"$(tr -d '\\0')\" = '{right}' ]\n"),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

    (Checker::with(program), folder)
}

#[test]
fn the_window_opens_on_all_that_is_kept_below_the_names_of_the_apps_with_the_first_chosen() {
    let window = Window::with(listed());

    assert_eq!(window.app().stage, Stage::Open);
    assert_eq!(window.app().page, Page::All);
    assert_eq!(
        window.app().rows(),
        [mail(), calendar(), place("work", 4), place(USUAL, 3)]
    );
    assert_eq!(window.app().in_hand(), Some(mail()));
    assert!(window.drawn().contains("Mail password"));
    assert!(window.drawn().contains("Token for github.com"));
    assert!(window.drawn().contains("Apps with access"));
}

#[test]
fn a_group_is_folded_and_what_is_in_hand_stays_in_hand() {
    let mut window = Window::with(listed());
    let group = group_of_a_program(THUNDERBIRD);

    window.says(Message::Pressed(calendar()));
    window.says(Message::FoldsAGroup(group.clone()));

    assert_eq!(window.app().rows(), [place(USUAL, 3)]);
    assert_eq!(window.app().in_hand(), Some(calendar()));

    window.says(Message::FoldsAGroup(group));

    assert_eq!(window.app().rows().len(), 4);

    window.says(Message::Sorts(Order::Name));

    assert_eq!(window.app().rows()[0], calendar());
}

#[test]
fn a_secret_that_is_shown_is_dropped_when_it_is_hidden_or_something_else_is_in_hand() {
    let mut window = Window::with(listed());

    window.says(Message::Pressed(mail()));
    window.reveals(&mail(), MAIL_SECRET);

    assert_eq!(window.errands(), [Errand::Reveals(mail(), Purpose::Show)]);
    assert!(window.drawn().contains(MAIL_SECRET));
    assert!(!window.shows_whole(MAIL_SECRET));

    window.says(Message::Shows(mail()));

    assert!(window.app().shown.is_none());
    assert!(!window.drawn().contains(MAIL_SECRET));

    window.reveals(&mail(), MAIL_SECRET);
    window.says(Message::Pressed(calendar()));

    assert!(window.app().shown.is_none());

    window.reveals(&calendar(), MAIL_SECRET);
    window.face.app_mut().chosen = vec![mail(), calendar()];
    window.says(Message::Nothing);

    assert!(window.app().shown.is_none());

    window.reveals(&calendar(), MAIL_SECRET);

    assert!(window.app().shown.is_some() && window.app().chosen.is_empty());

    window.says(Message::Searched("github".to_owned()));

    assert!(window.app().shown.is_none());

    window.says(Message::Searched(String::new()));
    window.reveals(&calendar(), MAIL_SECRET);
    window.says(Message::Goes(Page::Lately));

    assert!(window.app().shown.is_none());
    assert!(!window.drawn().contains(MAIL_SECRET));
}

#[test]
fn a_secret_that_is_shown_is_dropped_when_the_window_loses_the_keys_and_when_the_keyring_locks() {
    let mut window = Window::with(listed());

    window.reveals(&mail(), MAIL_SECRET);
    window.face.loses_the_keys();

    assert!(window.app().shown.is_none());
    assert!(!window.drawn().contains(MAIL_SECRET));

    window.reveals(&mail(), MAIL_SECRET);
    window.errands();
    window.says(Message::LocksNow);

    assert!(window.app().shown.is_none());
    assert!(window.app().listed.rings.is_empty());
    assert_eq!(window.errands(), [Errand::Closes]);

    window.answers(Answer::Stands(stands(false, false)));

    assert_eq!(
        window.app().stage,
        Stage::Locked {
            has_a_former_password: false
        }
    );
    assert!(!window.drawn().contains(MAIL_SECRET));
    assert!(!window.drawn().contains("Mail password"));
}

#[test]
fn a_lock_from_outside_drops_everything_that_was_listed() {
    let mut window = Window::with(listed());

    window.reveals(&mail(), MAIL_SECRET);
    window.says(Message::Changes(calendar()));
    window.says(Message::Typed(Secret::of("half typed")));
    window.answers(Answer::Stands(stands(false, false)));

    assert!(window.app().shown.is_none());
    assert!(window.app().editing.is_none());
    assert!(window.app().listed.rings.is_empty());
}

#[test]
fn a_secret_that_comes_late_is_not_kept() {
    let mut window = Window::with(listed());

    window.says(Message::Shows(mail()));
    window.says(Message::Pressed(calendar()));
    window.answers(Answer::Revealed(
        mail(),
        Purpose::Show,
        Bytes::of(MAIL_SECRET.as_bytes()),
    ));

    assert!(window.app().shown.is_none());

    window.answers(Answer::Revealed(
        calendar(),
        Purpose::Copy,
        Bytes::of(MAIL_SECRET.as_bytes()),
    ));

    assert_eq!(window.wishes(), []);
}

#[test]
fn a_copied_secret_is_taken_back_after_half_a_minute_or_at_once_when_asked() {
    let mut window = Window::with(listed());
    let copied = |window: &mut Window| {
        window.says(Message::Copies(mail()));
        window.answers(Answer::Revealed(
            mail(),
            Purpose::Copy,
            Bytes::of(MAIL_SECRET.as_bytes()),
        ));
        window.wishes()
    };

    assert_eq!(
        copied(&mut window),
        [Wish::CopySecret(Secret::of(MAIL_SECRET))]
    );
    assert!(window.app().shown.is_none());
    assert!(!window.drawn().contains(MAIL_SECRET));
    assert!(window.drawn().contains("Removed from the clipboard"));

    let until = window.app().clipboard_until.unwrap();

    window.says(Message::Pressed(calendar()));

    assert!(window.drawn().contains("Password copied"));

    window.says(Message::Tick(until - Duration::from_secs(1)));

    assert_eq!(window.wishes(), []);

    window.says(Message::Tick(until));

    assert_eq!(window.wishes(), [Wish::TakeBackTheSecret]);
    assert!(window.app().clipboard_until.is_none() && window.app().copied.is_none());
    assert!(until <= Instant::now() + CLIPBOARD_KEEPS);

    copied(&mut window);
    window.says(Message::ClearsTheClipboard);

    assert_eq!(window.wishes(), [Wish::TakeBackTheSecret]);

    copied(&mut window);
    window.says(Message::LocksNow);

    assert_eq!(window.wishes(), [Wish::TakeBackTheSecret]);
}

#[test]
fn what_is_not_text_is_not_copied() {
    let mut window = Window::with(listed());

    window.says(Message::Copies(mail()));
    window.answers(Answer::Revealed(
        mail(),
        Purpose::Copy,
        Bytes::of(&[0xff, 0x00, 0xfe]),
    ));

    assert_eq!(window.wishes(), []);
    assert!(window.app().clipboard_until.is_none());
}

#[test]
fn closing_the_window_takes_the_secret_back_and_carries_out_what_waits() {
    let mut window = Window::with(listed());

    window.says(Message::Copies(mail()));
    window.answers(Answer::Revealed(
        mail(),
        Purpose::Copy,
        Bytes::of(MAIL_SECRET.as_bytes()),
    ));
    window.says(Message::Removes(vec![calendar()]));
    window.wishes();
    window.errands();
    window.face.is_asked_to_close();

    assert_eq!(window.wishes(), [Wish::TakeBackTheSecret, Wish::Close]);
    assert_eq!(window.errands(), [forgets(&[calendar()])]);
}

#[test]
fn what_is_removed_can_be_brought_back_until_the_time_is_over() {
    let mut window = Window::with(listed());

    window.says(Message::Removes(vec![calendar()]));

    assert_eq!(
        window.app().rows(),
        [mail(), place("work", 4), place(USUAL, 3)]
    );
    assert_eq!(window.errands(), []);
    assert!(window.drawn().contains("“Calendar” deleted"));

    window.strikes(Key::Letter('z'), Modifiers::CONTROL);

    assert_eq!(window.app().rows().len(), 4);
    assert_eq!(window.errands(), []);

    window.says(Message::Removes(vec![calendar()]));

    let until = window.app().removal.as_ref().unwrap().until;

    assert!(until <= Instant::now() + UNDO_LASTS);

    window.answers(Answer::Listed(listed()));

    assert_eq!(
        window.app().rows(),
        [mail(), place("work", 4), place(USUAL, 3)]
    );

    window.says(Message::Tick(until - Duration::from_secs(1)));

    assert_eq!(window.errands(), []);

    window.says(Message::Tick(until));

    assert_eq!(window.errands(), [forgets(&[calendar()])]);
    assert!(window.app().removal.is_none());
    assert_eq!(
        window.app().rows(),
        [mail(), place("work", 4), place(USUAL, 3)]
    );
}

#[test]
fn a_removal_is_carried_out_before_the_next_one_and_before_the_keyring_locks() {
    let mut window = Window::with(listed());

    window.says(Message::Removes(vec![mail()]));
    window.says(Message::Removes(vec![calendar()]));

    assert_eq!(window.errands(), [forgets(&[mail()])]);

    window.says(Message::LocksNow);

    assert_eq!(window.errands(), [forgets(&[calendar()]), Errand::Closes]);
}

#[test]
fn typing_searches_every_keyring_and_escape_goes_back_a_step_at_a_time() {
    let mut window = Window::with(listed());

    for letter in "office".chars() {
        window.strikes(Key::Letter(letter), Modifiers::NONE);
    }

    assert_eq!(window.app().query, "office");
    assert_eq!(window.app().rows(), [place("work", 4)]);
    assert!(window.drawn().contains("1 found"));

    window.strikes(Key::Escape, Modifiers::NONE);

    assert_eq!(window.app().query, "");
    assert_eq!(window.app().rows().len(), 4);

    window.says(Message::Searched("github".to_owned()));

    assert_eq!(window.app().in_hand(), Some(place(USUAL, 3)));

    window.strikes(Key::Escape, Modifiers::NONE);

    assert_eq!(window.app().page, Page::All);
    assert_eq!(window.app().query, "");

    window.says(Message::Searched("nothing like this".to_owned()));

    assert!(window.app().rows().is_empty());
    assert!(
        window
            .drawn()
            .contains("No results for “nothing like this”")
    );
}

#[test]
fn the_keyboard_walks_from_one_item_to_the_next_and_reaches_what_can_be_done_with_it() {
    let mut window = Window::with(listed());

    window.strikes(Key::Down, Modifiers::NONE);

    assert_eq!(window.app().cursor, Some(calendar()));

    window.errands();
    window.strikes(Key::Letter('h'), Modifiers::CONTROL);

    assert_eq!(
        window.errands(),
        [Errand::Reveals(calendar(), Purpose::Show)]
    );

    window.strikes(Key::Letter('c'), Modifiers::CONTROL);

    assert_eq!(
        window.errands(),
        [Errand::Reveals(calendar(), Purpose::Copy)]
    );

    window.strikes(Key::Right, Modifiers::NONE);
    window.strikes(Key::Enter, Modifiers::NONE);

    assert_eq!(
        window.errands(),
        [Errand::Reveals(calendar(), Purpose::Copy)]
    );

    window.strikes(Key::Left, Modifiers::NONE);
    window.strikes(Key::Function(2), Modifiers::NONE);

    assert!(matches!(window.app().editing, Some(Editing::Name { .. })));

    window.strikes(Key::Escape, Modifiers::NONE);

    assert!(window.app().editing.is_none());
    assert_eq!(window.app().in_hand(), Some(calendar()));

    window.strikes(Key::Down, Modifiers::SHIFT);

    assert_eq!(window.app().chosen, [calendar(), place("work", 4)]);
    assert!(window.drawn().contains("2 selected"));

    window.strikes(Key::Delete, Modifiers::NONE);

    assert_eq!(window.app().rows(), [mail(), place(USUAL, 3)]);

    window.strikes(Key::Letter('l'), Modifiers::CONTROL);

    assert_eq!(
        window.errands(),
        [forgets(&[calendar(), place("work", 4)]), Errand::Closes]
    );
}

#[test]
fn every_item_is_reached_by_the_keys_however_far_it_lies_below() {
    let mut window = Window::with(Listed {
        rings: vec![Ring {
            id: USUAL.to_owned(),
            items: (1..=300)
                .map(|id| item(id, &format!("Server {id:03}"), GH))
                .collect(),
            ..Ring::default()
        }],
        ..Listed::default()
    });

    window.says(Message::Sorts(Order::Name));
    window.strikes(Key::End, Modifiers::NONE);

    assert_eq!(window.app().in_hand(), Some(place(USUAL, 300)));

    let row = window
        .face
        .lies_where(&row_key(&place(USUAL, 300)))
        .unwrap();

    assert!(row.bottom() <= 660.0, "{row:?}");
    assert!(!window.drawn().contains("Server 001"));

    window.strikes(Key::Home, Modifiers::NONE);

    assert!(window.drawn().contains("Server 001"));
}

#[test]
fn where_there_is_no_room_for_a_pane_an_item_is_a_page_with_a_way_back() {
    let mut window = Window::with(listed());

    window.face.is_sized(640, 700);

    assert!(!window.drawn().contains("Apps with access"));

    window.says(Message::Pressed(mail()));

    assert!(window.drawn().contains("Apps with access"));
    assert!(!window.drawn().contains("Token for github.com"));

    window.reveals(&mail(), MAIL_SECRET);
    window.strikes(Key::Escape, Modifiers::NONE);

    assert!(window.app().shown.is_none());
    assert!(window.drawn().contains("Token for github.com"));

    window.face.app_mut().chosen = vec![mail(), calendar()];
    window.says(Message::Nothing);

    assert!(window.drawn().contains("2 selected"));
    assert!(window.drawn().contains("Move to another keyring"));
}

#[test]
fn it_counts_the_minutes_until_it_locks_and_looks_once_they_are_over() {
    let within = |seconds| Listed {
        locks_within: Some(LocksWithin { seconds, of: 900 }),
        ..listed()
    };
    let mut window = Window::with(within(719));

    assert!(window.drawn().contains("Locks in 12 min"));

    let turns = window.app().catches_up_at().unwrap();
    let left = turns.saturating_duration_since(Instant::now());

    assert!((58..=59).contains(&left.as_secs()), "{left:?}");

    window.errands();
    window.answers(Answer::Listed(within(0)));

    assert!(window.drawn().contains("Locks in 1 min"));
    assert!(window.app().catches_up_at().unwrap() > Instant::now());
    assert!(!window.face.app_mut().catches_up());

    window.answers(Answer::Listed(listed()));

    assert_eq!(window.app().catches_up_at(), None);
    assert!(window.drawn().contains("Unlocked"));
}

#[test]
fn an_app_that_is_asked_about_is_marked_in_the_sidebar_even_if_nobody_knew_it() {
    let mut window = Window::with(Listed {
        asking: Some("/usr/bin/heron".to_owned()),
        ..listed()
    });

    assert!(window.drawn().contains("Heron"));
    assert!(window.drawn().contains("Asking"));

    window.answers(Answer::Listed(listed()));

    assert!(!window.drawn().contains("Asking"));
}

#[test]
fn how_often_an_item_was_read_is_told_for_thirty_days_only_where_it_was_counted() {
    let mut window = Window::with(listed());

    assert!(!window.drawn().contains("Read in the last 30 days"));

    let today = window.app().times.today();
    let mut counted = listed();

    counted.rings[0].items[0].by_day = vec![OnADay {
        day: today,
        reads: 3,
        refusals: 1,
    }];
    window.answers(Answer::Listed(counted));

    assert!(window.drawn().contains("Read in the last 30 days"));
}

#[test]
fn what_an_app_asked_for_is_found_from_its_page_and_leads_to_the_item() {
    let mut window = Window::with(listed());

    window.says(Message::ShowsWhatItAsked(GH.to_owned()));

    assert_eq!(window.app().page, Page::Lately);
    assert!(window.drawn().contains("No activity yet"));

    window.says(Message::FiltersByProgram(Some(FIREFOX.to_owned())));

    assert!(window.drawn().contains("Denied by you"));

    window.says(Message::Finds(mail()));

    assert_eq!(window.app().page, Page::All);
    assert_eq!(window.app().in_hand(), Some(mail()));
}

#[test]
fn items_go_into_a_keyring_that_is_made_for_them_once_it_is_there() {
    let mut window = Window::with(listed());

    window.says(Message::AsksForARing(vec![mail(), calendar()]));
    window.says(Message::NamedTheNewRing("Club".to_owned()));
    window.says(Message::MakesTheRing);

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::AddsARing {
            label: "Club".to_owned()
        }])]
    );

    let mut with_the_new_one = listed();

    with_the_new_one.rings.push(Ring {
        id: "ring9".to_owned(),
        label: "Club".to_owned(),
        ..Ring::default()
    });
    window.answers(Answer::Listed(with_the_new_one));

    let moves = |place| Request::Changes {
        place,
        change: Change::MovesTo("ring9".to_owned()),
    };

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![moves(mail()), moves(calendar())])]
    );
}

#[test]
fn the_ring_of_the_keyboard_shows_only_once_a_key_was_used() {
    let mut window = Window::with(listed());

    window.says(Message::Pressed(mail()));
    window.face.is_sized(900, 760);

    assert!(!window.drawn().contains("Ring {"));

    window.strikes(Key::Down, Modifiers::NONE);

    assert!(window.drawn().contains("Ring {"));
}

#[test]
fn a_new_name_and_a_new_secret_are_sent_and_an_empty_one_is_not() {
    let mut window = Window::with(listed());

    window.says(Message::Renames(mail()));
    window.says(Message::Renamed("  ".to_owned()));
    window.says(Message::KeepsTheName);

    assert_eq!(window.errands(), []);

    window.says(Message::Renames(mail()));
    window.says(Message::Renamed("Post".to_owned()));
    window.says(Message::KeepsTheName);

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::Changes {
            place: mail(),
            change: Change::Label("Post".to_owned())
        }])]
    );

    window.says(Message::Changes(mail()));
    window.says(Message::Saves);

    assert!(window.app().editing.is_some());
    assert_eq!(window.errands(), []);

    window.says(Message::Typed(Secret::of("new one")));

    assert!(!window.drawn().contains("new one"));

    window.says(Message::Saves);

    assert!(window.app().editing.is_none());
    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::Changes {
            place: mail(),
            change: Change::Value(Bytes::of(b"new one"))
        }])]
    );
}

#[test]
fn a_program_is_told_how_to_be_treated_and_a_reader_is_taken_back() {
    let mut window = Window::with(listed());
    let rules = |rule| {
        Errand::Tells(vec![Request::Rules {
            program: THUNDERBIRD.to_owned(),
            rule,
        }])
    };

    window.says(Message::Rules(THUNDERBIRD.to_owned(), Rule::Never));

    assert_eq!(
        window.app().listed.rules.get(THUNDERBIRD),
        Some(&Rule::Never)
    );
    assert_eq!(window.errands(), [rules(Rule::Never)]);

    window.says(Message::Rules(THUNDERBIRD.to_owned(), Rule::Ask));

    assert!(window.app().listed.rules.is_empty());
    assert_eq!(window.errands(), [rules(Rule::Ask)]);

    window.says(Message::TakesBack(mail(), FIREFOX.to_owned()));

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::Changes {
            place: mail(),
            change: Change::IsNoLongerReadBy(FIREFOX.to_owned())
        }])]
    );
}

#[test]
fn keyrings_are_made_renamed_made_usual_and_removed_only_after_a_question() {
    let mut window = Window::with(listed());
    let ring = |change| {
        Errand::Tells(vec![Request::ChangesTheRing {
            ring: "work".to_owned(),
            change,
        }])
    };

    window.says(Message::AsksForARing(Vec::new()));
    window.says(Message::NamedTheNewRing("  Club ".to_owned()));
    window.says(Message::MakesTheRing);

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::AddsARing {
            label: "Club".to_owned()
        }])]
    );

    window.says(Message::RenamesTheRing("work".to_owned()));
    window.says(Message::RingNamed("Office".to_owned()));
    window.says(Message::NamesTheRing("work".to_owned()));
    window.says(Message::MakesUsual("work".to_owned()));

    assert_eq!(
        window.errands(),
        [
            ring(RingChange::Label("Office".to_owned())),
            ring(RingChange::IsTheUsual)
        ]
    );

    window.says(Message::AsksToRemoveTheRing("work".to_owned()));

    assert_eq!(window.errands(), []);
    assert!(window.app().asking.is_some());

    window.strikes(Key::Escape, Modifiers::NONE);

    assert!(window.app().asking.is_none());

    window.says(Message::AsksToRemoveTheRing("work".to_owned()));
    window.says(Message::RemovesTheRing);

    assert_eq!(window.errands(), [ring(RingChange::IsRemoved)]);
}

#[test]
fn entries_move_only_between_keyrings_that_last_alike() {
    let window = Window::with(listed());

    assert_eq!(window.app().rings_to_move_to(&[mail()]), ["work"]);
    assert_eq!(
        window.app().rings_to_move_to(&[mail(), place("work", 4)]),
        [USUAL, "work"]
    );
    assert!(
        window
            .app()
            .rings_to_move_to(&[place(PASSING, 9)])
            .is_empty()
    );
}

#[test]
fn a_locked_keyring_is_opened_with_the_password_and_says_when_it_is_wrong() {
    let mut window = Window::of_nothing();
    let standing = stands(false, false);

    window.answers(Answer::Stands(standing));
    window.says(Message::Unlocks);

    assert_eq!(window.errands(), []);

    window.says(Message::PasswordTyped(Secret::of("guess")));
    window.says(Message::Unlocks);
    window.says(Message::Unlocks);

    assert_eq!(
        window.errands(),
        [Errand::Opens {
            recipe: standing.recipe,
            password: Secret::of("guess"),
            is_former: false
        }]
    );

    window.answers(Answer::NotThePassword);

    assert_eq!(window.app().unlocking, Unlocking::NotThePassword);
    assert_eq!(window.app().password, Secret::of("guess"));
    assert!(window.drawn().contains("Wrong login password"));

    window.says(Message::PasswordTyped(Secret::of("right")));

    assert_eq!(window.app().unlocking, Unlocking::Awaited);

    window.answers(Answer::Opened);

    assert!(window.app().password.is_empty());
}

#[test]
fn after_a_password_change_the_former_one_is_asked_for_or_a_new_keyring_is_begun() {
    let mut window = Window::of_nothing();
    let standing = stands(false, true);

    window.answers(Answer::Stands(standing));

    assert!(window.drawn().contains("Your password has changed"));

    window.says(Message::PasswordTyped(Secret::of("former")));
    window.says(Message::Unlocks);

    assert_eq!(
        window.errands(),
        [Errand::Opens {
            recipe: standing.recipe,
            password: Secret::of("former"),
            is_former: true
        }]
    );

    window.answers(Answer::WrongKey);

    assert_eq!(window.app().unlocking, Unlocking::NotTheFormer);
    assert!(window.drawn().contains("Wrong old password"));

    window.says(Message::BeginsAnew);

    assert!(window.app().password.is_empty());
    assert_eq!(window.errands(), [Errand::BeginsAnew]);
}

#[test]
fn a_keyring_that_will_not_open_says_so_and_stays_so_while_it_stays_closed() {
    let mut window = Window::of_nothing();

    window.answers(Answer::Stands(stands(false, false)));
    window.answers(Answer::WillNotOpen);
    window.answers(Answer::Stands(stands(false, false)));

    assert_eq!(window.app().stage, Stage::WillNotOpen(Trouble::IsDamaged));
    assert!(window.drawn().contains("Its file is damaged."));

    window.says(Message::AsksToBringBack);

    assert_eq!(window.errands(), [Errand::ChoosesACopy]);
}

#[test]
fn a_keyring_with_nothing_in_it_says_so() {
    let mut window = Window::with(Listed {
        rings: vec![Ring {
            id: USUAL.to_owned(),
            ..Ring::default()
        }],
        ..Listed::default()
    });

    assert!(window.app().has_nothing());
    assert!(window.drawn().contains("No saved items"));

    window.answers(Answer::Listed(listed()));

    assert!(!window.app().has_nothing());
}

#[test]
fn a_keeper_that_goes_away_is_told_of_and_asked_for_again() {
    let mut window = Window::with(listed());

    window.reveals(&mail(), MAIL_SECRET);
    window.errands();
    window.answers(Answer::Lost);

    assert_eq!(window.app().stage, Stage::Unreachable);
    assert!(window.app().shown.is_none());
    assert!(window.app().listed.rings.is_empty());
    assert!(window.drawn().contains("The keyring is not available"));

    window.answers(Answer::NotVerified);

    assert_eq!(window.app().stage, Stage::NotVerified);
    assert!(window.drawn().contains("The keyring could not be verified"));

    window.says(Message::TriesAgain);

    assert_eq!(window.app().stage, Stage::Reaching);
    assert_eq!(window.errands(), [Errand::Reconnects]);
}

#[test]
fn a_locked_copy_needs_its_password_twice_before_a_place_is_chosen() {
    let mut window = Window::with(listed());

    window.says(Message::AsksToSaveACopy);
    window.says(Message::TypedTheFirst(Secret::of("one")));
    window.says(Message::TypedTheSecond(Secret::of("two")));
    window.says(Message::SavesTheCopy);

    assert_eq!(window.errands(), []);
    assert!(window.drawn().contains("The passwords do not match"));

    window.says(Message::TypedTheSecond(Secret::of("one")));
    window.says(Message::SavesTheCopy);

    assert!(window.app().asking.is_none());
    assert_eq!(
        window.errands(),
        [Errand::ChoosesWhereToSave(Secret::of("one"))]
    );

    let to = PathBuf::from("/nowhere/copy");

    window.answers(Answer::ChoseWhere(to.clone(), Secret::of("one")));

    assert_eq!(
        window.errands(),
        [Errand::SavesACopy {
            to,
            password: Secret::of("one")
        }]
    );
}

#[test]
fn a_saved_copy_is_brought_back_with_its_own_password() {
    let mut window = Window::with(listed());
    let from = PathBuf::from("/nowhere/Keyring copy.vde-keyring");

    window.answers(Answer::ChoseACopy(from.clone()));
    window.says(Message::TypedTheCopyPassword(Secret::of("wrong")));
    window.says(Message::BringsTheCopyBack);
    window.says(Message::BringsTheCopyBack);

    assert_eq!(
        window.errands(),
        [Errand::BringsBack {
            from,
            password: Secret::of("wrong")
        }]
    );

    window.answers(Answer::BroughtBack(Err(NotBroughtBack::NotThePassword)));

    assert!(matches!(
        window.app().asking,
        Some(Asks::BringBack {
            problem: Some(NotBroughtBack::NotThePassword),
            is_working: false,
            ..
        })
    ));

    window.answers(Answer::BroughtBack(Ok(2)));

    assert!(window.app().asking.is_none());
}

#[test]
fn a_file_that_cannot_be_read_is_told_of_at_once_and_a_copy_takes_its_place() {
    let mut window = Window::of_nothing();
    let standing = Stands {
        trouble: Some(Trouble::IsOfANewerVersion),
        ..stands(false, false)
    };
    let from = PathBuf::from("/nowhere/Keyring copy.vde-keyring");

    window.answers(Answer::Stands(standing));

    assert_eq!(
        window.app().stage,
        Stage::WillNotOpen(Trouble::IsOfANewerVersion)
    );
    assert!(window.drawn().contains("newer version of VDE"));

    window.answers(Answer::ChoseACopy(from.clone()));
    window.says(Message::TypedTheCopyPassword(Secret::of("copy")));
    window.says(Message::BringsTheCopyBack);

    assert_eq!(window.errands(), []);

    window.says(Message::TypedTheLoginPassword(Secret::of("login")));
    window.says(Message::BringsTheCopyBack);

    assert_eq!(
        window.errands(),
        [Errand::BeginsWithACopy {
            from,
            password: Secret::of("copy"),
            recipe: standing.recipe,
            login: Secret::of("login"),
        }]
    );

    window.answers(Answer::BroughtBack(Err(
        NotBroughtBack::NotTheLoginPassword,
    )));

    assert!(window.drawn().contains("Wrong login password"));

    window.answers(Answer::BroughtBack(Ok(3)));
    window.answers(Answer::Listed(listed()));

    assert!(window.app().asking.is_none());
    assert_eq!(window.app().stage, Stage::Open);
}

#[test]
fn a_copy_goes_over_a_file_that_cannot_be_read_only_with_the_password_of_the_login() {
    let (checker, folder) = checker_that_takes("login", "over");
    let from = folder.join("copy");
    let recipe = Recipe::fresh().unwrap();
    let key = recipe.makes(&Secret::of("copy")).unwrap();

    let copy = Vault::new(By::Password, recipe, &key)
        .and_then(|vault| vault.closed())
        .unwrap()
        .0;

    fs::write(&from, copy).unwrap();

    let (hands, heard) = hands(vec![vec![
        Reply::BroughtBack { many: 2 },
        Reply::Stands(stands(false, false)),
        Reply::Stands(stands(false, false)),
    ]]);
    let mut hands = hands.checking(
        move || {
            Some(Who {
                checker: checker.clone(),
                name: "someone".to_owned(),
            })
        },
        |_| Duration::ZERO,
    );
    let begins = |login: &str| Errand::BeginsWithACopy {
        from: from.clone(),
        password: Secret::of("copy"),
        recipe,
        login: Secret::of(login),
    };

    assert_eq!(hands.does(begins("login"))[0], Answer::BroughtBack(Ok(2)));
    assert!(
        heard
            .try_iter()
            .any(|told| told.starts_with("BeginsWithACopy"))
    );
    assert_eq!(
        hands.does(begins("wrong"))[0],
        Answer::BroughtBack(Err(NotBroughtBack::NotTheLoginPassword))
    );
    assert!(
        heard
            .try_iter()
            .all(|told| !told.starts_with("BeginsWithACopy"))
    );

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn keys_of_programs_in_a_sandbox_are_listed_and_deleted_only_after_a_question() {
    const NOTES: &str = "flatpak:org.example.Notes";

    let mut window = Window::with(Listed {
        own: vec![NOTES.to_owned()],
        ..listed()
    });

    window.face.is_sized(1000, 1400);
    window.says(Message::Goes(Page::Ring(USUAL.to_owned())));

    assert!(window.drawn().contains("Keys of sandboxed apps"));
    assert!(window.drawn().contains("Notes"));

    window.says(Message::AsksToForgetTheOwn(NOTES.to_owned()));

    assert_eq!(window.errands(), []);

    window.says(Message::ForgetsTheOwn);

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::ForgetsTheOwn {
            program: NOTES.to_owned()
        }])]
    );
    assert!(!window.drawn().contains("Keys of sandboxed apps"));
}

#[test]
fn a_program_is_said_to_have_moved_to_one_that_is_known_or_to_a_chosen_file() {
    const NEW: &str = "/opt/thunderbird/thunderbird";

    let mut window = Window::with(listed());
    let asks = |to: &str| Message::AsksToMoveTheProgram {
        program: THUNDERBIRD.to_owned(),
        to: to.to_owned(),
    };
    let offered: Vec<Message> = window
        .app()
        .places_menu(THUNDERBIRD)
        .into_iter()
        .flatten()
        .map(|entry| entry.means)
        .collect();

    assert!(matches!(
        &offered[..],
        [
            Message::AsksToMoveTheProgram { to: first, .. },
            Message::AsksToMoveTheProgram { to: second, .. },
            Message::ChoosesAProgram(_),
        ] if first != THUNDERBIRD && second != THUNDERBIRD
    ));

    window.says(asks(THUNDERBIRD));

    assert!(window.app().asking.is_none());

    window.says(Message::ChoosesAProgram(THUNDERBIRD.to_owned()));

    assert_eq!(
        window.errands(),
        [Errand::ChoosesAProgram(THUNDERBIRD.to_owned())]
    );

    window.answers(Answer::ChoseAProgram {
        program: THUNDERBIRD.to_owned(),
        to: Some(NEW.to_owned()),
    });

    assert_eq!(window.errands(), []);

    window.says(Message::MovesTheProgram);

    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::HasMoved {
            program: THUNDERBIRD.to_owned(),
            to: NEW.to_owned(),
        }])]
    );
    assert_eq!(window.app().page, Page::Program(NEW.to_owned()));
}

#[test]
fn passwords_of_kde_are_offered_only_where_it_keeps_some() {
    let mut window = Window::with(listed());

    window.says(Message::Goes(Page::Ring(USUAL.to_owned())));

    assert!(!window.drawn().contains("KDE"));

    window.says(Message::AsksToBringOver(Desktop::Kde));

    assert!(window.app().asking.is_none());

    window.answers(Answer::FoundWallets(kept_in(&made_wallets())));

    assert!(window.drawn().contains("KDE has saved passwords too"));
}

#[test]
fn a_wallet_is_opened_counted_and_brought_over_only_when_it_is_wished() {
    let mut window = Window::with(listed());
    let wallets = kept_in(&made_wallets());
    let [usual, old] = &wallets[..] else {
        panic!("two wallets were made");
    };
    let opens = |wallet: &Wallet, password| Errand::OpensAWallet {
        wallet: wallet.clone(),
        password: Secret::of(password),
    };

    window.answers(Answer::FoundWallets(wallets.clone()));
    window.says(Message::AsksToBringOver(Desktop::Kde));
    window.says(Message::TypedTheWalletPassword(Secret::of("wrong")));
    window.says(Message::OpensTheWallet);
    window.says(Message::OpensTheWallet);

    assert_eq!(window.errands(), [opens(usual, "wrong")]);

    window.answers(Answer::WalletOpened(Err(NotBroughtOver::NotThePassword)));

    assert!(window.drawn().contains("Wrong password"));

    window.says(Message::ChoosesTheWallet(old.clone()));
    window.says(Message::TypedTheWalletPassword(Secret::default()));
    window.says(Message::OpensTheWallet);

    assert_eq!(window.errands(), [opens(old, "")]);

    window.answers(Answer::WalletOpened(Ok(InTheWallet {
        many: 3,
        missing: 2,
    })));

    assert!(window.drawn().contains("2 items will be imported."));
    assert!(window.drawn().contains("1 item is already in your keyring"));

    window.says(Message::TakesTheWalletIn);
    window.says(Message::TakesTheWalletIn);

    assert_eq!(window.errands(), [Errand::TakesTheWalletIn]);

    window.answers(Answer::CameOver(Ok(2)));

    assert!(window.app().asking.is_none());
}

#[test]
fn whether_it_asks_is_told_to_the_keyring_and_not_to_the_settings() {
    let mut window = Window::with(listed());

    assert!(window.app().listed.asks);

    window.says(Message::AsksBeforeReading(false));

    assert!(!window.app().listed.asks);
    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::AsksBeforeReading(false)])]
    );
}

#[test]
fn an_older_file_and_another_keyring_are_told_of_above_the_page_until_they_are_settled() {
    let mut window = Window::with(Listed {
        heed: Some(Heed::AnotherFileWasPutThere),
        answered_by_another: Some("GNOME Keyring".to_owned()),
        ..listed()
    });

    assert!(window.drawn().contains("replaced by"));
    assert!(window.drawn().contains("GNOME Keyring"));

    window.says(Message::TakesTheHeed);

    assert!(!window.drawn().contains("replaced by"));
    assert!(window.drawn().contains("GNOME Keyring"));
    assert_eq!(
        window.errands(),
        [Errand::Tells(vec![Request::HeedIsTaken])]
    );
}

#[test]
fn what_gnome_keeps_is_found_beside_kde_and_asks_for_no_password_where_it_has_none() {
    let folder = env::temp_dir().join(format!("vde-keyring-gnome-{}", process::id()));
    let made = made_wallets().join("../keyrings");

    fs::create_dir_all(folder.join("keyrings")).unwrap();
    fs::create_dir_all(folder.join("kwalletd")).unwrap();
    fs::copy(
        made.join("Open_for_all.keyring"),
        folder.join("keyrings/Open_for_all.keyring"),
    )
    .unwrap();
    fs::copy(
        made_wallets().join("kdewallet.kwl"),
        folder.join("kwalletd/kdewallet.kwl"),
    )
    .unwrap();

    let (hands, _) = hands(Vec::new());
    let found = hands.with_wallets_in(&folder).does(Errand::FindsWallets);
    let mut window = Window::with(listed());

    for answer in found {
        window.answers(answer);
    }

    window.says(Message::Goes(Page::Ring(USUAL.to_owned())));

    assert_eq!(
        window.app().others_that_keep(),
        [Desktop::Kde, Desktop::Gnome]
    );
    assert!(window.drawn().contains("GNOME has saved passwords too"));

    window.says(Message::AsksToBringOver(Desktop::Gnome));

    assert!(window.drawn().contains("without a password"));

    window.says(Message::AsksToBringOver(Desktop::Kde));

    assert!(
        window
            .drawn()
            .contains("Enter the password that protects them in KDE")
    );

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_wallet_that_was_opened_is_let_go_of_once_nobody_waits_for_it() {
    let mut window = Window::with(listed());
    let opened = || {
        Answer::WalletOpened(Ok(InTheWallet {
            many: 1,
            missing: 1,
        }))
    };

    window.answers(Answer::FoundWallets(kept_in(&made_wallets())));
    window.says(Message::AsksToBringOver(Desktop::Kde));
    window.says(Message::OpensTheWallet);
    window.answers(opened());
    window.errands();
    window.says(Message::ClosesTheDialog);

    assert_eq!(window.errands(), [Errand::LeavesTheWallet]);

    window.answers(opened());

    assert_eq!(window.errands(), [Errand::LeavesTheWallet]);
}

#[test]
fn what_is_in_a_wallet_reaches_the_keeper_sealed_and_what_is_there_is_not_counted() {
    let folder = env::temp_dir().join(format!("vde-keyring-kde-{}", process::id()));
    let wallets = folder.join("kwalletd");

    fs::create_dir_all(&wallets).unwrap();

    for name in ["kdewallet.kwl", "kdewallet.salt"] {
        fs::copy(made_wallets().join(name), wallets.join(name)).unwrap();
    }

    let there = Item {
        attributes: [("server", "test2"), ("user", "help"), ("type", "plaintext")]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into(),
        ..Item::default()
    };
    let with = |items| {
        Reply::Listed(Listed {
            rings: vec![Ring {
                id: USUAL.to_owned(),
                items,
                ..Ring::default()
            }],
            ..Listed::default()
        })
    };

    let (hands, heard) = hands(vec![vec![
        with(vec![there]),
        with(Vec::new()),
        Reply::BroughtBack { many: 1 },
        Reply::IsClosed,
    ]]);
    let mut hands = hands.with_wallets_in(&folder);

    let [Answer::FoundWallets(found)] = &hands.does(Errand::FindsWallets)[..] else {
        panic!("the wallet was not found");
    };
    let mut opens = |password| {
        hands.does(Errand::OpensAWallet {
            wallet: found[0].clone(),
            password: Secret::of(password),
        })
    };
    let holds = |missing| Answer::WalletOpened(Ok(InTheWallet { many: 1, missing }));

    assert_eq!(
        opens("wrong"),
        [Answer::WalletOpened(Err(NotBroughtOver::NotThePassword))]
    );
    assert_eq!(opens("password"), [holds(0)]);
    assert_eq!(opens("password"), [holds(1)]);

    let answers = hands.does(Errand::TakesTheWalletIn);

    assert_eq!(answers[0], Answer::CameOver(Ok(1)));
    assert_eq!(
        hands.does(Errand::TakesTheWalletIn)[0],
        Answer::CameOver(Ok(0))
    );

    let told: Vec<String> = heard.try_iter().collect();

    assert!(told.iter().any(|told| told.starts_with("BringsBack")));
    assert!(told.iter().all(|told| !told.contains("ttttt")));
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn no_debug_output_shows_a_value() {
    let mut window = Window::with(listed());

    window.reveals(&mail(), MAIL_SECRET);
    window.says(Message::Changes(calendar()));
    window.says(Message::Typed(Secret::of(TOKEN_SECRET)));
    window.says(Message::Saves);
    window.says(Message::Copies(mail()));

    let answer = Message::Answered(Answer::Revealed(
        mail(),
        Purpose::Copy,
        Bytes::of(MAIL_SECRET.as_bytes()),
    ));
    let told = format!("{answer:?}");

    window.says(answer);

    let wishes = window.wishes();
    let told = format!("{told}{:?}{wishes:?}", window.app());

    assert!(!told.contains(MAIL_SECRET), "{told}");
    assert!(!told.contains(TOKEN_SECRET), "{told}");
}

#[test]
fn the_window_narrows_by_leaving_out_the_pane_and_then_by_folding_the_sidebar() {
    let mut window = Window::with(listed());
    let is_drawn_at = |window: &mut Window, width: u32| {
        window.face.is_sized(width, 660);

        let drawn = window.drawn();

        (
            drawn.contains("Apps with access"),
            drawn.contains("Keyrings"),
        )
    };

    assert_eq!(is_drawn_at(&mut window, 1000), (true, true));
    assert_eq!(is_drawn_at(&mut window, 780), (false, true));
    assert_eq!(is_drawn_at(&mut window, 640), (false, false));
}

#[test]
fn the_others_are_shut_out_only_once_the_keeper_has_answered_this_program() {
    let standing = stands(false, false);
    let (mut hands, heard) = hands(vec![
        vec![Reply::Stands(standing), Reply::Stands(standing)],
        vec![Reply::Stands(standing)],
    ]);

    assert_eq!(hands.does(Errand::Looks), [Answer::Stands(standing)]);

    hands.does(Errand::Looks);
    hands.does(Errand::Reconnects);

    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [
            "connects",
            "Stands",
            "shuts out",
            "Stands",
            "connects",
            "Stands",
            "shuts out"
        ]
    );
}

#[test]
fn the_others_are_shut_out_even_where_the_keeper_is_not_reached_or_does_not_answer() {
    for (lines, told) in [
        (vec![], vec!["connects", "shuts out"]),
        (vec![vec![]], vec!["connects", "Stands", "shuts out"]),
    ] {
        let (mut hands, heard) = hands(lines);

        hands.does(Errand::Looks);

        assert_eq!(heard.try_iter().collect::<Vec<_>>(), told);
    }
}

#[test]
fn a_line_that_broke_and_was_opened_anew_shuts_the_others_out_again() {
    let standing = stands(false, false);
    let (mut hands, heard) = hands(vec![
        vec![Reply::Stands(standing)],
        vec![Reply::Stands(standing)],
    ]);

    hands.does(Errand::Looks);

    assert_eq!(hands.does(Errand::Looks), [Answer::Lost]);

    hands.does(Errand::Looks);

    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [
            "connects",
            "Stands",
            "shuts out",
            "Stands",
            "connects",
            "Stands",
            "shuts out"
        ]
    );
}

#[test]
fn a_keeper_that_cannot_be_reached_or_stops_answering_is_told_of() {
    let (mut hands, _heard) = hands(vec![vec![]]);

    assert_eq!(hands.does(Errand::Looks), [Answer::Lost]);
    assert_eq!(hands.does(Errand::Looks), [Answer::Lost]);
}

#[test]
fn the_password_of_this_computer_is_checked_before_the_keeper_is_asked_to_open() {
    let (checker, folder) = checker_that_takes("right", "checked");
    let standing = stands(false, false);
    let open = Stands {
        is_open: true,
        ..standing
    };
    let (hands, heard) = hands(vec![vec![
        Reply::Done,
        Reply::Stands(open),
        Reply::Listed(listed()),
    ]]);

    let mut hands = hands.checking(
        move || {
            Some(Who {
                checker: checker.clone(),
                name: "someone".to_owned(),
            })
        },
        |_| Duration::ZERO,
    );
    let opens = |password: &str| Errand::Opens {
        recipe: standing.recipe,
        password: Secret::of(password),
        is_former: false,
    };

    assert_eq!(hands.does(opens("wrong")), [Answer::NotThePassword]);
    assert_eq!(heard.try_iter().count(), 0);

    assert_eq!(
        hands.does(opens("right")),
        [
            Answer::Opened,
            Answer::Stands(open),
            Answer::Listed(listed())
        ]
    );
    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [
            "connects",
            "opens checked=true",
            "shuts out",
            "Stands",
            "Lists"
        ]
    );

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_former_password_is_given_to_the_keeper_as_it_is() {
    let standing = stands(false, true);
    let (hands, heard) = hands(vec![vec![Reply::WrongKey, Reply::Stands(standing)]]);
    let mut hands_that_cannot_check = hands.checking(|| None, |_| Duration::ZERO);

    let answers = hands_that_cannot_check.does(Errand::Opens {
        recipe: standing.recipe,
        password: Secret::of("former"),
        is_former: true,
    });

    assert_eq!(answers, [Answer::WrongKey, Answer::Stands(standing)]);
    assert_eq!(
        heard.try_iter().nth(1),
        Some("opens checked=false".to_owned())
    );
}

#[test]
fn a_refused_change_is_told_and_the_rest_is_left() {
    let open = stands(true, false);
    let (mut hands, heard) = hands(vec![vec![
        Reply::IsNotThere,
        Reply::Stands(open),
        Reply::Listed(Listed::default()),
    ]]);

    let answers = hands.does(forgets(&[mail(), calendar()]));

    assert_eq!(answers[0], Answer::Refused(Refusal::Gone));
    assert_eq!(answers.len(), 3);
    assert_eq!(
        heard
            .try_iter()
            .filter(|asked| asked.starts_with("Changes"))
            .count(),
        1
    );
}

#[test]
fn a_saved_copy_is_written_for_the_person_alone_and_takes_the_place_of_what_was_there() {
    let folder = env::temp_dir().join(format!("vde-keyring-copy-{}", process::id()));
    let to = folder.join("copy.vde-keyring");

    fs::create_dir_all(&folder).unwrap();
    fs::write(&to, "what was there").unwrap();
    fs::set_permissions(&to, fs::Permissions::from_mode(0o644)).unwrap();
    written_for_the_person_alone(&to, b"closed").unwrap();

    assert_eq!(fs::read(&to).unwrap(), b"closed");
    assert_eq!(
        fs::metadata(&to).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_tick_in_the_menu_of_a_keyring_never_stands_for_something_still_to_be_done() {
    let window = Window::with(listed());

    let offers_a_tick = window
        .app()
        .ring_menu("work")
        .iter()
        .flatten()
        .any(|entry| entry.icon == Icon::Check);

    assert!(!offers_a_tick);
}

#[test]
fn a_password_typed_into_a_dialog_is_shown_by_its_eye_and_hidden_again_in_the_next_dialog() {
    let mut window = Window::with(listed());

    window.says(Message::AsksToSaveACopy);
    window.says(Message::TypedTheFirst(Secret::of("lantern")));

    assert!(!window.app().shows_what_is_typed);

    window.says(Message::ShowsWhatIsTyped);

    assert!(window.app().shows_what_is_typed);

    window.says(Message::ClosesTheDialog);
    window.says(Message::AsksToSaveACopy);

    assert!(!window.app().shows_what_is_typed);
}

#[test]
fn keyring_views_pass_the_window_check() {
    let mut window = Window::with(listed());

    window.face.is_sized(960, 640);
    window.face.check().assert_clean();
}
