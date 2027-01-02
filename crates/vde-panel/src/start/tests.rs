use std::time::SystemTime;

use vde_core::{Key, KeyEvent, Modifiers};
use vde_dates::Dates;
use vde_programs::{Action, Entry, Group, Kind};
use vde_search::{Ending, Learned, OwnFile};
use vde_start::{Chosen, Item};
use vde_status::Leaving;
use vde_toolkit::{
    Crew, Offscreen,
    config::{Settings, StartButton, StartPage, StartPart},
    widgets::{Icon, Measure},
};
use vde_words::common;

use super::{Asked, Lately, NAME, Sort, Start, menu_of, moved_among_the_shown};
use crate::{Message, Panel, faces::Known, words};

fn entry(name: &str, about: &str, group: Group) -> Entry {
    Entry {
        id: name.to_lowercase(),
        name: name.to_owned(),
        about: about.to_owned(),
        kind: Kind::Other,
        group,
        icon: None,
        window: None,
        command: name.to_lowercase(),
        folder: None,
        needs: None,
        is_in_a_terminal: false,
        opens: Vec::new(),
        actions: Vec::new(),
    }
}

fn start_with(programs: &[(&str, &str, Group)]) -> Start {
    let mut start = Start::default();

    start.learn(
        programs
            .iter()
            .map(|(name, about, group)| Known {
                entry: Some(entry(name, about, *group)),
                picture: None,
            })
            .collect(),
    );
    start
}

fn names(start: &Start, places: Vec<usize>) -> Vec<&str> {
    places
        .into_iter()
        .filter_map(|place| start.programs[place].name())
        .collect()
}

fn names_of_the_results(start: &Start) -> Vec<(Sort, String)> {
    start
        .results()
        .into_iter()
        .map(|result| (result.sort, result.name))
        .collect()
}

fn typed(start: &mut Start, text: &str) {
    start.search.seek(text.to_owned(), |_| {});
    start.take(Asked::Typed(text.to_owned()));
}

fn written(start: &Start, settings: &Settings) -> String {
    let leaf = start.leaf(settings, &[], &Dates::of_the_person(settings.time.hours));

    format!("{:?}", leaf.view)
}

fn file(name: &str) -> OwnFile {
    OwnFile {
        name: name.to_owned(),
        place: "Documents".to_owned(),
        path: format!("/home/alex/Documents/{name}").into(),
    }
}

#[test]
fn another_person_is_offered_among_the_ways_of_leaving_only_where_there_may_be_one() {
    let mut start = Start::default();
    let is_offered = |start: &Start| {
        start.power()()
            .iter()
            .flatten()
            .any(|entry| entry.text == common::switch_person())
    };

    assert!(!is_offered(&start));

    start.take(Asked::Learned(Learned::MaySwitchPerson(true)));

    assert!(is_offered(&start));
}

#[test]
fn power_is_at_the_foot_whatever_the_settings_say_and_before_more_is_known() {
    let mut start = Start::default();
    let mut settings = Settings::default();

    let is_there =
        |start: &Start, settings: &Settings| written(start, settings).contains(words::power());
    let ends = |start: &Start| -> Vec<String> {
        start.power()()
            .into_iter()
            .flatten()
            .map(|entry| entry.text)
            .collect()
    };
    let named = |ends: &[Leaving]| -> Vec<String> {
        ends.iter()
            .map(|end| Ending::Machine(*end).name().to_owned())
            .collect()
    };

    for buttons in [
        vec![],
        vec![StartButton::Lock, StartButton::LogOut],
        vec![StartButton::Power],
    ] {
        settings.start.buttons = buttons;

        assert!(is_there(&start, &settings), "{:?}", settings.start.buttons);
    }

    assert_eq!(ends(&start), named(&[Leaving::Restart, Leaving::TurnOff]));

    start.take(Asked::Learned(Learned::Ends(Leaving::ALL.to_vec())));

    assert_eq!(ends(&start), named(&Leaving::ALL));
}

#[test]
fn programs_are_found_by_name_first_and_then_by_what_they_are() {
    let mut start = start_with(&[
        ("Web Browser", "Reads pages", Group::Internet),
        ("Files", "Browses folders", Group::System),
        ("Brow", "", Group::Other),
        ("Notes", "Writes text", Group::Tools),
    ]);

    typed(&mut start, "brow");

    assert_eq!(
        names(&start, start.sought()),
        ["Brow", "Web Browser", "Files"]
    );
    assert!(matches!(start.first(), Some(Message::Begin(program)) if program.name == "Brow"));

    typed(&mut start, "browser notes");

    assert!(start.first().is_none());
}

#[test]
fn it_opens_on_what_is_pinned_and_else_on_all_programs() {
    let mut start = start_with(&[("Notes", "", Group::Tools)]);
    let mut settings = Settings::default();

    assert_eq!(start.page(&settings), StartPage::All);

    settings.start.pinned = vec!["notes".to_owned()];

    assert_eq!(start.page(&settings), StartPage::Pinned);

    start.take(Asked::Shown(StartPage::All));

    assert_eq!(start.page(&settings), StartPage::All);
}

#[test]
fn arrows_go_between_what_is_pinned_and_all_programs_until_something_is_typed() {
    let mut start = start_with(&[("Notes", "", Group::Tools), ("Chess", "", Group::Games)]);
    let mut settings = Settings::default();

    settings.start.pinned = vec!["notes".to_owned()];

    for (by, shown) in [
        (1, Some(StartPage::All)),
        (1, Some(StartPage::Recent)),
        (1, None),
        (-1, Some(StartPage::All)),
        (-1, Some(StartPage::Pinned)),
        (-1, None),
    ] {
        let turned = start.turned(&settings, by);

        assert_eq!(
            turned.as_ref().map(|asked| match asked {
                Asked::Shown(pane) => *pane,
                _ => unreachable!(),
            }),
            shown
        );

        if let Some(turned) = turned {
            start.take(turned);
        }
    }

    typed(&mut start, "no");

    assert!(start.turned(&settings, 1).is_none());
}

#[test]
fn everything_that_is_found_stands_in_one_list_with_apps_first_and_can_be_kept_to_one_sort() {
    let mut start = start_with(&[("Filelight", "", Group::System)]);

    typed(&mut start, "fi");
    start.take(Asked::Learned(Learned::Files(vec![file("field notes.md")])));

    let all = names_of_the_results(&start);

    assert_eq!(all[0], (Sort::Apps, "Filelight".to_owned()));
    assert!(all.contains(&(Sort::Files, "field notes.md".to_owned())));

    start.take(Asked::Sorted(Sort::Files));

    let shown = written(&start, &Settings::default());

    assert!(shown.contains("field notes.md") && !shown.contains("Filelight"));
    assert!(matches!(start.first(), Some(Message::OpenTheFile(_))));
}

#[test]
fn what_is_found_without_an_app_is_shown_and_only_nothing_at_all_says_no_results() {
    let mut start = start_with(&[("Notes", "", Group::Tools)]);
    let settings = Settings::default();

    typed(&mut start, "bluetooth");

    let shown = written(&start, &settings);

    assert!(shown.contains("Bluetooth"));
    assert!(!shown.contains(words::nothing_called_that()));

    typed(&mut start, "zzzz");

    let shown = written(&start, &settings);

    assert!(shown.contains(words::nothing_called_that()));
}

#[test]
fn a_sum_comes_before_everything_else_and_enter_copies_it() {
    let mut start = start_with(&[("2 + 2", "", Group::Games)]);

    typed(&mut start, "2 + 2");

    assert!(matches!(start.first(), Some(Message::Copy(sum)) if sum == "4"));
}

#[test]
fn enter_opens_a_settings_page_or_a_file_where_no_program_is_called_so() {
    let mut start = start_with(&[("Notes", "", Group::Tools)]);

    typed(&mut start, "bluetooth");

    assert!(matches!(
        start.first(),
        Some(Message::OpenTheSettings("Bluetooth"))
    ));

    typed(&mut start, "firewood");
    start.take(Asked::Learned(Learned::Files(vec![file("firewood.ods")])));

    assert!(matches!(
        start.first(),
        Some(Message::OpenTheFile(path)) if path.ends_with("firewood.ods")
    ));

    typed(&mut start, "firewood list");

    assert!(start.first().is_none());
}

#[test]
fn a_right_click_offers_what_else_the_program_does_and_checks_where_it_is_kept() {
    let mut browser = entry("Browser", "", Group::Internet);
    let mut settings = Settings::default();

    browser.actions = vec![Action {
        name: "New window".to_owned(),
        command: "browser --new-window".to_owned(),
    }];
    settings.start.pinned = vec!["browser".to_owned()];

    let menu = menu_of(&browser, &settings)();
    let said: Vec<Vec<(Icon, &str)>> = menu
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|entry| (entry.icon, entry.text.as_str()))
                .collect()
        })
        .collect();

    assert_eq!(
        said,
        [
            vec![(Icon::Plus, "New window")],
            vec![
                (Icon::Blank, "Pin to taskbar"),
                (Icon::Close, "Unpin from Start"),
            ],
            vec![(Icon::Settings, "Start menu settings")],
        ]
    );
    assert!(matches!(
        &menu[0][0].means,
        Message::Begin(program) if program.command == "browser --new-window"
    ));
}

#[test]
fn enter_says_yes_to_a_question_and_escape_only_puts_it_away() {
    let mut start = Start::default();

    assert!(matches!(start.entered(&[]), Message::Start(Asked::First)));
    assert!(start.backs_out().is_none());

    start.take(Asked::End(Some(Ending::LogOut)));

    assert!(matches!(start.entered(&[]), Message::End(Ending::LogOut)));
    assert!(matches!(
        start.backs_out(),
        Some(Message::Start(Asked::End(None)))
    ));
}

#[test]
fn escape_clears_what_was_typed_before_it_closes_the_menu() {
    let settings = Settings::default();
    let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
    let measure = Measure::like(1.0, 8.0, 17.0);
    let escape = KeyEvent::pressed(Key::Escape, Modifiers::NONE);

    let mut bar = Offscreen::of(panel, &settings, measure);

    bar.is_sized(900, 48);
    bar.raises_what_opens();
    bar.raises(NAME);
    bar.types(&KeyEvent {
        text: "q".to_owned(),
        ..KeyEvent::pressed(Key::Letter('q'), Modifiers::NONE)
    });

    assert_eq!(bar.app().start.search.typed(), "q");

    bar.types(&escape);

    assert_eq!(bar.app().start.search.typed(), "");
    assert!(bar.raised().is_some());

    bar.types(&KeyEvent {
        text: "w".to_owned(),
        ..KeyEvent::pressed(Key::Letter('w'), Modifiers::NONE)
    });

    assert_eq!(bar.app().start.search.typed(), "w");

    bar.types(&escape);
    bar.types(&escape);

    assert!(bar.raised().is_none());
}

#[test]
fn a_heading_is_hidden_right_where_it_stands_and_leads_to_its_settings() {
    let mut start = start_with(&[("Notes", "", Group::Tools)]);
    let mut settings = Settings::default();

    settings.start.pinned = vec!["notes".to_owned()];
    settings.start.parts = vec![StartPart::Pinned, StartPart::Recent];
    start.take(Asked::Lately(
        vec![Lately {
            file: file("firewood.ods"),
            when: SystemTime::UNIX_EPOCH,
            picture: None,
        }],
        Vec::new(),
    ));

    let hand = start.hands(&settings)(&Item::Of(Chosen::Part(StartPart::Recent)));
    let menu = hand.menu.unwrap()();

    assert!(matches!(
        &menu[0][0].means,
        Message::HideInStart(Chosen::Part(StartPart::Recent))
    ));
    assert!(matches!(
        &menu[0][1].means,
        Message::SetUpStart(Chosen::Part(StartPart::Recent))
    ));
    assert!(written(&start, &settings).contains("firewood.ods"));

    settings.start.parts = vec![StartPart::Pinned];

    assert!(!written(&start, &settings).contains("firewood.ods"));
}

#[test]
fn an_app_is_sorted_among_what_is_seen_and_what_is_not_installed_keeps_its_place() {
    let all = ["files", "gone", "notes", "chess"].map(str::to_owned);
    let shown = ["files", "notes", "chess"];

    assert_eq!(
        moved_among_the_shown(&all, &shown, "chess", 1),
        ["files", "gone", "chess", "notes"]
    );
    assert_eq!(
        moved_among_the_shown(&all, &shown, "files", 2),
        ["gone", "notes", "chess", "files"]
    );
}

#[test]
fn what_was_typed_and_which_list_was_shown_is_forgotten_when_it_closes() {
    let mut start = start_with(&[("Notes", "", Group::Tools)]);
    let settings = Settings::default();

    let before = start.page(&settings);
    let other = if before == StartPage::All {
        StartPage::Pinned
    } else {
        StartPage::All
    };

    start.take(Asked::Shown(other));
    start.search.seek("no".to_owned(), |_| {});

    assert_eq!(start.page(&settings), other);

    start.begin(|_| {});

    assert_eq!(start.page(&settings), before);
    assert!(start.search.typed().is_empty());
}

#[test]
fn a_question_is_gone_when_the_menu_opens_anew() {
    let mut start = Start::default();

    start.take(Asked::End(Some(Ending::Machine(Leaving::Restart))));

    assert_eq!(start.ending, Some(Ending::Machine(Leaving::Restart)));

    start.begin(|_| {});

    assert_eq!(start.ending, None);
}
