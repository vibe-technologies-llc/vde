use std::{thread, time::Duration};

use evdev::{AbsoluteAxisCode, KeyCode};
use vde_config::{Gamepad, GamepadButton, Page, Settings, StickSettings, TriggerSettings};
use vde_core::Key;
use vde_pads::{Access, GamepadInfo, Kind};
use vde_toolkit::{Film, widgets::Measure};

use super::{
    Asked, Depth, StickTab,
    stage::{
        Stage, Window, axis_events, key_event, nintendo_pad, other_pad, playstation_pad, xbox_pad,
    },
};
use crate::Message;

#[test]
fn the_search_finds_the_gamepad_page_by_what_people_type() {
    let stage = Stage::with(Vec::new());
    let mut window = Window::open(stage.door());

    for sought in ["gamepad", "controller", "dead zone", "sticks", "triggers"] {
        window.shown.says(Message::Seek(sought.to_owned()));

        assert!(window.shown.app().0.finds(Page::Gamepad), "{sought}");
    }
}

#[test]
fn empty_state_offers_open_bluetooth_and_walks_by_keys() {
    let stage = Stage::with(Vec::new());
    let mut window = Window::open(stage.door());

    window.until("empty", |page| page.pads.is_empty());

    let read = window.reads();

    assert!(read.contains("No gamepad connected"), "{read}");
    assert!(read.contains("Open Bluetooth"), "{read}");
    assert_eq!(stage.open_count(), 0);

    window.is_walked_through();
    window.presses("Open Bluetooth");

    assert_eq!(window.shown.app().0.page, Page::Bluetooth);
}

#[test]
fn pressing_a_button_lights_the_right_part_for_each_controller_kind() {
    let cases = [
        (
            xbox_pad("xb-1", "Xbox Controller"),
            KeyCode::BTN_SOUTH,
            KeyCode::BTN_NORTH,
            "A",
            "X",
        ),
        (
            playstation_pad("ps-1", "DualSense Wireless Controller"),
            KeyCode::BTN_SOUTH,
            KeyCode::BTN_NORTH,
            "×",
            "△",
        ),
        (
            nintendo_pad("nin-1", "Pro Controller"),
            KeyCode::BTN_SOUTH,
            KeyCode::BTN_NORTH,
            "B",
            "X",
        ),
        (
            other_pad("oth-1", "Generic Pad"),
            KeyCode::BTN_SOUTH,
            KeyCode::BTN_NORTH,
            "S",
            "N",
        ),
    ];

    for (pad, south_code, north_code, south_label, north_label) in cases {
        let id = pad.id.clone();
        let kind = pad.kind;
        let stage = Stage::with(vec![pad]);
        let mut window = Window::open(stage.door());

        window.until("opened", |page| page.live.is_some());

        let ctrl = stage.control(&id).unwrap();

        ctrl.push(key_event(south_code, true));
        window.until("south pressed", |page| {
            page.state.buttons.contains(&GamepadButton::South)
        });

        let read = window.reads();

        assert!(read.contains("Active"), "{kind:?}: {read}");
        assert!(read.contains(south_label), "{kind:?}: {read}");

        ctrl.push(key_event(south_code, false));
        ctrl.push(key_event(north_code, true));

        let expected_button = match kind {
            Kind::Xbox => GamepadButton::West,
            _ => GamepadButton::North,
        };

        window.until("second button pressed", |page| {
            page.state.buttons.contains(&expected_button)
        });

        let read = window.reads();

        assert!(read.contains(north_label), "{kind:?}: {read}");
    }
}

#[test]
fn moving_sticks_and_triggers_is_shown_raw_and_as_set_and_clear_path_works() {
    let pad = xbox_pad("xb-stick", "Wireless Controller");
    let id = pad.id.clone();

    let mut settings = Settings::default();

    settings.gamepads.insert(
        id.as_str().to_owned(),
        Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.2,
                outer_dead_zone: 0.1,
                curve: 2.0,
                ..StickSettings::default()
            },
            left_trigger: TriggerSettings {
                inner_dead_zone: 0.2,
                outer_dead_zone: 0.1,
                ..TriggerSettings::default()
            },
            ..Gamepad::default()
        },
    );

    let stage = Stage::with(vec![pad]);
    let mut window = Window::sized(
        stage.door(),
        &settings,
        Measure::like(1.0, 8.0, 17.0),
        (1060, 1400),
    );

    window.until("opened", |page| page.live.is_some());
    window.says(Asked::Open(Depth::Sticks));

    let ctrl = stage.control(&id).unwrap();

    ctrl.push(axis_events(&[
        (AbsoluteAxisCode::ABS_X, 18000),
        (AbsoluteAxisCode::ABS_Y, 0),
        (AbsoluteAxisCode::ABS_Z, 140),
    ]));

    window.until("stick moved", |page| {
        page.state.left_stick.raw.x > 0.5 && page.state.left_trigger.raw > 0.5
    });

    let stick = window.page().state.left_stick;

    assert!(stick.raw.x > 0.5);
    assert!(stick.calibrated.x > 0.0 && stick.calibrated.x < stick.raw.x);
    assert!(!window.page().left_trail.is_empty());

    let read = window.reads();

    assert!(read.contains("Raw"), "{read}");
    assert!(read.contains("Output"), "{read}");
    assert!(
        read.contains("Response curves only show in this preview"),
        "{read}"
    );

    window.is_walked_through();
    window.presses("Clear path");

    assert!(window.page().left_trail.is_empty());

    window.says(Asked::StickTab(StickTab::Triggers));

    let trig = window.page().state.left_trigger;

    assert!(trig.raw > 0.5);
    assert!(trig.calibrated > 0.0 && trig.calibrated < trig.raw);

    let trig_read = window.reads();

    assert!(trig_read.contains("Raw"), "{trig_read}");
    assert!(trig_read.contains("Output"), "{trig_read}");

    window.is_walked_through();
}

#[test]
fn button_mapping_can_be_learned_cancelled_removed_and_done_by_keyboard_alone() {
    let pad = xbox_pad("xb-map", "Wireless Controller");
    let id = pad.id.clone();
    let stage = Stage::with(vec![pad]);
    let mut window = Window::open(stage.door());

    window.until("opened", |page| page.live.is_some());
    window.says(Asked::Open(Depth::Buttons));

    window.is_walked_through();

    window.says(Asked::StartListen(GamepadButton::LeftBumper));

    let listening_read = window.reads();

    assert!(
        listening_read.contains("Press a button"),
        "{listening_read}"
    );
    assert!(listening_read.contains("Choose…"), "{listening_read}");

    window.is_walked_through();

    let ctrl = stage.control(&id).unwrap();

    ctrl.push(key_event(KeyCode::BTN_SOUTH, true));
    window.until("mapping learned", |page| !page.is_listening());

    assert_eq!(
        window
            .settings()
            .gamepads
            .get(id.as_str())
            .and_then(|g| g.buttons.get(&GamepadButton::LeftBumper))
            .copied(),
        Some(GamepadButton::South)
    );

    ctrl.push(key_event(KeyCode::BTN_SOUTH, false));

    window.says(Asked::StartListen(GamepadButton::RightBumper));
    window.types(Key::Escape);

    assert!(!window.page().is_listening());
    assert_eq!(window.page().depth, Depth::Buttons);
    assert_eq!(
        window
            .settings()
            .gamepads
            .get(id.as_str())
            .and_then(|g| g.buttons.get(&GamepadButton::RightBumper)),
        None
    );

    window.says(Asked::StartListen(GamepadButton::LeftBumper));
    window.types(Key::Backspace);

    assert!(!window.page().is_listening());
    assert!(!window.settings().gamepads.contains_key(id.as_str()));

    window.says(Asked::AssignButton {
        pad_id: id.as_str().to_owned(),
        from: GamepadButton::RightStick,
        to: GamepadButton::South,
    });

    assert_eq!(
        window
            .settings()
            .gamepads
            .get(id.as_str())
            .and_then(|g| g.buttons.get(&GamepadButton::RightStick))
            .copied(),
        Some(GamepadButton::South)
    );

    window.presses("Reset all");

    assert!(!window.settings().gamepads.contains_key(id.as_str()));
}

#[test]
fn calibration_can_be_left_unchanged_or_saved_to_settings() {
    let pad = xbox_pad("xb-cal", "Wireless Controller");
    let id = pad.id.clone();
    let stage = Stage::with(vec![pad]);
    let mut window = Window::open(stage.door());

    window.until("opened", |page| page.live.is_some());
    window.says(Asked::Open(Depth::Sticks));

    let ctrl = stage.control(&id).unwrap();

    window.presses("Calibrate range");

    assert!(window.page().is_calibrating());

    window.presses("Next");
    ctrl.push(axis_events(&[
        (AbsoluteAxisCode::ABS_X, -29000),
        (AbsoluteAxisCode::ABS_Y, -28000),
        (AbsoluteAxisCode::ABS_Z, 10),
    ]));
    window.until("min seen", |page| page.state.left_stick.raw_x == -29000);

    ctrl.push(axis_events(&[
        (AbsoluteAxisCode::ABS_X, 30000),
        (AbsoluteAxisCode::ABS_Y, 29500),
        (AbsoluteAxisCode::ABS_Z, 240),
    ]));
    window.until("max seen", |page| page.state.left_stick.raw_x == 30000);

    window.types(Key::Escape);

    assert!(!window.page().is_calibrating());
    assert_eq!(window.page().depth, Depth::Sticks);
    assert!(window.settings().gamepads.is_empty());

    ctrl.push(axis_events(&[
        (AbsoluteAxisCode::ABS_X, 500),
        (AbsoluteAxisCode::ABS_Y, -400),
        (AbsoluteAxisCode::ABS_Z, 12),
    ]));
    window.until("rest", |page| page.state.left_stick.raw_x == 500);

    window.presses("Calibrate range");
    window.presses("Next");

    ctrl.push(axis_events(&[
        (AbsoluteAxisCode::ABS_X, -29000),
        (AbsoluteAxisCode::ABS_Y, -28000),
        (AbsoluteAxisCode::ABS_Z, 12),
    ]));
    window.until("min 2", |page| page.state.left_stick.raw_x == -29000);

    ctrl.push(axis_events(&[
        (AbsoluteAxisCode::ABS_X, 30000),
        (AbsoluteAxisCode::ABS_Y, 29500),
        (AbsoluteAxisCode::ABS_Z, 245),
    ]));
    window.until("max 2", |page| page.state.left_stick.raw_x == 30000);

    window.presses("Save");

    assert!(!window.page().is_calibrating());

    let saved = window.settings().gamepads.get(id.as_str()).unwrap();

    assert!(saved.left_stick.range_x.is_some());
    assert!(saved.left_stick.range_y.is_some());
    assert!(saved.left_trigger.range.is_some());
}

#[test]
fn rumble_starts_and_stops_cleanly() {
    let pad = xbox_pad("xb-rumble", "Wireless Controller");
    let id = pad.id.clone();
    let stage = Stage::with(vec![pad]);
    let mut window = Window::open(stage.door());

    window.until("opened", |page| page.live.is_some());

    let ctrl = stage.control(&id).unwrap();

    window.presses("Test rumble");
    window.until("rumbling", |page| page.motor.is_some());

    assert_eq!(ctrl.log().motor_starts.len(), 1);

    window.presses("Stop rumble");

    assert!(!window.page().is_rumbling);
    assert!(ctrl.log().motor_stops >= 1);
}

#[test]
fn unplugging_in_the_middle_of_preview_rumble_calibration_and_mapping_recovers_cleanly() {
    for scenario in ["preview", "rumble", "calibration", "mapping"] {
        let pad = xbox_pad(&format!("xb-{scenario}"), "Wireless Controller");
        let id = pad.id.clone();
        let stage = Stage::with(vec![pad]);
        let mut window = Window::open(stage.door());

        window.until("opened", |page| page.live.is_some());

        let ctrl = stage.control(&id).unwrap();

        match scenario {
            "rumble" => {
                window.says(Asked::TestRumble);
                window.until("rumbling", |page| page.motor.is_some());
            }

            "calibration" => {
                window.says(Asked::Open(Depth::Sticks));
                window.says(Asked::StartCalibration);
            }

            "mapping" => {
                window.says(Asked::Open(Depth::Buttons));
                window.says(Asked::StartListen(GamepadButton::South));
            }

            _ => {}
        }

        ctrl.disconnect();
        stage.update_pads(Vec::new());

        window.until("unplugged", |page| {
            page.pads.is_empty() && page.live.is_none()
        });

        assert!(!ctrl.is_open(), "{scenario}");
        assert!(!window.page().is_rumbling, "{scenario}");
        assert!(!window.page().is_calibrating(), "{scenario}");
        assert!(!window.page().is_listening(), "{scenario}");
        assert_eq!(window.page().depth, Depth::Top, "{scenario}");
        assert!(window.settings().gamepads.is_empty(), "{scenario}");
    }
}

#[test]
fn two_gamepads_switch_cleanly_and_release_the_previous_device() {
    let xbox = xbox_pad("xb-two", "Wireless Controller");
    let ps = playstation_pad("ps-two", "DualSense Wireless Controller");
    let xb_id = xbox.id.clone();
    let ps_id = ps.id.clone();

    let stage = Stage::with(vec![xbox, ps]);
    let mut window = Window::open(stage.door());

    window.until("first opened", |page| {
        page.live.is_some() && page.selected_pad().is_some_and(|p| p.id == xb_id)
    });

    let xb_ctrl = stage.control(&xb_id).unwrap();

    assert!(xb_ctrl.is_open());

    let read = window.reads();

    assert!(read.contains("Wireless Controller"), "{read}");
    assert!(read.contains("DualSense Wireless Controller"), "{read}");
    assert!(read.contains("78 %"), "{read}");
    assert!(read.contains("42 %"), "{read}");

    window.is_walked_through();
    window.says(Asked::Select("input-ps-ps-two".to_owned()));
    window.until("second opened", |page| {
        page.live.is_some() && page.selected_pad().is_some_and(|p| p.id == ps_id)
    });

    let ps_ctrl = stage.control(&ps_id).unwrap();

    assert!(!xb_ctrl.is_open());
    assert!(ps_ctrl.is_open());
}

#[test]
fn a_gamepad_that_may_not_be_opened_says_why_and_opens_nothing() {
    let mut pad = xbox_pad("xb-denied", "Locked Controller");

    pad.access = Access::PermissionDenied;

    let stage = Stage::with(vec![pad]);
    let mut window = Window::open(stage.door());

    window.until("listed", |page| !page.pads.is_empty());

    let read = window.reads();

    assert!(read.contains("Cannot read this gamepad"), "{read}");
    assert!(read.contains("Permission was denied"), "{read}");
    assert_eq!(stage.open_count(), 0);
    assert!(window.page().live.is_none());

    window.is_walked_through();
}

#[test]
fn a_gamepad_that_fails_to_open_is_told_of_and_tried_again_once_it_is_back() {
    let stage = Stage::with(vec![xbox_pad("xb-fails", "Wireless Controller")]);

    stage.world.lock().refuses = true;

    let mut window = Window::open(stage.door());

    window.until("refused", |page| page.could_not_open);

    let read = window.reads();

    assert!(read.contains("Cannot open this gamepad"), "{read}");

    stage.world.lock().refuses = false;

    let pads = stage.world.lock().pads.clone();

    window.says(Asked::Pads(pads));
    window.until("opened", |page| page.live.is_some());

    assert!(!window.reads().contains("Cannot open this gamepad"));
}

#[test]
fn of_two_gamepads_alike_without_a_serial_each_can_be_chosen() {
    let first = xbox_pad("alike", "Wireless Controller");
    let second = GamepadInfo {
        connection_key: "input-xbox-second".to_owned(),
        node: "/dev/input/standin-second".into(),
        ..first.clone()
    };

    let stage = Stage::with(vec![first, second]);
    let mut window = Window::open(stage.door());

    window.until("opened", |page| page.live.is_some());
    window.says(Asked::Select("input-xbox-second".to_owned()));
    window.until("second opened", |page| page.live.is_some());

    let page = window.page();
    let chosen: Vec<bool> = page.pads.iter().map(|pad| page.is_selected(pad)).collect();

    assert_eq!(chosen, [false, true]);
}

#[test]
fn leaving_the_page_or_closing_the_window_releases_the_open_device() {
    let pad = xbox_pad("xb-leave", "Wireless Controller");
    let id = pad.id.clone();
    let stage = Stage::with(vec![pad]);
    let mut window = Window::open(stage.door());

    window.until("opened", |page| page.live.is_some());

    let ctrl = stage.control(&id).unwrap();

    assert!(ctrl.is_open());

    window.shown.says(Message::Turn(Page::Appearance));

    assert!(window.page().live.is_none());
    assert!(!ctrl.is_open());

    window.shown.says(Message::Turn(Page::Gamepad));
    window.until("reopened", |page| page.live.is_some());

    let ctrl2 = stage.control(&id).unwrap();

    assert!(ctrl2.is_open());

    window.shown.is_asked_to_close();

    assert!(window.page().live.is_none());
    assert!(!ctrl2.is_open());
}

#[test]
fn an_idle_gamepad_draws_nothing_anew_and_presses_never_move_window_focus() {
    let pad = xbox_pad("xb-idle", "Wireless Controller");
    let id = pad.id.clone();
    let stage = Stage::with(vec![pad]);
    let mut window = Window::open(stage.door());

    window.until("opened", |page| page.live.is_some());

    let mut film = Film::of(&Settings::default().motion);

    window.shown.rests(&mut film);

    let (before_shapes, _) = window.shown.goes_on(&mut film, Duration::ZERO);

    let ctrl = stage.control(&id).unwrap();

    for _ in 0..10 {
        ctrl.push(axis_events(&[(AbsoluteAxisCode::ABS_X, 0)]));
    }

    thread::sleep(Duration::from_millis(40));
    window.shown.hears_what_is_posted();

    let (after_shapes, animating) = window.shown.goes_on(&mut film, Duration::from_millis(16));

    assert!(!animating);
    assert_eq!(before_shapes, after_shapes);

    window.goes_by_keys_to("Test rumble");

    let focused_before = window.shown.name_of_the_focused();

    ctrl.push(key_event(KeyCode::BTN_DPAD_DOWN, true));
    ctrl.push(key_event(KeyCode::BTN_SOUTH, true));
    window.until("pressed", |page| {
        page.state.buttons.contains(&GamepadButton::South)
    });

    assert_eq!(window.shown.name_of_the_focused(), focused_before);
}
