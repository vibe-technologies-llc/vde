use std::{cell::Cell, path::Path};

use evdev::KeyCode;
use vde_config::{
    Does, GamepadButton, MAX_MACROS, MAX_PROGRAMS, MAX_STEPS, MAX_WAIT_MS, Macro, MacroKey,
    MacroRepeat, MacroStep, MacroTrigger, MouseButton, Page, Settings,
};
use vde_core::{Chord, Held, Key, Modifiers};
use vde_programs::{Entry, Group, Kind};
use vde_theme::Appearance;
use vde_toolkit::{
    App, Desk, Shuffle,
    wayland::{PointerButton, RecordEndReason, RecordedEvent},
    widgets::Measure,
};

use super::{
    Asked, KeyStepMode, RecordMode, RecordNotice,
    stage::{Stage, Window},
};
use crate::{
    Message,
    pages::gamepad::stage::{key_event as pad_key_event, xbox_pad},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/macros");

fn sample_macros() -> Vec<Macro> {
    vec![
        Macro {
            name: "Quick ping".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Button(MouseButton::Side)),
            repeat: MacroRepeat::WhileHeld,
            programs: vec!["steam_app_730".to_owned()],
            steps: vec![
                MacroStep::KeyDown("e".parse().unwrap()),
                MacroStep::Wait(45),
                MacroStep::ButtonDown(MouseButton::Left),
                MacroStep::ButtonUp(MouseButton::Left),
                MacroStep::Wait(120),
                MacroStep::KeyUp("e".parse().unwrap()),
            ],
        },
        Macro {
            name: "Craft iron stack".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Gamepad(GamepadButton::RightBumper)),
            repeat: MacroRepeat::UntilPressedAgain,
            programs: vec!["factorio".to_owned()],
            steps: vec![
                MacroStep::KeyDown("e".parse().unwrap()),
                MacroStep::KeyUp("e".parse().unwrap()),
            ],
        },
        Macro {
            name: "Switch audio & mute mic".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Key("f9".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![MacroStep::Shortcut(Does::Microphone)],
        },
        Macro {
            name: "Screenshot active window and paste directly into the weekly engineering design review thread".to_owned(),
            is_on: false,
            trigger: Some(MacroTrigger::Key("ctrl+shift+m".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![
                MacroStep::Shortcut(Does::PictureOfTheWindow),
                MacroStep::Wait(100),
                MacroStep::KeyDown("ctrl".parse().unwrap()),
                MacroStep::KeyDown("v".parse().unwrap()),
                MacroStep::KeyUp("v".parse().unwrap()),
                MacroStep::KeyUp("ctrl".parse().unwrap()),
            ],
        },
    ]
}

fn sample_programs() -> Vec<Entry> {
    [
        ("steam_app_730", "Counter-Strike 2"),
        ("factorio", "Factorio"),
        ("blender", "Blender"),
    ]
    .into_iter()
    .map(|(id, name)| Entry {
        id: id.to_owned(),
        name: name.to_owned(),
        about: String::new(),
        kind: Kind::Other,
        group: Group::Other,
        icon: None,
        window: None,
        command: id.to_owned(),
        folder: None,
        needs: None,
        is_in_a_terminal: false,
        opens: Vec::new(),
        actions: Vec::new(),
    })
    .collect()
}

#[test]
fn the_search_finds_the_macros_page_by_what_people_type() {
    let stage = Stage::new();
    let mut window = Window::open(stage.door(), &Settings::default());

    for sought in ["macro", "macros", "record", "autofire", "repeat"] {
        window.shown.says(Message::Seek(sought.to_owned()));

        assert!(window.shown.app().0.finds(Page::Macros), "{sought}");
    }
}

#[test]
fn empty_state_and_safety_section_work_and_navigate_to_stop_shortcut() {
    let stage = Stage::new();
    let mut window = Window::open(stage.door(), &Settings::default());

    let read = window.reads();

    assert!(read.contains("No macros yet"), "{read}");
    assert!(read.contains("New macro"), "{read}");
    assert!(read.contains("Stop all macros"), "{read}");
    assert!(read.contains("Password protection"), "{read}");
    assert!(read.contains("Always on"), "{read}");

    window.is_walked_through();
    window.says(Asked::OpenStopShortcut);

    assert_eq!(window.shown.app().0.page, Page::Shortcuts);
}

#[test]
fn list_switch_new_remove_with_confirmation_and_undo_all_work() {
    let settings = Settings {
        macros: sample_macros(),
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::with_programs(stage.door(), &settings, sample_programs());

    let read = window.reads();

    assert!(read.contains("Quick ping"), "{read}");
    assert!(read.contains("Counter-Strike 2"), "{read}");
    assert!(read.contains("Craft iron stack"), "{read}");
    assert!(read.contains("Gamepad RB"), "{read}");

    let first_id = window.page().ids[0];

    window.says(Asked::Toggle(first_id));

    assert!(!window.settings().macros[0].is_on);

    window.says(Asked::Toggle(first_id));

    assert!(window.settings().macros[0].is_on);

    let count_before = window.settings().macros.len();

    window.says(Asked::NewMacro);

    assert_eq!(window.settings().macros.len(), count_before + 1);
    assert!(window.page().open.is_some());

    window.says(Asked::Back);

    assert!(window.page().open.is_none());

    let read_after_new = window.reads();

    assert!(read_after_new.contains("No trigger"), "{read_after_new}");
    assert!(read_after_new.contains("No steps"), "{read_after_new}");

    window.says(Asked::AskRemove(first_id));
    window.types(Key::Enter);

    assert_eq!(window.settings().macros.len(), count_before + 1);

    window.says(Asked::AskRemove(first_id));
    window.types(Key::Tab);
    window.types(Key::Enter);

    assert_eq!(window.settings().macros.len(), count_before);
    assert_eq!(window.settings().macros[0].name, "Craft iron stack");

    let undo_read = window.reads();

    assert!(undo_read.contains("Quick ping removed"), "{undo_read}");
    assert!(undo_read.contains("Undo"), "{undo_read}");

    window.says(Asked::UndoRemove);

    assert_eq!(window.settings().macros.len(), count_before + 1);
    assert_eq!(window.settings().macros[0].name, "Quick ping");
}

#[test]
fn name_is_written_only_on_commit_and_never_half_way_while_typing() {
    let settings = Settings {
        macros: vec![Macro {
            name: "Initial".to_owned(),
            ..Macro::default()
        }],
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::open(stage.door(), &settings);

    let id = window.page().ids[0];

    window.says(Asked::Open(id));
    window.says(Asked::TypeName("Half".to_owned()));

    assert_eq!(window.settings().macros[0].name, "Initial");

    window.says(Asked::TypeName("Finished name".to_owned()));

    assert_eq!(window.settings().macros[0].name, "Initial");

    window.says(Asked::CommitName);

    assert_eq!(window.settings().macros[0].name, "Finished name");
}

#[test]
fn every_trigger_kind_and_every_clash_is_handled_and_left_click_is_refused() {
    let mut settings = Settings {
        macros: vec![
            Macro {
                name: "First".to_owned(),
                trigger: Some(MacroTrigger::Button(MouseButton::Side)),
                ..Macro::default()
            },
            Macro {
                name: "Second".to_owned(),
                trigger: Some(MacroTrigger::Key("f9".parse().unwrap())),
                ..Macro::default()
            },
        ],
        ..Settings::default()
    };
    let pad = xbox_pad("xb-macro", "Wireless Controller");
    let pad_id = pad.id.clone();
    let stage = Stage::with_pads(vec![pad]);

    settings.keys.change(
        Does::Close,
        vec![Chord {
            held: Modifiers::SUPER,
            key: Key::Letter('q'),
        }],
    );

    let mut window = Window::open(stage.door(), &settings);

    let first_id = window.page().ids[0];

    window.says(Asked::Open(first_id));

    window.says(Asked::SetTrigger(Some(MacroTrigger::Button(
        MouseButton::Left,
    ))));

    assert_eq!(
        window.settings().macros[0].trigger,
        Some(MacroTrigger::Button(MouseButton::Side))
    );
    assert!(window.reads().contains("Left click cannot start a macro"));

    window.says(Asked::SetTrigger(Some(MacroTrigger::Button(
        MouseButton::Right,
    ))));

    assert_eq!(
        window.settings().macros[0].trigger,
        Some(MacroTrigger::Button(MouseButton::Right))
    );
    assert!(window.reads().contains("Right click opens menus"));

    window.says(Asked::StartTriggerListen);
    window.types_with(Key::Letter('q'), Modifiers::SUPER);

    assert_eq!(
        window.settings().macros[0].trigger,
        Some(MacroTrigger::Key(Chord {
            held: Modifiers::SUPER,
            key: Key::Letter('q'),
        }))
    );
    assert!(window.reads().contains("Already used by"));

    window.says(Asked::StartTriggerListen);
    window.types(Key::Function(9));

    assert_eq!(
        window.settings().macros[0].trigger,
        Some(MacroTrigger::Key("f9".parse().unwrap()))
    );
    assert!(window.reads().contains("Also used by Second"));

    window.says(Asked::StartTriggerListen);
    window.points_button(PointerButton::Back);

    assert_eq!(
        window.settings().macros[0].trigger,
        Some(MacroTrigger::Button(MouseButton::Side))
    );

    window.says(Asked::StartTriggerListen);

    let is_held = Cell::new(false);

    window.until("gamepad trigger captured", |page| {
        is_held.set(!is_held.get());

        for pad in stage.pad_controls(&pad_id) {
            pad.push(pad_key_event(KeyCode::BTN_TR, is_held.get()));
        }

        !page.is_listening_trigger
    });

    assert_eq!(
        window.settings().macros[0].trigger,
        Some(MacroTrigger::Gamepad(GamepadButton::RightBumper))
    );

    window.says(Asked::StartTriggerListen);
    window.types(Key::Backspace);

    assert_eq!(window.settings().macros[0].trigger, None);
}

#[test]
fn repeat_and_programs_can_be_changed_and_respect_bounds() {
    let settings = Settings {
        macros: vec![Macro {
            name: "Scoped".to_owned(),
            ..Macro::default()
        }],
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::with_programs(stage.door(), &settings, sample_programs());

    let id = window.page().ids[0];

    window.says(Asked::Open(id));

    for repeat in [
        MacroRepeat::WhileHeld,
        MacroRepeat::UntilPressedAgain,
        MacroRepeat::Once,
    ] {
        window.says(Asked::SetRepeat(repeat));

        assert_eq!(window.settings().macros[0].repeat, repeat);
    }

    window.says(Asked::ToggleProgram("factorio".to_owned()));
    window.says(Asked::ToggleProgram("blender".to_owned()));

    assert_eq!(
        window.settings().macros[0].programs,
        ["factorio", "blender"]
    );

    window.says(Asked::ToggleProgram("factorio".to_owned()));

    assert_eq!(window.settings().macros[0].programs, ["blender"]);

    window.says(Asked::ClearPrograms);

    assert!(window.settings().macros[0].programs.is_empty());

    for i in 0..(MAX_PROGRAMS + 10) {
        window.says(Asked::ToggleProgram(format!("app-{i}")));
    }

    assert_eq!(window.settings().macros[0].programs.len(), MAX_PROGRAMS);
}

#[test]
fn every_step_kind_can_be_added_changed_moved_by_keyboard_and_removed_with_warnings() {
    let settings = Settings {
        macros: vec![Macro {
            name: "Builder".to_owned(),
            ..Macro::default()
        }],
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::open(stage.door(), &settings);

    let id = window.page().ids[0];

    window.says(Asked::Open(id));

    let key_e: MacroKey = "e".parse().unwrap();
    let key_q: MacroKey = "q".parse().unwrap();

    window.says(Asked::AddKey(key_e, KeyStepMode::Press));
    window.says(Asked::AddKey(key_q, KeyStepMode::Down));
    window.says(Asked::AddClick(MouseButton::Left));
    window.says(Asked::AddStep(MacroStep::Wheel { x: 0, y: -2 }));
    window.says(Asked::AddWait);
    window.says(Asked::AddStep(MacroStep::Shortcut(Does::Microphone)));

    assert_eq!(
        window.settings().macros[0].steps,
        [
            MacroStep::KeyDown(key_e),
            MacroStep::KeyUp(key_e),
            MacroStep::KeyDown(key_q),
            MacroStep::ButtonDown(MouseButton::Left),
            MacroStep::ButtonUp(MouseButton::Left),
            MacroStep::Wheel { x: 0, y: -2 },
            MacroStep::Wait(50),
            MacroStep::Shortcut(Does::Microphone),
        ]
    );

    let read_unclosed = window.reads();

    assert!(
        read_unclosed.contains("pressed down without a release"),
        "{read_unclosed}"
    );

    window.says(Asked::ChangeStep(6, MacroStep::Wait(MAX_WAIT_MS + 500)));

    assert_eq!(
        window.settings().macros[0].steps[6],
        MacroStep::Wait(MAX_WAIT_MS)
    );

    window.says(Asked::ChangeStep(6, MacroStep::Wait(0)));

    assert_eq!(window.settings().macros[0].steps[6], MacroStep::Wait(1));

    window.says(Asked::SelectStep(6));
    window.types_with(Key::Up, Modifiers::ALT);

    assert_eq!(window.settings().macros[0].steps[5], MacroStep::Wait(1));
    assert_eq!(window.page().selected_step, Some(5));

    window.types_with(Key::Down, Modifiers::ALT);

    assert_eq!(window.settings().macros[0].steps[6], MacroStep::Wait(1));
    assert_eq!(window.page().selected_step, Some(6));

    window.says(Asked::ShuffleStep(6, Shuffle::To(0)));

    assert_eq!(window.settings().macros[0].steps[0], MacroStep::Wait(1));

    window.says(Asked::RemoveStep(0));

    assert_eq!(
        window.settings().macros[0].steps[0],
        MacroStep::KeyDown(key_e)
    );
}

#[test]
fn recording_streams_live_steps_drops_stop_click_and_trims_only_stop_chord_keys() {
    let settings = Settings {
        macros: vec![Macro {
            name: "Recorded".to_owned(),
            ..Macro::default()
        }],
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::open(stage.door(), &settings);

    let id = window.page().ids[0];

    window.says(Asked::Open(id));
    window.says(Asked::RequestRecord);

    assert!(window.page().is_recording());

    stage.send_recorded(RecordedEvent::Key {
        code: 18,
        name: "e".to_owned(),
        is_pressed: true,
        time: 100,
    });
    stage.send_recorded(RecordedEvent::Key {
        code: 18,
        name: "e".to_owned(),
        is_pressed: false,
        time: 145,
    });
    stage.send_recorded(RecordedEvent::Wheel {
        x: 0,
        y: -1,
        time: 180,
    });
    window.until("live steps arrived", |page| {
        page.recording
            .as_ref()
            .is_some_and(|session| session.steps.len() == 5)
    });

    window.hover_stop();
    stage.send_recorded(RecordedEvent::Button {
        button: MouseButton::Left.code() as u32,
        is_pressed: true,
        time: 240,
    });
    window.until("stopped by pointer", |page| !page.is_recording());

    assert!(stage.was_stopped());

    let key_e: MacroKey = "e".parse().unwrap();

    assert_eq!(
        window.settings().macros[0].steps,
        [
            MacroStep::KeyDown(key_e),
            MacroStep::Wait(45),
            MacroStep::KeyUp(key_e),
            MacroStep::Wait(35),
            MacroStep::Wheel { x: 0, y: -1 },
        ]
    );

    window.says(Asked::StartRecord(RecordMode::Replace));

    let ctrl = MacroKey(Key::Held(Held::LeftControl));
    let key_c: MacroKey = "c".parse().unwrap();

    stage.send_recorded(RecordedEvent::Key {
        code: 29,
        name: "ctrl".to_owned(),
        is_pressed: true,
        time: 10,
    });
    stage.send_recorded(RecordedEvent::Key {
        code: 46,
        name: "c".to_owned(),
        is_pressed: true,
        time: 30,
    });
    stage.send_recorded(RecordedEvent::Key {
        code: 46,
        name: "c".to_owned(),
        is_pressed: false,
        time: 60,
    });
    stage.send_recorded(RecordedEvent::Key {
        code: 125,
        name: "super".to_owned(),
        is_pressed: true,
        time: 120,
    });
    stage.send_recorded(RecordedEvent::Ended(RecordEndReason::Stopped));
    window.until("stopped by chord", |page| !page.is_recording());

    assert_eq!(
        window.settings().macros[0].steps,
        [
            MacroStep::KeyDown(ctrl),
            MacroStep::Wait(20),
            MacroStep::KeyDown(key_c),
            MacroStep::Wait(30),
            MacroStep::KeyUp(key_c),
        ]
    );
}

#[test]
fn recording_handles_omitted_left_window_limit_refused_unavailable_and_replace_or_append() {
    let settings = Settings {
        macros: vec![Macro {
            name: "Cases".to_owned(),
            ..Macro::default()
        }],
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::open(stage.door(), &settings);

    let id = window.page().ids[0];

    window.says(Asked::Open(id));
    window.says(Asked::RequestRecord);

    stage.send_recorded(RecordedEvent::Key {
        code: 18,
        name: "e".to_owned(),
        is_pressed: true,
        time: 0,
    });
    stage.send_recorded(RecordedEvent::Omitted);
    stage.send_recorded(RecordedEvent::Ended(RecordEndReason::LeftWindow));
    window.until("ended left window", |page| !page.is_recording());

    assert_eq!(window.settings().macros[0].steps.len(), 1);
    assert!(window.page().omitted_notice);
    assert_eq!(window.page().record_notice, Some(RecordNotice::LeftWindow));

    let read = window.reads();

    assert!(
        read.contains("Something was left out because a password field was in front"),
        "{read}"
    );
    assert!(read.contains("lost focus"), "{read}");

    window.says(Asked::RequestRecord);

    assert!(!window.page().is_recording());

    window.says(Asked::StartRecord(RecordMode::Append));

    assert!(window.page().is_recording());

    stage.send_recorded(RecordedEvent::Key {
        code: 18,
        name: "e".to_owned(),
        is_pressed: false,
        time: 50,
    });
    stage.send_recorded(RecordedEvent::Ended(RecordEndReason::Limit));
    window.until("ended limit", |page| !page.is_recording());

    assert_eq!(window.settings().macros[0].steps.len(), 2);
    assert_eq!(window.page().record_notice, Some(RecordNotice::Limit));

    window.says(Asked::StartRecord(RecordMode::Replace));
    stage.send_recorded(RecordedEvent::Ended(RecordEndReason::Refused));
    window.until("ended refused", |page| !page.is_recording());

    assert_eq!(window.settings().macros[0].steps.len(), 2);
    assert_eq!(window.page().record_notice, Some(RecordNotice::Refused));

    stage.fail_recording("no compositor");
    window.says(Asked::StartRecord(RecordMode::Replace));

    assert!(!window.page().is_recording());
    assert!(matches!(
        window.page().record_notice,
        Some(RecordNotice::Unavailable(_))
    ));
}

#[test]
fn bounds_of_macros_and_steps_and_external_settings_reload_hold() {
    let settings = Settings {
        macros: (0..MAX_MACROS)
            .map(|i| Macro {
                name: format!("Macro {i}"),
                ..Macro::default()
            })
            .collect(),
        ..Settings::default()
    };
    let stage = Stage::new();

    let mut window = Window::open(stage.door(), &settings);

    window.says(Asked::NewMacro);

    assert_eq!(window.settings().macros.len(), MAX_MACROS);

    let first_id = window.page().ids[0];

    window.says(Asked::Open(first_id));

    for _ in 0..(MAX_STEPS + 5) {
        window.says(Asked::AddWait);
    }

    assert_eq!(window.settings().macros[0].steps.len(), MAX_STEPS);
    assert!(window.reads().contains("Limit of 256 steps reached"));

    let mut external = Settings::default();

    external.macros.push(Macro {
        name: "From outside".to_owned(),
        ..Macro::default()
    });

    let mut desk = Desk::default();

    window.shown.app_mut().0.settled(&external, &mut desk);

    assert_eq!(window.settings().macros.len(), 1);
    assert_eq!(window.settings().macros[0].name, "From outside");
    assert!(window.page().open.is_none());
}

#[test]
#[ignore = "draws pictures to look at"]
fn every_state_of_the_macros_page_is_drawn_to_look_at() {
    let dir = Path::new(INTO);
    let full = Settings {
        macros: sample_macros(),
        ..Settings::default()
    };
    let empty = Settings::default();

    for (theme_name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut settings = full.clone();

        settings.appearance = appearance;

        let stage = Stage::new();
        let mut window = Window::with_programs(stage.door(), &settings, sample_programs());

        window.save_picture(&dir.join(format!("list-{theme_name}.png")));

        let mut empty_settings = empty.clone();

        empty_settings.appearance = appearance;

        let stage_empty = Stage::new();
        let mut win_empty = Window::open(stage_empty.door(), &empty_settings);

        win_empty.save_picture(&dir.join(format!("empty-{theme_name}.png")));

        let first_id = window.page().ids[0];

        window.says(Asked::Open(first_id));
        window.says(Asked::SelectStep(1));
        window.save_picture(&dir.join(format!("editor-{theme_name}.png")));

        window.says(Asked::StartRecord(RecordMode::Replace));
        stage.send_recorded(RecordedEvent::Key {
            code: 18,
            name: "e".to_owned(),
            is_pressed: true,
            time: 0,
        });
        stage.send_recorded(RecordedEvent::Button {
            button: MouseButton::Left.code() as u32,
            is_pressed: true,
            time: 45,
        });
        stage.send_recorded(RecordedEvent::Omitted);
        window.until("recording live", |page| {
            page.recording
                .as_ref()
                .is_some_and(|session| session.had_omitted)
        });
        window.save_picture(&dir.join(format!("recording-{theme_name}.png")));
        window.says(Asked::StopRecording);

        let mut clash_settings = full.clone();

        clash_settings.appearance = appearance;
        clash_settings.macros[0].trigger = Some(MacroTrigger::Key("f9".parse().unwrap()));

        let stage_clash = Stage::new();
        let mut win_clash =
            Window::with_programs(stage_clash.door(), &clash_settings, sample_programs());

        let cid = win_clash.page().ids[0];

        win_clash.says(Asked::Open(cid));
        win_clash.save_picture(&dir.join(format!("clash-{theme_name}.png")));
    }

    let mut large_settings = full.clone();

    large_settings.text.size = 1.5;

    let stage_large = Stage::new();
    let mut win_large = Window::sized(
        stage_large.door(),
        &large_settings,
        Measure::like(1.0, 12.0, 25.5),
        (1060, 1100),
    );

    win_large.shown.app_mut().0.shortcuts.programs = sample_programs();

    let lid = win_large.page().ids[0];

    win_large.says(Asked::Open(lid));
    win_large.says(Asked::SelectStep(1));
    win_large.save_picture(&dir.join("editor-large-text.png"));

    let stage_narrow = Stage::new();
    let mut win_narrow = Window::sized(
        stage_narrow.door(),
        &full,
        Measure::like(1.0, 8.0, 17.0),
        (640, 900),
    );

    win_narrow.shown.app_mut().0.shortcuts.programs = sample_programs();

    let nid = win_narrow.page().ids[0];

    win_narrow.says(Asked::Open(nid));
    win_narrow.says(Asked::SelectStep(1));
    win_narrow.save_picture(&dir.join("editor-narrow.png"));
}
