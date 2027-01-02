use vde_config::{Page, Settings};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    Offscreen,
    wayland::{Pointed, PointerButton},
    widgets::Measure,
};

use crate::SettingsApp;

const NAMES: &str = "fold names of the desktops";

fn a_page(settings: &Settings) -> Offscreen<SettingsApp> {
    let app = SettingsApp {
        page: Page::Windows,
        settings: settings.clone(),
        ..SettingsApp::default()
    };
    let mut page = Offscreen::of(app, settings, Measure::like(1.0, 8.0, 17.0));

    page.is_sized(1060, 1900);
    page
}

fn presses(page: &mut Offscreen<SettingsApp>, told: &str) {
    let at = page.lies_where(told).unwrap_or_else(|| panic!("no {told}"));
    let (x, y) = page.on_the_surface((at.x + at.width - 60.0, at.y + at.height / 2.0));

    page.points(Pointed::Moved { x, y });
    page.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    page.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

#[test]
fn a_desktop_gets_a_name_and_loses_it_when_the_field_is_emptied() {
    let mut settings = Settings::default();

    settings.desks.count = 3;

    let mut page = a_page(&settings);

    presses(&mut page, NAMES);
    presses(&mut page, "row 1 of names of the desktops");

    for letter in ['W', 'o', 'r', 'k'] {
        page.types(&KeyEvent {
            text: letter.to_string(),
            ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
        });
    }

    assert_eq!(page.app().settings.desks.names, ["", "Work"]);

    for _ in 0..4 {
        page.types(&KeyEvent::pressed(Key::Backspace, Modifiers::NONE));
    }

    assert!(page.app().settings.desks.names.is_empty());
}

#[test]
fn there_is_one_field_for_each_desktop() {
    let mut settings = Settings::default();

    settings.desks.count = 3;

    let mut page = a_page(&settings);

    assert!(page.lies_where("row 0 of names of the desktops").is_none());

    presses(&mut page, NAMES);

    assert!(page.lies_where("row 2 of names of the desktops").is_some());
    assert!(page.lies_where("row 3 of names of the desktops").is_none());
}
