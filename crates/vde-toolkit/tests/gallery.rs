#![allow(dead_code)]
include!("../examples/gallery.rs");

use vde_config::Settings;
use vde_toolkit::{Offscreen, widgets::Measure};

fn gallery() -> Gallery {
    Gallery {
        name: String::new(),
        password: Secret::default(),
        is_hidden: true,
        notes: Document::default(),
        is_on: true,
        appearance: Appearance::Dark,
        level: 0.4,
        presses: 0,
        chosen: Rc::default(),
        picture: shades(),
        is_asked_about: false,
        page: 0,
        fruit: 0,
        is_unfolded: false,
        days: [true, false, true],
        tab: 0,
        quarters: 0,
        colour: 0,
        unfolded_row: Some(0),
        rows_off: [false, true],
        box_ticked: true,
        is_trip_unfolded: true,
        grove: Rc::new(Chosen::default()),
        month: date(2027, 1, 1),
        day: date(2027, 1, 14),
        mixer: Mixer::default(),
        copies: 2.0,
        screen: CellPlace::new(),
        plane: (PlaneSpan::default(), PlaneSpan::default()),
    }
}

#[test]
fn gallery_main_page_passes_the_window_check() {
    let mut window = Offscreen::of(
        gallery(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(960, 1200);
    window.check().assert_clean();
}

#[test]
fn gallery_dialog_pages_pass_the_window_check() {
    for page in 0..3 {
        let mut app = gallery();

        app.is_asked_about = true;
        app.page = page;
        app.is_unfolded = true;

        let mut window = Offscreen::of(app, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        window.is_sized(960, 800);
        window.check().assert_clean();
    }
}
