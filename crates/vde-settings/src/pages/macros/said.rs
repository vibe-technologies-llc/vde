use vde_config::{
    Does, GamepadButton, Macro, MacroKey, MacroRepeat, MacroStep, MacroTrigger, MouseButton,
    Settings, Taken,
};
use vde_core::{Chord, Held, Key};
use vde_toolkit::widgets::{Icon, keys_in_words};
use vde_words::numbers;

use crate::{
    SettingsApp,
    pages::shortcuts::{self, Shortcuts},
    words,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clash {
    TakenByVde(String),
    TakenByFixed(String),
    TakenByMacro(String),
    RightClick,
}

impl Clash {
    pub fn message(&self) -> String {
        match self {
            Self::TakenByVde(other) => words::macros_trigger_taken_vde(other),
            Self::TakenByFixed(other) => words::macros_trigger_taken_fixed(other),
            Self::TakenByMacro(other) => words::macros_trigger_taken_macro(other),
            Self::RightClick => words::macros_trigger_right_warning().to_owned(),
        }
    }
}

pub fn macro_name(entry: &Macro) -> String {
    let trimmed = entry.name.trim();

    if trimmed.is_empty() {
        words::macros_untitled().to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn program_name(app: &SettingsApp, program: &str) -> String {
    let plain = program.strip_suffix(".desktop").unwrap_or(program);

    match vde_programs::of_a_window(&app.shortcuts.programs, plain) {
        Some(entry) => entry.name.clone(),
        None if program.is_empty() => "—".to_owned(),
        None => program.to_owned(),
    }
}

pub fn key_label(key: MacroKey) -> String {
    match key.0 {
        Key::Held(Held::LeftControl) => keys_in_words("ctrl"),
        Key::Held(Held::RightControl) => format!("Right {}", keys_in_words("ctrl")),
        Key::Held(Held::LeftAlt) => "Alt".to_owned(),
        Key::Held(Held::RightAlt) => "Right Alt".to_owned(),
        Key::Held(Held::LeftShift) => keys_in_words("shift"),
        Key::Held(Held::RightShift) => format!("Right {}", keys_in_words("shift")),
        Key::Held(Held::LeftSuper | Held::LeftMeta) => "Super".to_owned(),
        Key::Held(Held::RightSuper | Held::RightMeta) => "Right Super".to_owned(),
        Key::CapsLock => "Caps Lock".to_owned(),
        Key::ScrollLock => "Scroll Lock".to_owned(),
        Key::NumLock => "Num Lock".to_owned(),
        _ => keys_in_words(&key.to_string()),
    }
}

pub fn chord_label(chord: Chord) -> String {
    keys_in_words(&chord.to_string())
}

pub fn mouse_button_short(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => words::macros_mouse_left(),
        MouseButton::Right => words::macros_mouse_right(),
        MouseButton::Middle => words::macros_mouse_middle(),
        MouseButton::Side => words::macros_mouse_side(),
        MouseButton::Extra => words::macros_mouse_extra(),
        MouseButton::Forward => words::macros_mouse_forward(),
        MouseButton::Back => words::macros_mouse_back(),
        MouseButton::Task => words::macros_mouse_task(),
    }
}

pub fn mouse_button_chip(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Side => words::macros_mouse_button_side(),
        MouseButton::Extra => words::macros_mouse_button_extra(),
        other => mouse_button_short(other),
    }
}

pub fn gamepad_button_short(button: GamepadButton) -> &'static str {
    match button {
        GamepadButton::South => "A",
        GamepadButton::East => "B",
        GamepadButton::West => "X",
        GamepadButton::North => "Y",
        GamepadButton::LeftBumper => "LB",
        GamepadButton::RightBumper => "RB",
        GamepadButton::LeftTrigger => "LT",
        GamepadButton::RightTrigger => "RT",
        GamepadButton::LeftStick => "L3",
        GamepadButton::RightStick => "R3",
        GamepadButton::Back => "View",
        GamepadButton::Start => "Menu",
        GamepadButton::Guide => "Guide",
        GamepadButton::DpadUp => "D-pad ↑",
        GamepadButton::DpadDown => "D-pad ↓",
        GamepadButton::DpadLeft => "D-pad ←",
        GamepadButton::DpadRight => "D-pad →",
        GamepadButton::Share => "Share",
        GamepadButton::Touchpad => "Touchpad",
        GamepadButton::Paddle1 => "Paddle 1",
        GamepadButton::Paddle2 => "Paddle 2",
        GamepadButton::Paddle3 => "Paddle 3",
        GamepadButton::Paddle4 => "Paddle 4",
    }
}

pub fn trigger_short(trigger: Option<MacroTrigger>) -> String {
    match trigger {
        None => words::macros_missing_trigger().to_owned(),
        Some(MacroTrigger::Key(chord)) => chord_label(chord),
        Some(MacroTrigger::Button(button)) => mouse_button_short(button).to_owned(),

        Some(MacroTrigger::Gamepad(button)) => {
            words::macros_gamepad_trigger(gamepad_button_short(button))
        }
    }
}

pub fn trigger_chip(trigger: Option<MacroTrigger>) -> String {
    match trigger {
        None => words::macros_trigger_not_set().to_owned(),
        Some(MacroTrigger::Key(chord)) => chord_label(chord),
        Some(MacroTrigger::Button(button)) => mouse_button_chip(button).to_owned(),

        Some(MacroTrigger::Gamepad(button)) => {
            words::macros_gamepad_trigger(gamepad_button_short(button))
        }
    }
}

pub const fn trigger_icon(trigger: Option<MacroTrigger>) -> Icon {
    match trigger {
        None => Icon::Command,
        Some(MacroTrigger::Key(_)) => Icon::Keys,
        Some(MacroTrigger::Button(_)) => Icon::Mouse,
        Some(MacroTrigger::Gamepad(_)) => Icon::Games,
    }
}

pub fn repeat_name(repeat: MacroRepeat) -> &'static str {
    match repeat {
        MacroRepeat::Once => words::macros_repeat_once(),
        MacroRepeat::WhileHeld => words::macros_repeat_while_held(),
        MacroRepeat::UntilPressedAgain => words::macros_repeat_until_pressed(),
    }
}

pub fn programs_summary(programs: &[String], app: &SettingsApp) -> String {
    match programs {
        [] => words::macros_all_apps().to_owned(),
        [only] => program_name(app, only),
        many => words::macros_apps_count(many.len()),
    }
}

pub fn steps_summary(count: usize) -> String {
    if count == 0 {
        words::macros_missing_steps().to_owned()
    } else {
        words::macros_steps_count(count)
    }
}

pub fn macro_row_summary(entry: &Macro, app: &SettingsApp) -> String {
    words::macros_summary(
        programs_summary(&entry.programs, app),
        repeat_name(entry.repeat),
        steps_summary(entry.steps.len()),
        trigger_short(entry.trigger),
    )
}

pub fn total_duration_ms(steps: &[MacroStep]) -> u32 {
    steps
        .iter()
        .filter_map(|step| match step {
            MacroStep::Wait(ms) => Some(*ms),
            _ => None,
        })
        .fold(0u32, u32::saturating_add)
}

pub fn duration_text(ms: u32) -> String {
    let fmt = numbers();

    if ms >= 10_000 && ms % 1000 == 0 {
        words::macros_seconds(fmt.whole(u64::from(ms / 1000)))
    } else {
        words::macros_ms(fmt.whole(u64::from(ms)))
    }
}

pub fn step_timestamps(steps: &[MacroStep]) -> Vec<u32> {
    let mut elapsed = 0u32;
    let mut out = Vec::with_capacity(steps.len());

    for step in steps {
        out.push(elapsed);

        if let MacroStep::Wait(ms) = step {
            elapsed = elapsed.saturating_add(*ms);
        }
    }

    out
}

pub fn step_label(step: MacroStep, are_arranged: bool) -> String {
    let fmt = numbers();

    match step {
        MacroStep::KeyDown(key) => words::macros_step_key_down(key_label(key)),
        MacroStep::KeyUp(key) => words::macros_step_key_up(key_label(key)),
        MacroStep::ButtonDown(button) => words::macros_step_button_down(mouse_button_short(button)),
        MacroStep::ButtonUp(button) => words::macros_step_button_up(mouse_button_short(button)),

        MacroStep::Wheel { x, y } => match (x, y) {
            (0, y) if y < 0 => words::macros_step_wheel_up(fmt.whole(u64::from(y.unsigned_abs()))),
            (0, y) => words::macros_step_wheel_down(fmt.whole(u64::from(y.unsigned_abs()))),

            (x, 0) if x < 0 => {
                words::macros_step_wheel_left(fmt.whole(u64::from(x.unsigned_abs())))
            }

            (x, 0) => words::macros_step_wheel_right(fmt.whole(u64::from(x.unsigned_abs()))),
            (x, y) => words::macros_step_wheel_both(x.to_string(), y.to_string()),
        },

        MacroStep::Wait(_) => words::macros_step_wait().to_owned(),

        MacroStep::Shortcut(does) => {
            words::macros_step_shortcut(shortcuts::name_of(does, are_arranged))
        }
    }
}

pub fn step_timeline_label(step: MacroStep, are_arranged: bool) -> String {
    let fmt = numbers();

    match step {
        MacroStep::KeyDown(key) => format!("{} ↓", key_label(key)),
        MacroStep::KeyUp(key) => format!("{} ↑", key_label(key)),
        MacroStep::ButtonDown(button) => format!("{} ↓", timeline_mouse(button)),
        MacroStep::ButtonUp(button) => format!("{} ↑", timeline_mouse(button)),

        MacroStep::Wheel { x, y } => match (x, y) {
            (0, y) if y < 0 => format!("↑{}", -y),
            (0, y) => format!("↓{y}"),
            (x, 0) if x < 0 => format!("←{}", -x),
            (x, 0) => format!("→{x}"),
            (x, y) => format!("{x},{y}"),
        },

        MacroStep::Wait(ms) => words::macros_ms(fmt.whole(u64::from(ms))),
        MacroStep::Shortcut(does) => shortcuts::name_of(does, are_arranged).to_owned(),
    }
}

pub const fn timeline_mouse(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "Click",
        MouseButton::Right => "RClick",
        MouseButton::Middle => "MClick",
        MouseButton::Side => "M4",
        MouseButton::Extra => "M5",
        MouseButton::Forward => "Fwd",
        MouseButton::Back => "Back",
        MouseButton::Task => "Task",
    }
}

pub const fn step_icon(step: MacroStep) -> Icon {
    match step {
        MacroStep::KeyDown(_) | MacroStep::KeyUp(_) => Icon::Keys,
        MacroStep::ButtonDown(_) | MacroStep::ButtonUp(_) => Icon::Mouse,
        MacroStep::Wheel { .. } => Icon::Scroll,
        MacroStep::Wait(_) => Icon::Clock,
        MacroStep::Shortcut(_) => Icon::Command,
    }
}

pub fn unclosed_keys(steps: &[MacroStep]) -> Vec<MacroKey> {
    let mut held: Vec<MacroKey> = Vec::new();

    for step in steps {
        match *step {
            MacroStep::KeyDown(key) => {
                if !held.contains(&key) {
                    held.push(key);
                }
            }

            MacroStep::KeyUp(key) => {
                held.retain(|&other| other != key);
            }

            _ => {}
        }
    }

    held
}

pub fn stop_macros_chords_label(settings: &Settings) -> Option<String> {
    let chords = settings.keys.of(Does::StopMacros);
    let first = chords.first()?;

    Some(chord_label(*first))
}

pub fn trigger_clash(
    trigger: MacroTrigger,
    own_index: usize,
    settings: &Settings,
    shortcuts: &Shortcuts,
) -> Option<Clash> {
    if let MacroTrigger::Button(MouseButton::Right) = trigger {
        return Some(Clash::RightClick);
    }

    if let Some(other) = settings
        .macros
        .iter()
        .enumerate()
        .find(|(index, entry)| *index != own_index && entry.trigger == Some(trigger))
        .map(|(_, entry)| macro_name(entry))
    {
        return Some(Clash::TakenByMacro(other));
    }

    if let MacroTrigger::Key(chord) = trigger
        && let Some(taken) = settings.keys.taken(chord)
    {
        let label = shortcuts.told(&taken, settings.windows.are_arranged);

        return Some(match taken {
            Taken::Always(_) => Clash::TakenByFixed(label),
            _ => Clash::TakenByVde(label),
        });
    }

    None
}
