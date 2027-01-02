use vde_config::{Page, Settings, Start, StartButton, StartPage, StartPart, StartPlace};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_programs::Entry;
use vde_start::{Chosen, name_of_a_page, name_of_a_part, name_of_a_place};
use vde_toolkit::{
    Offscreen,
    wayland::{Pointed, PointerButton},
    widgets::Measure,
};

use super::{Asked, fill};
use crate::{
    Message, SettingsApp,
    sheet::{Body, Sheet},
    words,
};

const APPS: [&str; 4] = ["Files", "Heron", "Mail", "Notes"];

fn a_page() -> Offscreen<SettingsApp> {
    let mut settings = Settings::default();

    settings.start.pinned = ["files", "heron", "mail"].map(str::to_owned).into();

    let mut app = SettingsApp {
        page: Page::Start,
        settings: settings.clone(),
        ..SettingsApp::default()
    };

    app.shortcuts.programs = APPS
        .map(|name| Entry::of_a_command(name.to_owned(), name.to_lowercase()))
        .map(|entry| Entry {
            id: entry.name.to_lowercase(),
            ..entry
        })
        .into();

    let mut page = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 17.0));

    page.is_sized(1060, 1900);
    page
}

fn middle_of(page: &Offscreen<SettingsApp>, told: &str) -> (f64, f64) {
    let at = page.lies_where(told).unwrap_or_else(|| panic!("no {told}"));

    page.on_the_surface((at.x + at.width / 2.0, at.y + at.height / 2.0))
}

fn points(page: &mut Offscreen<SettingsApp>, (x, y): (f64, f64)) {
    page.points(Pointed::Moved { x, y });
}

fn presses(page: &mut Offscreen<SettingsApp>) {
    page.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
}

fn lets_go(page: &mut Offscreen<SettingsApp>) {
    page.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

fn picks_up(page: &mut Offscreen<SettingsApp>, what: &Chosen) {
    let (x, y) = middle_of(page, &what.to_string());

    points(page, (x, y));
    presses(page);
    points(page, (x + 3.0, y + 12.0));
}

fn says(page: &mut Offscreen<SettingsApp>, asked: Asked) {
    page.says(Message::StartMenu(asked));
}

fn strikes(page: &mut Offscreen<SettingsApp>, key: Key) {
    page.types(&KeyEvent::pressed(key, Modifiers::NONE));
}

fn saved(page: &Offscreen<SettingsApp>) -> &Start {
    &page.app().settings.start
}

fn has(page: &mut Offscreen<SettingsApp>, wanted: &str) -> bool {
    page.reads_aloud().iter().any(|told| told.contains(wanted))
}

#[test]
fn a_click_on_an_item_chooses_it_and_opens_nothing() {
    let mut page = a_page();
    let all = Chosen::Page(StartPage::All);

    let at = middle_of(&page, &all.to_string());

    points(&mut page, at);
    presses(&mut page);
    lets_go(&mut page);

    assert_eq!(page.app().start_menu.chosen, Some(all));
    assert!(has(&mut page, words::start_hide()));
    assert_eq!(saved(&page).pages, Start::default().pages);
}

#[test]
fn a_pinned_app_is_carried_to_its_new_place_and_kept_once_it_is_let_go() {
    let mut page = a_page();
    let mail = Chosen::App("mail".to_owned());

    let (x, y) = middle_of(&page, &Chosen::App("files".to_owned()).to_string());

    picks_up(&mut page, &mail);
    points(&mut page, (x, y));
    points(&mut page, (x - 2.0, y));

    assert_eq!(saved(&page).pinned, ["files", "heron", "mail"]);

    lets_go(&mut page);

    assert_eq!(saved(&page).pinned, ["mail", "files", "heron"]);
    assert_eq!(page.app().start_menu.chosen, Some(mail));
}

#[test]
fn what_is_carried_off_the_menu_is_gone_and_can_be_brought_back() {
    let mut page = a_page();
    let downloads = Chosen::Place(StartPlace::Downloads);

    picks_up(&mut page, &downloads);
    points(&mut page, (500.0, 1500.0));
    lets_go(&mut page);

    assert!(!saved(&page).places.contains(&StartPlace::Downloads));

    says(&mut page, Asked::Undo);

    assert_eq!(saved(&page).places, Start::default().places);

    says(&mut page, Asked::TakeOff(downloads.clone()));

    assert!(!saved(&page).places.contains(&StartPlace::Downloads));

    says(&mut page, Asked::Bring(downloads));

    assert_eq!(saved(&page).places.last(), Some(&StartPlace::Downloads));
}

#[test]
fn nothing_below_the_preview_moves_until_what_is_carried_off_is_let_go() {
    const BELOW: &str = "pin an app to the start menu";

    let mut page = a_page();
    let settings = Chosen::Place(StartPlace::Downloads);

    says(&mut page, Asked::Choose(settings.clone()));

    let stood = middle_of(&page, BELOW);

    picks_up(&mut page, &settings);

    for down in [200.0, 500.0, 300.0, 700.0] {
        points(&mut page, (500.0, down));

        assert_eq!(middle_of(&page, BELOW), stood, "{down}");
    }

    points(&mut page, (500.0, 1500.0));
    lets_go(&mut page);

    assert!(!saved(&page).places.contains(&StartPlace::Downloads));
    assert_eq!(page.app().start_menu.chosen, None);
}

#[test]
fn arrows_move_what_is_chosen_and_delete_hides_it() {
    let mut page = a_page();
    let files = Chosen::App("files".to_owned());

    says(&mut page, Asked::Choose(files.clone()));
    strikes(&mut page, Key::Right);

    assert_eq!(saved(&page).pinned, ["heron", "files", "mail"]);

    strikes(&mut page, Key::Delete);

    assert_eq!(saved(&page).pinned, ["heron", "mail"]);
    assert_eq!(
        page.app().start_menu.chosen,
        Some(Chosen::App("mail".to_owned()))
    );

    strikes(&mut page, Key::Delete);
    strikes(&mut page, Key::Delete);

    assert!(saved(&page).pinned.is_empty());
    assert_eq!(page.app().start_menu.chosen, None);
}

#[test]
fn what_is_hidden_is_offered_below_and_comes_back_with_a_click() {
    let mut page = a_page();
    let recent = Chosen::Page(StartPage::Recent);

    let is_offered = |page: &Offscreen<SettingsApp>| {
        page.lies_where(&format!("add {}", name_of_a_page(StartPage::Recent)))
            .is_some()
    };

    assert!(!is_offered(&page));

    says(&mut page, Asked::TakeOff(recent.clone()));

    assert!(is_offered(&page));

    says(&mut page, Asked::Bring(recent));

    assert!(!is_offered(&page));
    assert!(saved(&page).pages.contains(&StartPage::Recent));
}

#[test]
fn what_is_shown_again_stands_where_it_usually_does() {
    let mut page = a_page();

    says(&mut page, Asked::Bring(Chosen::Part(StartPart::MostUsed)));

    assert_eq!(
        saved(&page).parts,
        [StartPart::Pinned, StartPart::MostUsed, StartPart::Recent]
    );
}

#[test]
fn power_stays_whatever_is_done_to_it() {
    let mut page = a_page();
    let power = Chosen::Button(StartButton::Power);

    says(&mut page, Asked::Choose(power.clone()));

    assert!(has(&mut page, words::start_power_stays()));
    assert!(!has(&mut page, words::start_hide()));

    says(&mut page, Asked::TakeOff(power));
    strikes(&mut page, Key::Delete);

    assert_eq!(saved(&page).buttons, Start::default().buttons);
}

#[test]
fn a_folder_of_the_persons_own_stands_among_the_others() {
    let mut page = a_page();
    let folder = StartPlace::Own("/home/alex/Festival".into());

    says(&mut page, Asked::FolderToAdd("/home/alex/Festival".into()));

    assert_eq!(saved(&page).places.last(), Some(&folder));
    assert!(has(&mut page, &name_of_a_place(&folder)));
    assert_eq!(page.app().start_menu.chosen, Some(Chosen::Place(folder)));
}

#[test]
fn undo_goes_back_one_change_at_a_time_and_reset_keeps_the_apps_that_are_pinned() {
    let mut page = a_page();

    says(&mut page, Asked::TakeOff(Chosen::Page(StartPage::Recent)));
    std::thread::sleep(std::time::Duration::from_millis(650));
    says(&mut page, Asked::TakeOff(Chosen::Part(StartPart::Recent)));
    says(&mut page, Asked::Undo);

    assert!(!saved(&page).pages.contains(&StartPage::Recent));

    says(&mut page, Asked::AsAtFirst);

    assert_eq!(saved(&page).pages, Start::default().pages);
    assert_eq!(saved(&page).pinned, ["files", "heron", "mail"]);
}

#[test]
fn every_part_of_the_menu_has_a_row_that_search_finds() {
    let app = SettingsApp::default();
    let mut sheet = Sheet::of(&app.settings);

    fill(&mut sheet, &app);

    let names: Vec<String> = sheet
        .groups
        .into_iter()
        .flat_map(|group| match group.body {
            Body::Rows(rows) => rows,
            Body::Free(_) => Vec::new(),
        })
        .map(|row| row.name)
        .collect();

    for wanted in StartPage::ALL
        .map(name_of_a_page)
        .into_iter()
        .chain([name_of_a_part(StartPart::MostUsed)])
        .chain([words::start_position(), words::start_sidebar()])
    {
        assert!(names.iter().any(|name| name == wanted), "{wanted}");
    }

    for place in StartPlace::ALL {
        assert!(names.contains(&name_of_a_place(&place)), "{place:?}");
    }
}
