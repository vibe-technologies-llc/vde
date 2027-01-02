use vde_config::{Page, Part, SeenIcon, Settings, Shows};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_taskbar::{Chosen, name_of};
use vde_toolkit::{
    Offscreen,
    wayland::{Pointed, PointerButton},
    widgets::Measure,
};

use super::{Asked, Remembered, Tab, fill};
use crate::{
    Message, SettingsApp,
    sheet::{Body, Sheet},
};

fn a_page_with(pinned: &[&str]) -> Offscreen<SettingsApp> {
    let mut settings = Settings::default();

    settings.panel.pinned = pinned.iter().map(|id| (*id).to_owned()).collect();

    let app = SettingsApp {
        page: Page::Panel,
        settings: settings.clone(),
        ..SettingsApp::default()
    };
    let mut page = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 17.0));

    page.is_sized(1060, 1400);
    page
}

fn a_page() -> Offscreen<SettingsApp> {
    a_page_with(&["files", "heron", "mail"])
}

fn middle_of(page: &Offscreen<SettingsApp>, told: &str) -> (f64, f64) {
    let at = page.lies_at(told).unwrap_or_else(|| panic!("no {told}"));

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

fn picks_up(page: &mut Offscreen<SettingsApp>, told: &str) -> (f64, f64) {
    let (x, y) = middle_of(page, told);

    points(page, (x, y));
    presses(page);
    points(page, (x - 12.0, y));
    (x, y)
}

fn strikes(page: &mut Offscreen<SettingsApp>, key: Key) {
    page.types(&KeyEvent::pressed(key, Modifiers::NONE));
}

fn saved(page: &Offscreen<SettingsApp>) -> Vec<Part> {
    page.app().settings.panel.items()
}

fn shown(page: &Offscreen<SettingsApp>) -> Vec<Part> {
    let app = page.app();

    app.taskbar.shown(&app.settings.panel).items()
}

fn says(page: &mut Offscreen<SettingsApp>, asked: Asked) {
    page.says(Message::Taskbar(asked));
}

fn has(page: &mut Offscreen<SettingsApp>, wanted: &str) -> bool {
    page.reads_aloud().iter().any(|told| told.contains(wanted))
}

#[test]
fn a_click_on_an_item_opens_its_settings_below_and_moves_nothing() {
    let mut page = a_page();

    let clock = middle_of(&page, name_of(Part::Time));

    points(&mut page, clock);
    presses(&mut page);
    lets_go(&mut page);

    assert_eq!(page.app().taskbar.chosen, Some(Chosen::Item(Part::Time)));
    assert!(has(&mut page, "Week number"));
    assert_eq!(saved(&page), Part::USUALLY);
}

#[test]
fn an_item_is_carried_to_its_new_place_and_kept_once_it_is_let_go() {
    let mut page = a_page();

    let (x, y) = middle_of(&page, name_of(Part::Start));

    picks_up(&mut page, name_of(Part::Time));
    points(&mut page, (x, y));
    points(&mut page, (x - 2.0, y));

    assert_eq!(shown(&page)[..2], [Part::Time, Part::Start]);
    assert_eq!(saved(&page), Part::USUALLY);

    lets_go(&mut page);

    assert_eq!(saved(&page)[..2], [Part::Time, Part::Start]);
    assert_eq!(saved(&page).len(), Part::USUALLY.len());
}

#[test]
fn an_item_lands_on_the_side_of_the_apps_it_is_let_go_on() {
    let mut page = a_page();

    let first = page.lies_at("files").unwrap();
    let last = page.lies_at("mail").unwrap();
    let y = first.y + first.height / 2.0;

    let after = page.on_the_surface((last.right() + 4.0, y));
    let before = page.on_the_surface((first.x + 1.0, y));

    picks_up(&mut page, name_of(Part::Desks));
    points(&mut page, after);
    lets_go(&mut page);

    assert_eq!(saved(&page)[..3], [Part::Start, Part::Windows, Part::Desks]);

    picks_up(&mut page, name_of(Part::Desks));
    points(&mut page, before);
    lets_go(&mut page);

    assert_eq!(saved(&page)[..3], [Part::Start, Part::Desks, Part::Windows]);
}

#[test]
fn an_item_dragged_off_is_removed_only_when_it_is_let_go_there() {
    let mut page = a_page();

    let (x, y) = picks_up(&mut page, name_of(Part::Time));

    let off = (x, y + 120.0);

    points(&mut page, off);

    assert!(!shown(&page).contains(&Part::Time));

    points(&mut page, (x - 12.0, y));

    assert!(shown(&page).contains(&Part::Time));

    points(&mut page, off);

    assert_eq!(saved(&page), Part::USUALLY);

    lets_go(&mut page);

    assert!(!saved(&page).contains(&Part::Time));
}

#[test]
fn nothing_below_the_preview_moves_until_an_item_dragged_off_is_let_go() {
    let mut page = a_page();

    says(&mut page, Asked::Choose(Chosen::Item(Part::Time)));

    let stood = middle_of(&page, name_of(Part::Search));
    let (x, y) = picks_up(&mut page, name_of(Part::Time));

    for down in [90.0, 300.0, 60.0, 400.0] {
        points(&mut page, (x, y + down));

        assert_eq!(middle_of(&page, name_of(Part::Search)), stood, "{down}");
    }

    lets_go(&mut page);

    assert!(!saved(&page).contains(&Part::Time));
    assert_eq!(page.app().taskbar.chosen, None);
}

#[test]
fn what_is_missing_is_dragged_from_below_into_the_bar_or_comes_with_a_click() {
    let mut page = a_page();

    let between = middle_of(&page, name_of(Part::Desks));

    picks_up(&mut page, name_of(Part::Search));
    points(&mut page, between);

    assert!(shown(&page).contains(&Part::Search));
    assert!(!saved(&page).contains(&Part::Search));

    lets_go(&mut page);

    assert!(saved(&page).contains(&Part::Search));

    let desktop = middle_of(&page, name_of(Part::ShowTheDesktop));

    points(&mut page, desktop);
    presses(&mut page);
    lets_go(&mut page);

    assert!(saved(&page).contains(&Part::ShowTheDesktop));
    assert_eq!(
        page.app().taskbar.chosen,
        Some(Chosen::Item(Part::ShowTheDesktop))
    );
}

#[test]
fn arrows_move_the_chosen_item_and_delete_removes_it_and_chooses_the_next() {
    let mut page = a_page();

    says(&mut page, Asked::Choose(Chosen::Item(Part::Desks)));
    strikes(&mut page, Key::Right);

    assert_eq!(saved(&page).last(), Some(&Part::Desks));

    strikes(&mut page, Key::Right);
    strikes(&mut page, Key::Left);

    assert_eq!(saved(&page), Part::USUALLY);

    strikes(&mut page, Key::Delete);

    assert!(!saved(&page).contains(&Part::Desks));
    assert_eq!(page.app().taskbar.chosen, Some(Chosen::Item(Part::Time)));
}

#[test]
fn apps_are_sorted_unpinned_and_set_up_one_by_one() {
    let pinned = |page: &Offscreen<SettingsApp>| page.app().settings.panel.pinned.clone();
    let mut page = a_page();

    let (x, y) = middle_of(&page, "files");

    picks_up(&mut page, "mail");
    points(&mut page, (x - 2.0, y));
    lets_go(&mut page);

    assert_eq!(pinned(&page), ["mail", "files", "heron"]);
    assert_eq!(
        page.app().taskbar.chosen,
        Some(Chosen::App("mail".to_owned()))
    );
    assert!(has(&mut page, "Badge for new messages"));

    strikes(&mut page, Key::Right);

    assert_eq!(pinned(&page), ["files", "mail", "heron"]);

    strikes(&mut page, Key::Delete);

    assert_eq!(pinned(&page), ["files", "heron"]);
    assert_eq!(saved(&page), Part::USUALLY);
}

#[test]
fn every_change_on_the_page_is_taken_back_by_undo_and_reset_brings_back_what_was_removed() {
    let mut page = a_page();

    says(&mut page, Asked::TakeOff(Part::Time));

    assert!(page.app().taskbar.can_be_undone());

    says(&mut page, Asked::Undo);

    assert_eq!(saved(&page), Part::USUALLY);
    assert!(!page.app().taskbar.can_be_undone());

    says(&mut page, Asked::TakeOff(Part::Time));
    says(&mut page, Asked::AsAtFirst);

    assert_eq!(saved(&page), Part::USUALLY);
    assert_eq!(page.app().settings.panel.pinned.len(), 3);
}

#[test]
fn a_bar_with_no_apps_pinned_shows_some_and_keeps_them_to_itself() {
    let page = a_page_with(&[]);

    assert!(page.lies_at(name_of(Part::Windows)).is_some());
    assert!(page.app().settings.panel.pinned.is_empty());
}

#[test]
fn what_was_right_clicked_in_the_bar_is_chosen_as_the_page_opens() {
    let mut page = a_page();

    page.says(Message::AskedAgain(vde_toolkit::AskedAgain {
        said: format!("Panel\n\n{}", Chosen::Item(Part::Desks)),
        token: None,
    }));

    assert_eq!(page.app().taskbar.chosen, Some(Chosen::Item(Part::Desks)));
    assert_eq!(page.app().taskbar.tab, Tab::Items);
}

#[test]
fn what_the_search_finds_leads_to_its_item_and_its_tab() {
    let mut page = a_page();

    for (row, tab, chosen) in [
        ("Items\tClock", Tab::Items, Some(Chosen::Item(Part::Time))),
        ("\tPosition", Tab::Place, Some(Chosen::Item(Part::Time))),
        (
            "Desktops\tShow as",
            Tab::Items,
            Some(Chosen::Item(Part::Desks)),
        ),
        (
            "\tLock taskbar",
            Tab::Place,
            Some(Chosen::Item(Part::Desks)),
        ),
    ] {
        page.says(Message::ShowOnPage(Page::Panel, row.to_owned()));

        assert_eq!(page.app().taskbar.tab, tab, "{row}");
        assert_eq!(page.app().taskbar.chosen, chosen, "{row}");
    }
}

#[test]
fn an_item_is_taken_off_and_brought_back_from_what_the_search_finds() {
    let mut page = a_page();

    says(&mut page, Asked::TakeOff(Part::Desks));
    page.says(Message::Seek("desktops".to_owned()));

    assert!(has(&mut page, name_of(Part::Desks)));

    says(&mut page, Asked::Bring(Part::Desks));

    assert!(saved(&page).contains(&Part::Desks));
}

#[test]
fn every_icon_there_is_or_was_has_a_row_in_the_order_of_the_taskbar() {
    let remembered = |id: &str, name: &str| Remembered {
        seen: SeenIcon {
            id: id.to_owned(),
            name: name.to_owned(),
        },
        picture: None,
    };
    let mut app = SettingsApp {
        remembered: vec![remembered("chat", "Parley"), remembered("sync", "Cloud")],
        ..SettingsApp::default()
    };

    app.settings.panel.icon_order = vec!["chat".to_owned()];
    app.settings.panel.show("sync", Shows::Never);

    let mut sheet = Sheet::of(&Settings::default());

    fill(&mut sheet, &app);

    let names: Vec<&str> = sheet
        .groups
        .iter()
        .filter_map(|group| match &group.body {
            Body::Rows(rows) => Some(rows),
            Body::Free(_) => None,
        })
        .flatten()
        .map(|row| row.name.as_str())
        .collect();
    let place = |name: &str| names.iter().position(|known| *known == name);

    assert!(place("Parley").is_some() && place("Parley") < place("Cloud"));

    for name in [
        "Removable drives",
        "Microphone in use",
        "Screen stays on",
        "Bluetooth",
        "Network",
        "Sound",
        "Battery and power",
        "Notifications",
    ] {
        assert!(place(name).is_some(), "{name}");
    }
}
