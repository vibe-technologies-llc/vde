use vde_config::{
    Does, GamepadButton, MAX_PROGRAMS, MAX_WHEEL_NOTCHES, MacroKey, MacroStep, MacroTrigger,
    MouseButton,
};
use vde_toolkit::{Element, Item, Leaf, Tone, Typing, in_a_card, widgets::Icon};

use super::{
    ADD_ACTION_LEAF, ADD_CLICK_LEAF, ADD_KEY_LEAF, Asked, CHOOSE_TRIGGER_LEAF, EDIT_STEP_LEAF,
    KeyStepMode, PROGRAMS_LEAF, REPEAT_LEAF, editor, message, said,
};
use crate::{
    Message, SettingsApp,
    pages::shortcuts,
    sheet::{field, ticked, to_choose_from},
    words,
};

const LEAF_WIDE: f32 = 320.0;
const LEAF_TALL: f32 = 380.0;

pub fn leaf(app: &SettingsApp, name: &str) -> Option<Leaf<Message>> {
    match name {
        REPEAT_LEAF => Some(repeat_leaf(app)),
        PROGRAMS_LEAF => Some(programs_leaf(app)),
        CHOOSE_TRIGGER_LEAF => Some(choose_trigger_leaf(app)),
        ADD_KEY_LEAF => Some(key_step_leaf(app, None)),
        ADD_CLICK_LEAF => Some(click_step_leaf(app, None)),
        ADD_ACTION_LEAF => Some(action_step_leaf(app, None)),
        EDIT_STEP_LEAF => edit_step_leaf(app),
        _ => None,
    }
}

fn repeat_leaf(app: &SettingsApp) -> Leaf<Message> {
    let current = app
        .macros
        .open_macro(&app.settings)
        .map(|entry| entry.repeat)
        .unwrap_or_default();

    let options: Vec<(String, Message)> = editor::repeat_choices()
        .into_iter()
        .map(|(repeat, name)| (name.to_owned(), message(Asked::SetRepeat(repeat))))
        .collect();

    to_choose_from(options, "", None, move |text, means| {
        let is_chosen = said::repeat_name(current) == text;

        ticked(text, is_chosen, means)
    })
}

fn programs_leaf(app: &SettingsApp) -> Leaf<Message> {
    let current_programs = app
        .macros
        .open_macro(&app.settings)
        .map(|entry| entry.programs.clone())
        .unwrap_or_default();
    let sought = app.sought_in_the_leaf.trim();
    let lower = sought.to_lowercase();

    let mut rows = Vec::new();

    if lower.is_empty() || words::macros_all_apps().to_lowercase().contains(&lower) {
        rows.push(ticked(
            words::macros_all_apps().to_owned(),
            current_programs.is_empty(),
            message(Asked::ClearPrograms),
        ));
    }

    let at_limit = current_programs.len() >= MAX_PROGRAMS;

    if at_limit {
        rows.push(Element::around(
            8.0,
            4.0,
            Element::prose(words::macros_programs_limit(MAX_PROGRAMS), Tone::Warning),
        ));
    }

    for entry in &app.shortcuts.programs {
        let id = entry.id.as_str();

        if !lower.is_empty()
            && !entry.name.to_lowercase().contains(&lower)
            && !id.to_lowercase().contains(&lower)
        {
            continue;
        }

        let is_chosen = current_programs.iter().any(|p| p.eq_ignore_ascii_case(id));

        if !is_chosen && at_limit {
            continue;
        }

        rows.push(Element::Item(Item {
            icon: None,
            picture: app.faces.of(Some(entry)),
            text: entry.name.clone(),
            tone: Tone::Plain,
            about: String::new(),
            is_chosen,
            means: Some(message(Asked::ToggleProgram(id.to_owned()))),
            menu: None,
        }));
    }

    for program in &current_programs {
        let already_known = app
            .shortcuts
            .programs
            .iter()
            .any(|entry| entry.id.eq_ignore_ascii_case(program));

        if already_known {
            continue;
        }

        let label = said::program_name(app, program);

        if !lower.is_empty() && !label.to_lowercase().contains(&lower) {
            continue;
        }

        rows.push(ticked(
            label,
            true,
            message(Asked::ToggleProgram(program.clone())),
        ));
    }

    if !sought.is_empty() && !at_limit {
        let already_in = current_programs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(sought));

        if !already_in {
            rows.push(Element::Item(Item {
                icon: Some(Icon::Plus),
                picture: None,
                text: words::macros_programs_add(sought),
                tone: Tone::Accent,
                about: String::new(),
                is_chosen: false,
                means: Some(message(Asked::ToggleProgram(sought.to_owned()))),
                menu: None,
            }));
        }
    }

    let search = Element::Typing(Typing {
        icon: Some(Icon::Search),
        takes_the_keys: true,
        ..field(
            "macros programs search",
            &app.sought_in_the_leaf,
            words::macros_programs_search(),
            Message::SeekInTheLeaf,
        )
    });

    let body = Element::stacked(vec![
        search,
        Element::gap(6.0),
        Element::scrolled("macros programs list", Element::column(rows)),
    ]);

    Leaf {
        view: body,
        wide: LEAF_WIDE,
        tallest: LEAF_TALL,
    }
}

fn choose_trigger_leaf(app: &SettingsApp) -> Leaf<Message> {
    let current = app
        .macros
        .open_macro(&app.settings)
        .and_then(|entry| entry.trigger);
    let sought = app.sought_in_the_leaf.trim().to_lowercase();

    let mut rows = Vec::new();

    rows.push(Element::around(
        8.0,
        4.0,
        Element::label(words::macros_choose_mouse()),
    ));

    for button in MouseButton::ALL {
        if button == MouseButton::Left {
            continue;
        }

        let name = said::mouse_button_chip(button);

        if !sought.is_empty() && !name.to_lowercase().contains(&sought) {
            continue;
        }

        rows.push(ticked(
            name.to_owned(),
            current == Some(MacroTrigger::Button(button)),
            message(Asked::SetTrigger(Some(MacroTrigger::Button(button)))),
        ));
    }

    rows.push(Element::around(
        8.0,
        4.0,
        Element::label(words::macros_choose_gamepad()),
    ));

    for button in GamepadButton::ALL {
        let name = words::macros_gamepad_trigger(said::gamepad_button_short(button));

        if !sought.is_empty() && !name.to_lowercase().contains(&sought) {
            continue;
        }

        rows.push(ticked(
            name,
            current == Some(MacroTrigger::Gamepad(button)),
            message(Asked::SetTrigger(Some(MacroTrigger::Gamepad(button)))),
        ));
    }

    let search = Element::Typing(Typing {
        icon: Some(Icon::Search),
        takes_the_keys: true,
        ..field(
            "macros trigger search",
            &app.sought_in_the_leaf,
            words::macros_trigger_choose(),
            Message::SeekInTheLeaf,
        )
    });

    Leaf {
        view: Element::stacked(vec![
            search,
            Element::gap(6.0),
            Element::scrolled("macros trigger list", Element::column(rows)),
        ]),
        wide: LEAF_WIDE,
        tallest: LEAF_TALL,
    }
}

fn key_step_leaf(app: &SettingsApp, editing: Option<usize>) -> Leaf<Message> {
    let mode = app.macros.key_step_mode;
    let sought = app.sought_in_the_leaf.trim().to_lowercase();

    let mode_row = Element::apart(
        4,
        vec![
            mode_button(
                "key mode press",
                words::macros_step_key_press_mode(),
                mode == KeyStepMode::Press,
                editing
                    .is_none()
                    .then(|| message(Asked::SetKeyMode(KeyStepMode::Press))),
            ),
            mode_button(
                "key mode down",
                words::macros_step_key_down_mode(),
                mode == KeyStepMode::Down,
                Some(message(Asked::SetKeyMode(KeyStepMode::Down))),
            ),
            mode_button(
                "key mode up",
                words::macros_step_key_up_mode(),
                mode == KeyStepMode::Up,
                Some(message(Asked::SetKeyMode(KeyStepMode::Up))),
            ),
        ],
    );

    let common_keys = [
        "e",
        "q",
        "r",
        "f",
        "g",
        "c",
        "v",
        "space",
        "enter",
        "tab",
        "escape",
        "backspace",
        "shift",
        "ctrl",
        "alt",
        "super",
        "up",
        "down",
        "left",
        "right",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
        "1",
        "2",
        "3",
        "4",
        "5",
        "a",
        "s",
        "d",
        "w",
    ];

    let mut rows = Vec::new();

    if let Ok(parsed) = sought.parse::<MacroKey>() {
        let label = said::key_label(parsed);
        let means = match editing {
            Some(index) => {
                let step = match mode {
                    KeyStepMode::Up => MacroStep::KeyUp(parsed),
                    KeyStepMode::Down | KeyStepMode::Press => MacroStep::KeyDown(parsed),
                };

                message(Asked::ChangeStep(index, step))
            }

            None => message(Asked::AddKey(parsed, mode)),
        };

        rows.push(ticked(label, false, means));
    }

    for key_str in common_keys {
        let Ok(key) = key_str.parse::<MacroKey>() else {
            continue;
        };
        let label = said::key_label(key);

        if !sought.is_empty()
            && !label.to_lowercase().contains(&sought)
            && !key_str.contains(&sought)
        {
            continue;
        }

        let means = match editing {
            Some(index) => {
                let step = match mode {
                    KeyStepMode::Up => MacroStep::KeyUp(key),
                    KeyStepMode::Down | KeyStepMode::Press => MacroStep::KeyDown(key),
                };

                message(Asked::ChangeStep(index, step))
            }

            None => message(Asked::AddKey(key, mode)),
        };

        rows.push(ticked(label, false, means));
    }

    let search = Element::Typing(Typing {
        icon: Some(Icon::Search),
        takes_the_keys: true,
        ..field(
            "macros key search",
            &app.sought_in_the_leaf,
            words::macros_step_key_listen(),
            Message::SeekInTheLeaf,
        )
    });

    Leaf {
        view: Element::stacked(vec![
            mode_row,
            Element::gap(6.0),
            search,
            Element::gap(6.0),
            Element::scrolled("macros key list", Element::column(rows)),
        ]),
        wide: 360.0,
        tallest: LEAF_TALL,
    }
}

fn click_step_leaf(app: &SettingsApp, editing: Option<usize>) -> Leaf<Message> {
    let mut rows = Vec::new();

    if editing.is_none() {
        rows.push(Element::around(
            8.0,
            4.0,
            Element::label(words::macros_step_click_mode()),
        ));

        for button in [
            MouseButton::Left,
            MouseButton::Right,
            MouseButton::Middle,
            MouseButton::Side,
            MouseButton::Extra,
        ] {
            rows.push(ticked(
                said::mouse_button_short(button).to_owned(),
                false,
                message(Asked::AddClick(button)),
            ));
        }
    }

    rows.push(Element::around(
        8.0,
        4.0,
        Element::label(words::macros_step_button_down_mode()),
    ));

    for button in MouseButton::ALL {
        let step = MacroStep::ButtonDown(button);
        let means = match editing {
            Some(index) => message(Asked::ChangeStep(index, step)),
            None => message(Asked::AddStep(step)),
        };

        rows.push(ticked(
            said::step_label(step, app.settings.windows.are_arranged),
            false,
            means,
        ));
    }

    rows.push(Element::around(
        8.0,
        4.0,
        Element::label(words::macros_step_button_up_mode()),
    ));

    for button in MouseButton::ALL {
        let step = MacroStep::ButtonUp(button);
        let means = match editing {
            Some(index) => message(Asked::ChangeStep(index, step)),
            None => message(Asked::AddStep(step)),
        };

        rows.push(ticked(
            said::step_label(step, app.settings.windows.are_arranged),
            false,
            means,
        ));
    }

    rows.push(Element::around(
        8.0,
        4.0,
        Element::label(words::macros_step_wheel_mode()),
    ));

    let wheel_presets = [
        (words::macros_step_wheel_up_dir(), 0i16, -1i16),
        (words::macros_step_wheel_down_dir(), 0, 1),
        (words::macros_step_wheel_left_dir(), -1, 0),
        (words::macros_step_wheel_right_dir(), 1, 0),
    ];

    for (label, x, y) in wheel_presets {
        let step = MacroStep::Wheel {
            x: x.clamp(-MAX_WHEEL_NOTCHES, MAX_WHEEL_NOTCHES),
            y: y.clamp(-MAX_WHEEL_NOTCHES, MAX_WHEEL_NOTCHES),
        };
        let means = match editing {
            Some(index) => message(Asked::ChangeStep(index, step)),
            None => message(Asked::AddStep(step)),
        };

        rows.push(ticked(label.to_owned(), false, means));
    }

    Leaf {
        view: Element::scrolled("macros click list", Element::column(rows)),
        wide: LEAF_WIDE,
        tallest: LEAF_TALL,
    }
}

fn action_step_leaf(app: &SettingsApp, editing: Option<usize>) -> Leaf<Message> {
    let are_arranged = app.settings.windows.are_arranged;
    let sought = app.sought_in_the_leaf.trim().to_lowercase();

    let options: Vec<(String, Message)> = Does::ALL
        .into_iter()
        .filter(|&does| does != Does::StopMacros)
        .filter_map(|does| {
            let name = shortcuts::name_of(does, are_arranged);

            if !sought.is_empty() && !name.to_lowercase().contains(&sought) {
                return None;
            }

            let step = MacroStep::Shortcut(does);
            let means = match editing {
                Some(index) => message(Asked::ChangeStep(index, step)),
                None => message(Asked::AddStep(step)),
            };

            Some((name.to_owned(), means))
        })
        .collect();

    to_choose_from(
        options,
        &app.sought_in_the_leaf,
        Some(Message::SeekInTheLeaf),
        |text, means| ticked(text, false, means),
    )
}

fn edit_step_leaf(app: &SettingsApp) -> Option<Leaf<Message>> {
    let index = app.macros.editing_step?;
    let entry = app.macros.open_macro(&app.settings)?;

    let step = *entry.steps.get(index)?;

    Some(match step {
        MacroStep::KeyDown(_) | MacroStep::KeyUp(_) => key_step_leaf(app, Some(index)),

        MacroStep::ButtonDown(_) | MacroStep::ButtonUp(_) | MacroStep::Wheel { .. } => {
            click_step_leaf(app, Some(index))
        }

        MacroStep::Shortcut(_) => action_step_leaf(app, Some(index)),
        MacroStep::Wait(_) => return None,
    })
}

fn mode_button(key: &str, text: &str, is_active: bool, means: Option<Message>) -> Element<Message> {
    let tone = if is_active { Tone::Accent } else { Tone::Plain };

    in_a_card::button(key, text, (tone, None), means)
}
