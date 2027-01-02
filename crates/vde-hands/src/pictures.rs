use std::{
    cell::RefCell,
    fs::{self, File},
    path::Path,
    rc::Rc,
};

use vde_keys::{ROWS, Strike, UNITS_ACROSS, stand_in::keymap};
use vde_picture::write_a_png;
use vde_toolkit::{
    App, Offscreen, Stroke,
    config::{KeyboardSize, Settings},
    render::Renderer,
    theme::Appearance,
    wayland::{Click, ForTheHands, WritesInto},
};

use crate::{
    clicks::{self, Bar},
    deeds::{Deed, Does},
    keyboard::{Form, Message, OnScreen},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

fn kept() -> (Does, Rc<RefCell<Vec<Deed>>>) {
    let done = Rc::new(RefCell::new(Vec::new()));
    let keeps = Rc::clone(&done);

    (Rc::new(move |deed| keeps.borrow_mut().push(deed)), done)
}

fn at(row: f32, units: f32) -> (f32, f32) {
    (units / UNITS_ACROSS, (row + 0.5) / ROWS)
}

fn taps((across, down): (f32, f32)) -> [Message; 2] {
    [
        Message::Stroked(Stroke::Begins { across, down }),
        Message::Stroked(Stroke::Ends),
    ]
}

fn drawn<A: App>(
    name: &str,
    app: A,
    settings: &Settings,
    renderer: &Renderer,
    said: Vec<A::Message>,
) {
    fs::create_dir_all(INTO).unwrap();

    let size = app.size();

    drawn_as_large_as(
        (size.width as u32, size.height as u32),
        name,
        app,
        settings,
        renderer,
        said,
    );
}

fn drawn_as_large_as<A: App>(
    (width, height): (u32, u32),
    name: &str,
    app: A,
    settings: &Settings,
    renderer: &Renderer,
    said: Vec<A::Message>,
) {
    let measure = Offscreen::<A>::measure_of(renderer, settings);
    let mut window = Offscreen::of(app, settings, measure);

    window.is_sized(width, height);

    for message in said {
        window.says(message);
    }

    let pixels = window.pictured(renderer).unwrap();
    let path = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
fn what_is_tapped_is_struck_and_a_word_is_finished_as_it_is_written() {
    const T: (f32, f32) = (1.0, 6.0);
    const O: (f32, f32) = (1.0, 10.0);
    const M: (f32, f32) = (3.0, 8.75);

    let (does, done) = kept();
    let settings = Settings::default();

    let mut app = OnScreen::new(does, None, Form::of(&settings), (500, 1000));
    let mut desk = vde_toolkit::Desk::default();

    app.update(Message::Told(ForTheHands::Keymap(keymap("us"))), &mut desk);

    for (row, units) in [T, O, M] {
        for message in taps(at(row, units)) {
            app.update(message, &mut desk);
        }
    }

    let codes: Vec<u32> = done
        .borrow()
        .iter()
        .filter_map(|deed| match deed {
            Deed::Strikes(Strike {
                code,
                is_pressed: true,
            }) => Some(*code),
            _ => None,
        })
        .collect();

    assert_eq!(codes, [20, 24, 50]);

    app.update(Message::Takes("tomorrow".to_owned()), &mut desk);

    assert_eq!(
        done.borrow().last(),
        Some(&Deed::Writes("orrow ".to_owned()))
    );
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_works_the_computer_is_drawn() {
    const SHIFT: (f32, f32) = (3.0, 1.0);
    const T: (f32, f32) = (1.0, 6.0);

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for (state, layout, floats, size, text) in [
            ("docked", "us", false, KeyboardSize::Usual, 1.0),
            ("floating", "us", true, KeyboardSize::Usual, 1.0),
            ("german", "de", true, KeyboardSize::Small, 1.0),
            ("large-text", "us", true, KeyboardSize::Usual, 1.5),
        ] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.ease.types_on_the_screen = true;
            settings.ease.does_the_keyboard_float = floats;
            settings.ease.keyboard_size = size;
            settings.text.size = text;

            let app = OnScreen::new(kept().0, None, Form::of(&settings), (500, 1000));
            let (across, down) = at(2.0, 5.2);

            let said = [
                Message::Told(ForTheHands::Keymap(keymap(layout))),
                Message::Told(ForTheHands::WritesInto(WritesInto::Text)),
            ]
            .into_iter()
            .chain(taps(at(T.0, T.1)))
            .chain(taps(at(1.0, 7.9)))
            .chain(taps(at(SHIFT.0, SHIFT.1)))
            .chain([Message::Stroked(Stroke::Over { across, down })])
            .collect();

            drawn(
                &format!("{look}-keyboard-{state}"),
                app,
                &settings,
                &renderer,
                said,
            );
        }

        let settings = Settings {
            appearance,
            ..Settings::default()
        };

        for (state, click, is_holding) in
            [("left", Click::Left, false), ("drag", Click::Drag, true)]
        {
            drawn(
                &format!("{look}-clicks-{state}"),
                Bar::new(kept().0, None, (500, 0)),
                &settings,
                &renderer,
                vec![clicks::Message::Told(ForTheHands::ClicksNext {
                    click,
                    is_holding,
                })],
            );
        }
    }
}

#[test]
fn hands_windows_pass_the_window_check() {
    let measure = vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0);

    for floats in [false, true] {
        let mut settings = Settings::default();

        settings.ease.types_on_the_screen = true;
        settings.ease.does_the_keyboard_float = floats;

        let app = OnScreen::new(kept().0, None, Form::of(&settings), (500, 1000));
        let size = app.size();
        let mut window = Offscreen::of(app, &settings, measure.clone());

        window.is_sized(size.width as u32, size.height as u32);
        window.says(Message::Told(ForTheHands::Keymap(keymap("us"))));
        window.says(Message::Told(ForTheHands::WritesInto(WritesInto::Text)));
        window.check().assert_clean();
    }

    let settings = Settings::default();

    for (click, is_holding) in [(Click::Left, false), (Click::Drag, true)] {
        let app = Bar::new(kept().0, None, (500, 0));
        let size = app.size();
        let mut window = Offscreen::of(app, &settings, measure.clone());

        window.is_sized(size.width as u32, size.height as u32);
        window.says(clicks::Message::Told(ForTheHands::ClicksNext {
            click,
            is_holding,
        }));
        window.check().assert_clean();
    }
}
