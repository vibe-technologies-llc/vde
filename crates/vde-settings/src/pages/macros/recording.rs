use vde_config::{
    MAX_STEPS, MAX_WHEEL_NOTCHES, MacroKey, MacroStep, MouseButton, push_recorded_step,
};
use vde_core::{Chord, Held, Key, Modifiers};
use vde_toolkit::wayland::{RecordEndReason, RecordedEvent};

use super::deeds::Stopper;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordMode {
    Replace,
    Append,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordNotice {
    LeftWindow,
    Limit,
    Refused,
    Unavailable(String),
}

pub struct RecordingSession {
    pub generation: u64,
    pub stopper: Stopper,
    pub steps: Vec<MacroStep>,
    pub last_time: Option<u32>,
    pub had_omitted: bool,
    pub stopped_by_pointer: bool,
    pub held_keys: Vec<MacroKey>,
    pub base_steps_len: usize,
}

pub enum RecordOutcome {
    Continue,
    StopNow,
    Finished(RecordEndReason),
}

impl RecordingSession {
    pub fn start(
        generation: u64,
        stopper: Stopper,
        existing: &[MacroStep],
        mode: RecordMode,
    ) -> Self {
        let steps = match mode {
            RecordMode::Replace => Vec::new(),
            RecordMode::Append => existing.to_vec(),
        };
        let base_steps_len = steps.len();

        Self {
            generation,
            stopper,
            steps,
            last_time: None,
            had_omitted: false,
            stopped_by_pointer: false,
            held_keys: Vec::new(),
            base_steps_len,
        }
    }

    pub fn take_event(&mut self, event: RecordedEvent, is_over_stop: bool) -> RecordOutcome {
        match event {
            RecordedEvent::Key {
                name,
                is_pressed,
                time,
                ..
            } => {
                let Ok(key) = name.parse::<MacroKey>() else {
                    return RecordOutcome::Continue;
                };

                if is_pressed {
                    if !self.held_keys.contains(&key) {
                        self.held_keys.push(key);
                    }
                } else {
                    self.held_keys.retain(|&held| held != key);
                }

                let step = if is_pressed {
                    MacroStep::KeyDown(key)
                } else {
                    MacroStep::KeyUp(key)
                };

                if !push_recorded_step(&mut self.steps, &mut self.last_time, time, step) {
                    self.stopper.stop();
                    return RecordOutcome::Finished(RecordEndReason::Limit);
                }

                RecordOutcome::Continue
            }

            RecordedEvent::Button {
                button,
                is_pressed,
                time,
            } => {
                let Some(parsed) = u16::try_from(button).ok().and_then(MouseButton::from_code)
                else {
                    return RecordOutcome::Continue;
                };

                if is_pressed && parsed == MouseButton::Left && is_over_stop {
                    self.stopped_by_pointer = true;
                    self.stopper.stop();
                    return RecordOutcome::StopNow;
                }

                let step = if is_pressed {
                    MacroStep::ButtonDown(parsed)
                } else {
                    MacroStep::ButtonUp(parsed)
                };

                if !push_recorded_step(&mut self.steps, &mut self.last_time, time, step) {
                    self.stopper.stop();
                    return RecordOutcome::Finished(RecordEndReason::Limit);
                }

                RecordOutcome::Continue
            }

            RecordedEvent::Wheel { x, y, time } => {
                let x = x.clamp(-i32::from(MAX_WHEEL_NOTCHES), i32::from(MAX_WHEEL_NOTCHES)) as i16;
                let y = y.clamp(-i32::from(MAX_WHEEL_NOTCHES), i32::from(MAX_WHEEL_NOTCHES)) as i16;

                if x == 0 && y == 0 {
                    return RecordOutcome::Continue;
                }

                if !push_recorded_step(
                    &mut self.steps,
                    &mut self.last_time,
                    time,
                    MacroStep::Wheel { x, y },
                ) {
                    self.stopper.stop();
                    return RecordOutcome::Finished(RecordEndReason::Limit);
                }

                RecordOutcome::Continue
            }

            RecordedEvent::Omitted => {
                self.had_omitted = true;
                RecordOutcome::Continue
            }

            RecordedEvent::Ended(reason) => RecordOutcome::Finished(reason),
        }
    }

    pub fn finish(mut self, reason: RecordEndReason, stop_chords: &[Chord]) -> Vec<MacroStep> {
        if reason == RecordEndReason::Stopped && !self.stopped_by_pointer {
            trim_stop_chord(
                &mut self.steps,
                self.base_steps_len,
                &self.held_keys,
                stop_chords,
            );
        }

        if self.steps.len() > MAX_STEPS {
            self.steps.truncate(MAX_STEPS);
        }

        self.steps
    }
}

pub fn trim_stop_chord(
    steps: &mut Vec<MacroStep>,
    base_len: usize,
    held_keys: &[MacroKey],
    stop_chords: &[Chord],
) {
    let held_modifiers = modifiers_of_keys(held_keys);

    let Some(chord) = stop_chords
        .iter()
        .find(|chord| held_modifiers.has(chord.held))
    else {
        return;
    };

    let mut remaining_mods = chord.held;
    let trigger_key = MacroKey::of(chord.key);
    let mut trigger_cut = false;

    while steps.len() > base_len {
        let Some(&last) = steps.last() else {
            break;
        };

        if let MacroStep::KeyDown(key) = last {
            if !trigger_cut && trigger_key == Some(key) {
                steps.pop();
                pop_preceding_wait(steps, base_len);
                trigger_cut = true;
                continue;
            }

            if let Some(bit) = modifier_bit(key)
                && remaining_mods.has(bit)
            {
                steps.pop();
                pop_preceding_wait(steps, base_len);
                remaining_mods = remaining_mods & !bit;
                continue;
            }
        }

        break;
    }
}

fn pop_preceding_wait(steps: &mut Vec<MacroStep>, base_len: usize) {
    if steps.len() > base_len && matches!(steps.last(), Some(MacroStep::Wait(_))) {
        steps.pop();
    }
}

fn modifiers_of_keys(keys: &[MacroKey]) -> Modifiers {
    keys.iter().fold(Modifiers::NONE, |acc, &key| {
        acc | modifier_bit(key).unwrap_or(Modifiers::NONE)
    })
}

fn modifier_bit(key: MacroKey) -> Option<Modifiers> {
    Some(match key.0 {
        Key::Held(Held::LeftControl | Held::RightControl) => Modifiers::CONTROL,
        Key::Held(Held::LeftAlt | Held::RightAlt | Held::LevelThree) => Modifiers::ALT,
        Key::Held(Held::LeftShift | Held::RightShift) => Modifiers::SHIFT,

        Key::Held(Held::LeftSuper | Held::RightSuper | Held::LeftMeta | Held::RightMeta) => {
            Modifiers::SUPER
        }

        _ => return None,
    })
}
