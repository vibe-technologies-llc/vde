use std::{mem, time::Duration};

use vde_config::{
    Does, Fixed, GamepadButton, MAX_STEPS, MAX_WHEEL_NOTCHES, MIN_REPEAT_ROUND_MS, Macro, MacroKey,
    MacroRepeat, MacroStep, MacroTrigger, THE_COLOR_PICKER, THE_SCREEN_KEYBOARD, THE_SECOND_SCREEN,
    THE_TASK_MANAGER,
};
use vde_core::{Chord, Edge, Modifiers};
use vde_input::{Input, Knob, Steer, Steering};
use vde_protocol::server::{
    vde_macro_pads_v1::{self, VdeMacroPadsV1},
    vde_macro_recorder_v1::{self, Reason, VdeMacroRecorderV1},
    vde_macros_v1::{self, VdeMacrosV1},
};
use vde_wm::{Placement, WindowId};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{Shell, Visitor, offering::Audience, surface::SurfaceId};

const MAX_CONCURRENT_MACROS: usize = 8;
const MAX_RECORD_DURATION: Duration = Duration::from_secs(60);
const A_NOTCH: i32 = 120;
const SETTINGS_APP_ID: &str = "vde-settings";
const KEYRING_APP_ID: &str = "vde-keyring";
const KEY_ESC: u16 = 1;
const KEY_BACKSPACE: u16 = 14;
const KEY_LEFTCTRL: u16 = 29;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_RIGHTSHIFT: u16 = 54;
const KEY_LEFTALT: u16 = 56;
const KEY_F1: u16 = 59;
const KEY_F10: u16 = 68;
const KEY_F11: u16 = 87;
const KEY_F12: u16 = 88;
const KEY_RIGHTCTRL: u16 = 97;
const KEY_RIGHTALT: u16 = 100;
const KEY_LEFTMETA: u16 = 125;
const KEY_RIGHTMETA: u16 = 126;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LensStep {
    Enlarge,
    Reduce,
    UsualSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TriggeredBy {
    Key(u16),
    Button(u16),
    Gamepad { pad: u32, button: GamepadButton },
}

#[derive(Clone, Debug)]
struct CompiledMacro {
    index: usize,
    raw: Macro,
    key_triggers: Vec<(Modifiers, u16)>,
    button_trigger: Option<u16>,
    gamepad_trigger: Option<GamepadButton>,
}

#[derive(Debug)]
struct RunningMacro {
    id: u64,
    macro_index: usize,
    repeat: MacroRepeat,
    source: TriggeredBy,
    steps: Vec<MacroStep>,
    next_step: usize,
    round_started_at: Duration,
    due_at: Duration,
    held_keys: Vec<u16>,
    held_buttons: Vec<u16>,
}

#[derive(Debug)]
struct Recording {
    raw: VdeMacroRecorderV1,
    window: WindowId,
    started_at: Duration,
    events: usize,
    wheel_remainder: (i32, i32),
    omitted_in_stretch: bool,
}

#[derive(Debug, Default)]
pub struct Macros {
    raw: Vec<Macro>,
    stop_chords: Vec<Chord>,
    compiled_stop: Vec<(Modifiers, u16)>,
    compiled: Vec<CompiledMacro>,
    has_key_triggers: bool,
    has_button_triggers: bool,
    has_gamepad_triggers: bool,
    running: Vec<RunningMacro>,
    next_id: u64,
    taken_keys: Vec<u16>,
    taken_buttons: Vec<u16>,
    person_keys: Vec<u16>,
    person_buttons: Vec<u16>,
    lifted_modifiers: Vec<u16>,
    controls: [bool; 2],
    alts: [bool; 2],
    supers: [bool; 2],
    shifts: [bool; 2],
    pad_source: Option<VdeMacroPadsV1>,
    recording: Option<Recording>,
    pending_lens: Vec<LensStep>,
}

impl Macros {
    pub fn with_defaults(keys: &vde_input::Keys) -> Self {
        let mut macros = Self {
            stop_chords: Does::StopMacros.usual(),
            ..Self::default()
        };

        macros.compile(keys);
        macros
    }

    const fn is_idle(&self) -> bool {
        !self.has_key_triggers
            && !self.has_button_triggers
            && self.running.is_empty()
            && self.recording.is_none()
            && self.taken_keys.is_empty()
            && self.taken_buttons.is_empty()
    }

    fn holding(&self) -> Modifiers {
        [
            (self.controls.contains(&true), Modifiers::CONTROL),
            (self.alts[0], Modifiers::ALT),
            (self.shifts.contains(&true), Modifiers::SHIFT),
            (self.supers.contains(&true), Modifiers::SUPER),
        ]
        .into_iter()
        .filter(|(is_held, _)| *is_held)
        .fold(Modifiers::NONE, |held, (_, modifier)| held | modifier)
    }

    fn update_modifier(&mut self, code: u16, is_pressed: bool) {
        match code {
            KEY_LEFTCTRL => self.controls[0] = is_pressed,
            KEY_RIGHTCTRL => self.controls[1] = is_pressed,
            KEY_LEFTALT => self.alts[0] = is_pressed,
            KEY_RIGHTALT => self.alts[1] = is_pressed,
            KEY_LEFTMETA => self.supers[0] = is_pressed,
            KEY_RIGHTMETA => self.supers[1] = is_pressed,
            KEY_LEFTSHIFT => self.shifts[0] = is_pressed,
            KEY_RIGHTSHIFT => self.shifts[1] = is_pressed,
            _ => {}
        }
    }

    fn reset_modifiers(&mut self) {
        self.controls = [false; 2];
        self.alts = [false; 2];
        self.supers = [false; 2];
        self.shifts = [false; 2];
    }

    fn sync_modifiers(&mut self, held: &[u32]) {
        self.reset_modifiers();

        for &code in held {
            if let Ok(code) = u16::try_from(code) {
                self.update_modifier(code, true);
            }
        }
    }

    fn is_rescue_chord(&self, code: u16) -> bool {
        if code == KEY_ESC && self.holding() == Modifiers::SUPER {
            return true;
        }

        if !self.controls.contains(&true) || !self.alts.contains(&true) {
            return false;
        }

        code == KEY_BACKSPACE
            || (KEY_F1..=KEY_F10).contains(&code)
            || matches!(code, KEY_F11 | KEY_F12)
    }

    fn is_stop_chord(&self, code: u16) -> bool {
        let held = self.holding();

        self.compiled_stop
            .iter()
            .any(|(wanted, key)| *key == code && *wanted == held)
    }

    fn compile(&mut self, keys: &vde_input::Keys) {
        self.compiled_stop = self
            .stop_chords
            .iter()
            .flat_map(|chord| {
                [
                    keys.code_of(chord.key),
                    keys.code_on_the_number_pad(chord.key),
                ]
                .into_iter()
                .flatten()
                .map(move |code| (chord.held, code))
            })
            .collect();

        self.compiled = self
            .raw
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_on && !entry.steps.is_empty())
            .filter_map(|(index, entry)| {
                let trigger = entry.trigger?;
                let mut key_triggers = Vec::new();
                let mut button_trigger = None;
                let mut gamepad_trigger = None;

                match trigger {
                    MacroTrigger::Key(chord) => {
                        if is_fixed_rescue_chord(chord) {
                            return None;
                        }

                        key_triggers.extend(
                            [
                                keys.code_of(chord.key),
                                keys.code_on_the_number_pad(chord.key),
                            ]
                            .into_iter()
                            .flatten()
                            .map(|code| (chord.held, code)),
                        );

                        if key_triggers.is_empty() {
                            return None;
                        }
                    }

                    MacroTrigger::Button(button) => {
                        button_trigger = Some(button.code());
                    }

                    MacroTrigger::Gamepad(button) => {
                        gamepad_trigger = Some(button);
                    }
                }

                Some(CompiledMacro {
                    index,
                    raw: entry.clone(),
                    key_triggers,
                    button_trigger,
                    gamepad_trigger,
                })
            })
            .collect();

        self.has_key_triggers = self
            .compiled
            .iter()
            .any(|entry| !entry.key_triggers.is_empty());
        self.has_button_triggers = self
            .compiled
            .iter()
            .any(|entry| entry.button_trigger.is_some());
        self.has_gamepad_triggers = self
            .compiled
            .iter()
            .any(|entry| entry.gamepad_trigger.is_some());
    }

    fn macro_holds_key(&self, code: u16) -> bool {
        self.running
            .iter()
            .any(|running| running.held_keys.contains(&code))
    }

    fn macro_holds_button(&self, code: u16) -> bool {
        self.running
            .iter()
            .any(|running| running.held_buttons.contains(&code))
    }

    fn takes_key(&mut self, code: u16) {
        if !self.taken_keys.contains(&code) {
            self.taken_keys.push(code);
        }
    }

    fn takes_button(&mut self, code: u16) {
        if !self.taken_buttons.contains(&code) {
            self.taken_buttons.push(code);
        }
    }

    fn next_running_id(&mut self) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        self.next_id
    }
}

fn forgets(codes: &mut Vec<u16>, code: u16) -> bool {
    let before = codes.len();

    codes.retain(|known| *known != code);
    codes.len() != before
}

const fn is_modifier_of_a_chord(code: u16) -> bool {
    matches!(
        code,
        KEY_LEFTCTRL
            | KEY_RIGHTCTRL
            | KEY_LEFTALT
            | KEY_LEFTMETA
            | KEY_RIGHTMETA
            | KEY_LEFTSHIFT
            | KEY_RIGHTSHIFT
    )
}

fn is_fixed_rescue_chord(chord: Chord) -> bool {
    vde_config::Bindings::default().taken(chord)
        == Some(vde_config::Taken::Always(Fixed::HearsTheKeysAgain))
        || vde_config::Bindings::default().taken(chord)
            == Some(vde_config::Taken::Always(Fixed::GoesToAConsole))
        || vde_config::Bindings::default().taken(chord)
            == Some(vde_config::Taken::Always(Fixed::Leaves))
}

impl Shell {
    pub fn has_macros(&mut self, macros: &[Macro]) {
        let clean: Vec<Macro> = macros.iter().map(Macro::sanitized).collect();

        if self.macros.raw == clean {
            return;
        }

        self.stop_macros();
        self.macros.raw = clean;
        self.macros.compile(self.seat.keys());
    }

    pub fn has_stop_macros_chords(&mut self, chords: &[Chord]) {
        if self.macros.stop_chords == chords {
            return;
        }

        self.macros.stop_chords = chords.to_vec();
        self.macros.compile(self.seat.keys());
    }

    pub(super) fn recompile_macros(&mut self) {
        self.stop_macros();
        self.macros.compile(self.seat.keys());
    }

    pub fn has_running_macros(&self) -> bool {
        !self.macros.running.is_empty()
    }

    pub fn is_recording_macro(&self) -> bool {
        self.macros.recording.is_some()
    }

    pub fn is_recording_macro_unsensitively(&self) -> bool {
        self.macros.recording.is_some() && !self.is_sensitive_for_macros()
    }

    pub fn take_lens_steps(&mut self) -> Vec<LensStep> {
        mem::take(&mut self.macros.pending_lens)
    }

    pub fn stop_macros(&mut self) {
        let running = mem::take(&mut self.macros.running);

        if running.is_empty() {
            return;
        }

        let person_keys = mem::take(&mut self.macros.person_keys);
        let person_buttons = mem::take(&mut self.macros.person_buttons);
        let time = self.now.as_millis() as u32;

        let mut released_keys = Vec::new();
        let mut released_buttons = Vec::new();

        for entry in running {
            for code in entry.held_keys.into_iter().rev() {
                if !person_keys.contains(&code) && !released_keys.contains(&code) {
                    released_keys.push(code);
                }
            }

            for button in entry.held_buttons.into_iter().rev() {
                if !person_buttons.contains(&button) && !released_buttons.contains(&button) {
                    released_buttons.push(button);
                }
            }
        }

        for code in released_keys {
            self.heed_a_key(code, false, time);
        }

        for button in released_buttons {
            self.click(button, false, time);
        }

        self.give_the_modifiers_back();
    }

    fn lift_the_modifiers_of_the_trigger(&mut self) {
        let time = self.now.as_millis() as u32;
        let lifted: Vec<u16> = self
            .seat
            .keys()
            .held()
            .iter()
            .filter_map(|code| u16::try_from(*code).ok())
            .filter(|code| is_modifier_of_a_chord(*code) && !self.macros.macro_holds_key(*code))
            .collect();

        for code in lifted {
            self.macros.person_keys.retain(|held| *held != code);
            self.macros.lifted_modifiers.push(code);
            self.heed_a_key(code, false, time);
        }
    }

    fn give_the_modifiers_back(&mut self) {
        let time = self.now.as_millis() as u32;

        for code in mem::take(&mut self.macros.lifted_modifiers) {
            self.heed_a_key(code, true, time);
        }
    }

    pub fn stop_macro_recording(&mut self) {
        self.end_macro_recording(Reason::Stopped);
    }

    pub(super) fn stop_macros_and_clear_triggers(&mut self) {
        self.macros.lifted_modifiers.clear();
        self.stop_macros();
        self.macros.taken_keys.clear();
        self.macros.taken_buttons.clear();
        self.macros.reset_modifiers();
    }

    pub(super) fn heed_the_gates_of_macros(&mut self) {
        if self.is_sensitive_for_macros() {
            if !self.macros.running.is_empty() {
                self.stop_macros();
            }
        } else if let Some(recording) = &mut self.macros.recording {
            recording.omitted_in_stretch = false;
        }
    }

    pub(super) fn focus_changed_for_macros(&mut self) {
        self.stop_macros();

        if !self.is_sensitive_for_macros()
            && let Some(recording) = &mut self.macros.recording
        {
            recording.omitted_in_stretch = false;
        }

        let left_window = self.macros.recording.as_ref().is_some_and(|recording| {
            self.desktop.focused().map(|window| window.id) != Some(recording.window)
        });

        if left_window {
            self.end_macro_recording(Reason::LeftWindow);
        }
    }

    pub(super) fn macros_due_at(&self) -> Option<Duration> {
        let playback = self
            .macros
            .running
            .iter()
            .map(|running| running.due_at)
            .min();
        let recording = self
            .macros
            .recording
            .as_ref()
            .map(|recording| recording.started_at + MAX_RECORD_DURATION);

        match (playback, recording) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    pub(super) fn play_macros_due(&mut self) {
        if self.macros.running.is_empty() && self.macros.recording.is_none() {
            return;
        }

        if self
            .macros
            .recording
            .as_ref()
            .is_some_and(|recording| self.now >= recording.started_at + MAX_RECORD_DURATION)
        {
            self.end_macro_recording(Reason::Limit);
        }

        if self.macros.running.is_empty() {
            return;
        }

        if self.is_sensitive_for_macros() {
            self.stop_macros();
            return;
        }

        let due_ids: Vec<u64> = self
            .macros
            .running
            .iter()
            .filter(|running| running.due_at <= self.now)
            .map(|running| running.id)
            .collect();

        for id in due_ids {
            self.advance_macro(id);
        }
    }

    pub(super) fn is_sensitive_for_macros(&self) -> bool {
        self.is_out_of_reach()
            || self.is_a_question_asked()
            || self.is_a_secret_typed()
            || self.is_keyring_focused()
    }

    fn is_keyring_focused(&self) -> bool {
        self.typed_into()
            .and_then(|surface| self.window_of(surface))
            .and_then(|window| self.toplevels.get(&window))
            .is_some_and(|toplevel| {
                toplevel.app_id == KEYRING_APP_ID
                    && self
                        .surfaces
                        .get(&toplevel.surface)
                        .and_then(|surface| surface.raw.client())
                        .is_some_and(|client| {
                            client
                                .get_data::<Visitor>()
                                .is_some_and(|visitor| visitor.is_ours)
                        })
            })
    }

    fn focused_program_names(&self) -> Option<(String, Option<String>)> {
        let surface = self.typed_into()?;
        let window = self.window_of(surface)?;
        let toplevel = self.toplevels.get(&window)?;
        let program = self
            .surfaces
            .get(&toplevel.surface)
            .and_then(|surface| surface.raw.client())
            .and_then(|client| client.get_data::<Visitor>()?.program.clone());

        Some((toplevel.app_id.clone(), program))
    }

    fn macro_matches_focused(&self, entry: &CompiledMacro) -> bool {
        if entry.raw.programs.is_empty() {
            return true;
        }

        let Some((app_id, program)) = self.focused_program_names() else {
            return false;
        };

        entry.raw.matches_program(&app_id, program.as_deref())
    }

    pub(super) fn hear_for_macros(&mut self, input: Input) -> bool {
        if self.macros.is_idle() {
            return false;
        }

        if let Input::Key { code, is_pressed } = input {
            self.macros.update_modifier(code, is_pressed);

            if is_pressed {
                if self.macros.is_rescue_chord(code) {
                    self.end_macro_recording(Reason::Stopped);
                    self.stop_macros();
                    return false;
                }

                if self.macros.is_stop_chord(code) {
                    if self.macros.recording.is_some() {
                        self.end_macro_recording(Reason::Stopped);
                        self.macros.takes_key(code);
                        return true;
                    }

                    if !self.macros.running.is_empty() {
                        self.stop_macros();
                        self.macros.takes_key(code);
                        return true;
                    }
                }
            }
        }

        if self.macros.recording.is_some() {
            return self.record_input(input);
        }

        match input {
            Input::Key {
                code,
                is_pressed: false,
            } => {
                if forgets(&mut self.macros.lifted_modifiers, code) {
                    return true;
                }

                if forgets(&mut self.macros.taken_keys, code) {
                    self.stop_while_held(TriggeredBy::Key(code));
                    return true;
                }

                if !self.macros.running.is_empty() {
                    self.macros.person_keys.retain(|held| *held != code);

                    if self.macros.macro_holds_key(code) {
                        return true;
                    }
                }
            }

            Input::Key {
                code,
                is_pressed: true,
            } => {
                forgets(&mut self.macros.taken_keys, code);

                if self.macros.has_key_triggers
                    && !self.is_sensitive_for_macros()
                    && !self.takes_all_keys()
                    && !self.is_sent_elsewhere()
                {
                    let held = self.macros.holding();
                    let matched = self
                        .macros
                        .compiled
                        .iter()
                        .find(|entry| {
                            entry
                                .key_triggers
                                .iter()
                                .any(|(mods, key)| *key == code && *mods == held)
                                && self.macro_matches_focused(entry)
                        })
                        .map(|entry| entry.index);

                    if let Some(macro_index) = matched {
                        self.macros.takes_key(code);
                        self.activate_macro(macro_index, TriggeredBy::Key(code));
                        return true;
                    }
                }

                if !self.macros.running.is_empty() {
                    if !self.macros.person_keys.contains(&code) {
                        self.macros.person_keys.push(code);
                    }

                    if self.macros.macro_holds_key(code) {
                        return true;
                    }
                }
            }

            Input::Button {
                code,
                is_pressed: false,
            } => {
                if forgets(&mut self.macros.taken_buttons, code) {
                    self.stop_while_held(TriggeredBy::Button(code));
                    return true;
                }

                if !self.macros.running.is_empty() {
                    self.macros.person_buttons.retain(|held| *held != code);

                    if self.macros.macro_holds_button(code) {
                        return true;
                    }
                }
            }

            Input::Button {
                code,
                is_pressed: true,
            } => {
                forgets(&mut self.macros.taken_buttons, code);

                if self.macros.has_button_triggers
                    && !self.is_sensitive_for_macros()
                    && !self.takes_all_keys()
                    && !self.is_sent_elsewhere()
                {
                    let matched = self
                        .macros
                        .compiled
                        .iter()
                        .find(|entry| {
                            entry.button_trigger == Some(code) && self.macro_matches_focused(entry)
                        })
                        .map(|entry| entry.index);

                    if let Some(macro_index) = matched {
                        self.macros.takes_button(code);
                        self.activate_macro(macro_index, TriggeredBy::Button(code));
                        return true;
                    }
                }

                if !self.macros.running.is_empty() {
                    if !self.macros.person_buttons.contains(&code) {
                        self.macros.person_buttons.push(code);
                    }

                    if self.macros.macro_holds_button(code) {
                        return true;
                    }
                }
            }

            _ => {}
        }

        false
    }

    fn activate_macro(&mut self, macro_index: usize, source: TriggeredBy) {
        let Some(compiled) = self
            .macros
            .compiled
            .iter()
            .find(|entry| entry.index == macro_index)
            .cloned()
        else {
            return;
        };

        if let Some(existing_id) = self
            .macros
            .running
            .iter()
            .find(|running| running.macro_index == macro_index)
            .map(|running| running.id)
        {
            if compiled.raw.repeat == MacroRepeat::UntilPressedAgain {
                self.stop_macro_by_id(existing_id);
            }

            return;
        }

        if self.macros.running.len() >= MAX_CONCURRENT_MACROS {
            return;
        }

        if self.macros.running.is_empty() {
            self.macros.person_keys = self
                .seat
                .keys()
                .held()
                .iter()
                .filter_map(|code| u16::try_from(*code).ok())
                .collect();
            self.macros.person_buttons = self.seat.buttons().to_vec();
            self.macros.sync_modifiers(self.seat.keys().held());
        }

        let id = self.macros.next_running_id();

        self.macros.running.push(RunningMacro {
            id,
            macro_index,
            repeat: compiled.raw.repeat,
            source,
            steps: compiled.raw.steps,
            next_step: 0,
            round_started_at: self.now,
            due_at: self.now,
            held_keys: Vec::new(),
            held_buttons: Vec::new(),
        });

        if matches!(source, TriggeredBy::Key(_)) {
            self.lift_the_modifiers_of_the_trigger();
        }

        self.advance_macro(id);
    }

    fn stop_while_held(&mut self, source: TriggeredBy) {
        let to_stop: Vec<u64> = self
            .macros
            .running
            .iter()
            .filter(|running| running.repeat == MacroRepeat::WhileHeld && running.source == source)
            .map(|running| running.id)
            .collect();

        for id in to_stop {
            self.stop_macro_by_id(id);
        }
    }

    fn stop_macros_from_pad(&mut self, pad: Option<u32>) {
        let to_stop: Vec<u64> = self
            .macros
            .running
            .iter()
            .filter(|running| match (running.source, pad) {
                (
                    TriggeredBy::Gamepad {
                        pad: running_pad, ..
                    },
                    Some(gone),
                ) => running_pad == gone,
                (TriggeredBy::Gamepad { .. }, None) => true,
                _ => false,
            })
            .map(|running| running.id)
            .collect();

        for id in to_stop {
            self.stop_macro_by_id(id);
        }
    }

    fn stop_macro_by_id(&mut self, id: u64) {
        let Some(at) = self
            .macros
            .running
            .iter()
            .position(|running| running.id == id)
        else {
            return;
        };
        let stopped = self.macros.running.remove(at);
        let time = self.now.as_millis() as u32;

        for code in stopped.held_keys.into_iter().rev() {
            if !self.macros.person_keys.contains(&code) && !self.macros.macro_holds_key(code) {
                self.heed_a_key(code, false, time);
            }
        }

        for button in stopped.held_buttons.into_iter().rev() {
            if !self.macros.person_buttons.contains(&button)
                && !self.macros.macro_holds_button(button)
            {
                self.click(button, false, time);
            }
        }

        if self.macros.running.is_empty() {
            self.macros.person_keys.clear();
            self.macros.person_buttons.clear();
            self.give_the_modifiers_back();
        }
    }

    fn advance_macro(&mut self, id: u64) {
        let mut restarted_this_tick = false;

        loop {
            if self.is_sensitive_for_macros() {
                self.stop_macros();
                return;
            }

            let step = {
                let Some(running) = self
                    .macros
                    .running
                    .iter_mut()
                    .find(|running| running.id == id)
                else {
                    return;
                };

                if running.due_at > self.now {
                    return;
                }

                if running.next_step < running.steps.len() {
                    let step = running.steps[running.next_step];

                    running.next_step += 1;
                    Some(step)
                } else {
                    None
                }
            };

            let Some(step) = step else {
                let repeat = self
                    .macros
                    .running
                    .iter()
                    .find(|running| running.id == id)
                    .map(|running| (running.repeat, running.round_started_at));
                let Some((repeat, round_started_at)) = repeat else {
                    return;
                };

                match repeat {
                    MacroRepeat::Once => {
                        self.stop_macro_by_id(id);
                        return;
                    }

                    MacroRepeat::WhileHeld | MacroRepeat::UntilPressedAgain => {
                        let min_round = Duration::from_millis(u64::from(MIN_REPEAT_ROUND_MS));
                        let min_next = round_started_at + min_round;

                        let Some(running) = self
                            .macros
                            .running
                            .iter_mut()
                            .find(|running| running.id == id)
                        else {
                            return;
                        };

                        running.next_step = 0;

                        if min_next > self.now || restarted_this_tick {
                            let next_at = if min_next > self.now {
                                min_next
                            } else {
                                self.now + min_round
                            };

                            running.due_at = next_at;
                            running.round_started_at = next_at;
                            return;
                        }

                        running.round_started_at = self.now;
                        running.due_at = self.now;
                        restarted_this_tick = true;
                        continue;
                    }
                }
            };

            match step {
                MacroStep::Wait(ms) => {
                    if let Some(running) = self
                        .macros
                        .running
                        .iter_mut()
                        .find(|running| running.id == id)
                    {
                        running.due_at = self.now + Duration::from_millis(u64::from(ms));
                    }

                    return;
                }

                MacroStep::KeyDown(key) => {
                    if let Some(code) = self.seat.keys().code_of(key.0) {
                        self.macro_press_key(id, code);
                    }
                }

                MacroStep::KeyUp(key) => {
                    if let Some(code) = self.seat.keys().code_of(key.0) {
                        self.macro_release_key(id, code);
                    }
                }

                MacroStep::ButtonDown(button) => {
                    self.macro_press_button(id, button.code());
                }

                MacroStep::ButtonUp(button) => {
                    self.macro_release_button(id, button.code());
                }

                MacroStep::Wheel { x, y } => {
                    let time = self.now.as_millis() as u32;

                    self.scroll(
                        (i32::from(x) * A_NOTCH, i32::from(y) * A_NOTCH),
                        false,
                        time,
                    );
                }

                MacroStep::Shortcut(does) => {
                    self.run_macro_shortcut(does);
                }
            }
        }
    }

    fn macro_press_key(&mut self, id: u64, code: u16) {
        let already_held_by_this = self
            .macros
            .running
            .iter()
            .find(|running| running.id == id)
            .is_none_or(|running| running.held_keys.contains(&code));

        if already_held_by_this {
            return;
        }

        let was_down = self.macros.person_keys.contains(&code) || self.macros.macro_holds_key(code);

        if let Some(running) = self
            .macros
            .running
            .iter_mut()
            .find(|running| running.id == id)
        {
            running.held_keys.push(code);
        }

        if !was_down {
            let time = self.now.as_millis() as u32;

            self.heed_a_key(code, true, time);
        }
    }

    fn macro_release_key(&mut self, id: u64, code: u16) {
        let was_held_by_this = self
            .macros
            .running
            .iter_mut()
            .find(|running| running.id == id)
            .is_some_and(|running| {
                let before = running.held_keys.len();

                running.held_keys.retain(|held| *held != code);
                running.held_keys.len() != before
            });

        if !was_held_by_this {
            return;
        }

        if !self.macros.person_keys.contains(&code) && !self.macros.macro_holds_key(code) {
            let time = self.now.as_millis() as u32;

            self.heed_a_key(code, false, time);
        }
    }

    fn macro_press_button(&mut self, id: u64, code: u16) {
        let already_held_by_this = self
            .macros
            .running
            .iter()
            .find(|running| running.id == id)
            .is_none_or(|running| running.held_buttons.contains(&code));

        if already_held_by_this {
            return;
        }

        let was_down =
            self.macros.person_buttons.contains(&code) || self.macros.macro_holds_button(code);

        if let Some(running) = self
            .macros
            .running
            .iter_mut()
            .find(|running| running.id == id)
        {
            running.held_buttons.push(code);
        }

        if !was_down {
            let time = self.now.as_millis() as u32;

            self.click(code, true, time);
        }
    }

    fn macro_release_button(&mut self, id: u64, code: u16) {
        let was_held_by_this = self
            .macros
            .running
            .iter_mut()
            .find(|running| running.id == id)
            .is_some_and(|running| {
                let before = running.held_buttons.len();

                running.held_buttons.retain(|held| *held != code);
                running.held_buttons.len() != before
            });

        if !was_held_by_this {
            return;
        }

        if !self.macros.person_buttons.contains(&code) && !self.macros.macro_holds_button(code) {
            let time = self.now.as_millis() as u32;

            self.click(code, false, time);
        }
    }

    fn run_macro_shortcut(&mut self, does: Does) {
        let strike_knob = |shell: &mut Self, knob: Knob| {
            shell.is_turned(knob, true);
            shell.is_turned(knob, false);
        };

        match does {
            Does::SwitchWindows => self.switch_windows(false),
            Does::SwitchWindowsBack => self.switch_windows(true),
            Does::SwitchWindowsOfTheProgram => self.switch_windows_of_the_program(false),
            Does::SwitchWindowsOfTheProgramBack => self.switch_windows_of_the_program(true),
            Does::Close => self.close_the_focused(),
            Does::Minimize => self.minimize_the_focused(),
            Does::Maximize => self.turn_the_focused(Placement::Maximized),
            Does::FillTheScreen => self.turn_the_focused(Placement::Fullscreen),
            Does::StayOnTop => self.keep_the_focused_on_top_or_not(),
            Does::SendBehind => self.send_the_focused_behind(),
            Does::Float => self.float_the_focused_or_not(),
            Does::TurnTheSplit => self.turn_the_focused_around(),
            Does::StepLeft => self.step_the_focused(Edge::Left),
            Does::StepRight => self.step_the_focused(Edge::Right),
            Does::StepUp => self.step_the_focused(Edge::Top),
            Does::StepDown => self.step_the_focused(Edge::Bottom),
            Does::SendLeft => self.send_the_focused(Edge::Left),
            Does::SendRight => self.send_the_focused(Edge::Right),
            Does::SendUp => self.send_the_focused(Edge::Top),
            Does::SendDown => self.send_the_focused(Edge::Bottom),
            Does::DesktopBefore => self.step_the_desk(true, false),
            Does::DesktopAfter => self.step_the_desk(false, false),
            Does::TakeToTheDesktopBefore => self.step_the_desk(true, true),
            Does::TakeToTheDesktopAfter => self.step_the_desk(false, true),
            Does::ShowTheDesktop => self.show_the_desk_or_the_windows(),
            Does::ShowAllWindows => self.show_all_windows_or_not(),
            Does::ArrangeTheDesktop => self.arrange_the_desk_or_not(),
            Does::Search => self.search(),
            Does::Clipboard => self.show_what_was_copied(),
            Does::Emoji => self.pick_an_emoji(),
            Does::Lock => self.ask_to_lock(),
            Does::Files => self.begin_a_program("vde-files"),
            Does::Settings => self.begin_a_program(SETTINGS_APP_ID),
            Does::Terminal => self.begin_a_program(""),
            Does::TaskManager => self.begin_a_program(THE_TASK_MANAGER),
            Does::SecondScreen => self.begin_a_program(THE_SECOND_SCREEN),
            Does::Louder => strike_knob(self, Knob::Louder),
            Does::Quieter => strike_knob(self, Knob::Quieter),
            Does::Silent => strike_knob(self, Knob::Silent),
            Does::Microphone => strike_knob(self, Knob::Microphone),
            Does::Brighter => strike_knob(self, Knob::Brighter),
            Does::Darker => strike_knob(self, Knob::Darker),
            Does::PlayOrPause => strike_knob(self, Knob::PlayOrPause),
            Does::Stop => strike_knob(self, Knob::Stop),
            Does::Next => strike_knob(self, Knob::Next),
            Does::Previous => strike_knob(self, Knob::Previous),
            Does::Picture => strike_knob(self, Knob::Picture),
            Does::PictureOfTheScreen => strike_knob(self, Knob::PictureOfTheScreen),
            Does::PictureOfTheWindow => strike_knob(self, Knob::PictureOfTheWindow),
            Does::Film => strike_knob(self, Knob::Film),
            Does::PickAColor => self.begin_a_program(THE_COLOR_PICKER),
            Does::Enlarge => self.macros.pending_lens.push(LensStep::Enlarge),
            Does::Reduce => self.macros.pending_lens.push(LensStep::Reduce),
            Does::UsualSize => self.macros.pending_lens.push(LensStep::UsualSize),
            Does::ScreenReader => self.asks_for_the_screen_reader(),
            Does::ScreenKeyboard => self.begin_a_program(THE_SCREEN_KEYBOARD),
            Does::PointerLeft => self.steers_once(Steer::Goes { right: -1, down: 0 }),
            Does::PointerRight => self.steers_once(Steer::Goes { right: 1, down: 0 }),
            Does::PointerUp => self.steers_once(Steer::Goes { right: 0, down: -1 }),
            Does::PointerDown => self.steers_once(Steer::Goes { right: 0, down: 1 }),
            Does::PointerClick => self.steers_once(Steer::Presses),
            Does::PointerRightClick => self.steers_once(Steer::PressesRight),
            Does::PressByLetters => {}
            Does::StopMacros => self.stop_macros(),
        }
    }

    fn steers_once(&mut self, steer: Steer) {
        let now = self.now;

        let mut steering = Steering::default();

        for is_pressed in [true, false] {
            for input in steering.steered(steer, is_pressed, now) {
                self.hear(input, now);
            }
        }
    }

    pub(super) fn lets_macro_pads_in(&mut self, raw: VdeMacroPadsV1) {
        self.stop_macros_from_pad(None);
        self.macros.pad_source = Some(raw);
    }

    fn hear_gamepad_button(&mut self, pad: u32, button: GamepadButton, is_pressed: bool) {
        if !is_pressed {
            self.stop_while_held(TriggeredBy::Gamepad { pad, button });
            return;
        }

        if !self.macros.has_gamepad_triggers
            || self.is_sensitive_for_macros()
            || self.takes_all_keys()
            || self.is_sent_elsewhere()
            || self.is_recording_macro()
        {
            return;
        }

        let matched = self
            .macros
            .compiled
            .iter()
            .find(|entry| {
                entry.gamepad_trigger == Some(button) && self.macro_matches_focused(entry)
            })
            .map(|entry| entry.index);

        if let Some(macro_index) = matched {
            self.activate_macro(macro_index, TriggeredBy::Gamepad { pad, button });
        }
    }

    fn may_record_macro(&self, client: &Client, surface: Option<&WlSurface>) -> Option<WindowId> {
        let visitor = client.get_data::<Visitor>()?;

        if !visitor.is_ours {
            return None;
        }

        let focused = self.desktop.focused()?.id;
        let toplevel = self.toplevels.get(&focused)?;

        if toplevel.app_id != SETTINGS_APP_ID {
            return None;
        }

        let focused_client = self.surfaces.get(&toplevel.surface)?.raw.client()?;
        let focused_visitor = focused_client.get_data::<Visitor>()?;

        if !focused_visitor.is_ours {
            return None;
        }

        if let Some(surface) = surface {
            let &surface_id = surface.data::<SurfaceId>()?;

            if surface_id != toplevel.surface || surface.client()?.id() != client.id() {
                return None;
            }
        } else {
            let caller_pid = visitor.process?;
            let focused_pid = focused_visitor.process?;

            if caller_pid != focused_pid {
                return None;
            }
        }

        Some(focused)
    }

    fn start_macro_recording(
        &mut self,
        client: &Client,
        raw: VdeMacroRecorderV1,
        surface: Option<&WlSurface>,
    ) {
        let Some(window) = self.may_record_macro(client, surface) else {
            raw.ended(Reason::Refused);
            return;
        };

        self.end_macro_recording(Reason::Stopped);
        self.stop_macros();
        self.macros.sync_modifiers(self.seat.keys().held());
        self.macros.recording = Some(Recording {
            raw,
            window,
            started_at: self.now,
            events: 0,
            wheel_remainder: (0, 0),
            omitted_in_stretch: false,
        });
    }

    fn end_macro_recording(&mut self, reason: Reason) {
        if let Some(recording) = self.macros.recording.take() {
            recording.raw.ended(reason);
        }
    }

    fn is_pointed_at_recording_window(&self, window: WindowId) -> bool {
        self.seat
            .pointed_at
            .and_then(|surface| self.window_of(surface))
            == Some(window)
    }

    fn record_input(&mut self, input: Input) -> bool {
        let is_recordable = matches!(
            input,
            Input::Key { .. } | Input::Button { .. } | Input::Scrolled { .. }
        );

        if !is_recordable {
            return false;
        }

        let ends_what_was_recorded = match input {
            Input::Key {
                code,
                is_pressed: false,
            } => forgets(&mut self.macros.taken_keys, code),
            Input::Button {
                code,
                is_pressed: false,
            } => forgets(&mut self.macros.taken_buttons, code),
            _ => false,
        };

        if self.is_sensitive_for_macros() {
            if let Some(recording) = &mut self.macros.recording
                && !recording.omitted_in_stretch
            {
                recording.omitted_in_stretch = true;
                recording.raw.omitted();
            }

            return ends_what_was_recorded;
        }

        let Some(window) = self.macros.recording.as_ref().map(|r| r.window) else {
            return false;
        };

        if let Some(recording) = &mut self.macros.recording {
            recording.omitted_in_stretch = false;
        }

        let elapsed = self.macros.recording.as_ref().map_or(0, |r| {
            self.now.saturating_sub(r.started_at).as_millis() as u32
        });

        match input {
            Input::Key { code, is_pressed } => {
                if is_pressed {
                    self.macros.takes_key(code);
                } else if !ends_what_was_recorded {
                    return false;
                }

                let name = self
                    .seat
                    .keys()
                    .key_of(code)
                    .and_then(MacroKey::of)
                    .map(|key| key.to_string())
                    .unwrap_or_default();

                let reached_limit = if let Some(recording) = &mut self.macros.recording {
                    recording
                        .raw
                        .key(u32::from(code), name, u32::from(is_pressed), elapsed);
                    recording.events += 1;
                    recording.events >= MAX_STEPS
                } else {
                    false
                };

                if reached_limit {
                    self.end_macro_recording(Reason::Limit);
                }

                true
            }

            Input::Button { code, is_pressed } => {
                let over_window = self.is_pointed_at_recording_window(window);

                if is_pressed && !over_window {
                    return false;
                }

                if is_pressed {
                    self.macros.takes_button(code);
                } else if !ends_what_was_recorded {
                    return false;
                }

                let reached_limit = if let Some(recording) = &mut self.macros.recording {
                    recording
                        .raw
                        .button(u32::from(code), u32::from(is_pressed), elapsed);
                    recording.events += 1;
                    recording.events >= MAX_STEPS
                } else {
                    false
                };

                if reached_limit {
                    self.end_macro_recording(Reason::Limit);
                }

                true
            }

            Input::Scrolled { right, down, .. } => {
                if !self.is_pointed_at_recording_window(window) {
                    return false;
                }

                let reached_limit = if let Some(recording) = &mut self.macros.recording {
                    let rx = recording.wheel_remainder.0.saturating_add(right);
                    let ry = recording.wheel_remainder.1.saturating_add(down);
                    let nx = (rx / A_NOTCH)
                        .clamp(-i32::from(MAX_WHEEL_NOTCHES), i32::from(MAX_WHEEL_NOTCHES));
                    let ny = (ry / A_NOTCH)
                        .clamp(-i32::from(MAX_WHEEL_NOTCHES), i32::from(MAX_WHEEL_NOTCHES));

                    recording.wheel_remainder = (rx - nx * A_NOTCH, ry - ny * A_NOTCH);

                    if nx != 0 || ny != 0 {
                        recording.raw.wheel(nx, ny, elapsed);
                        recording.events += 1;
                    }

                    recording.events >= MAX_STEPS
                } else {
                    false
                };

                if reached_limit {
                    self.end_macro_recording(Reason::Limit);
                }

                true
            }

            _ => false,
        }
    }
}

impl GlobalDispatch<VdeMacrosV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeMacrosV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeMacrosV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &VdeMacrosV1,
        request: vde_macros_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let vde_macros_v1::Request::Record { id, surface } = request {
            let raw = data.init(id, ());

            shell.start_macro_recording(client, raw, surface.as_ref());
        }
    }
}

impl Dispatch<VdeMacroRecorderV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeMacroRecorderV1,
        _: vde_macro_recorder_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeMacroRecorderV1, (): &()) {
        shell
            .macros
            .recording
            .take_if(|recording| recording.raw == *raw);
    }
}

impl Dispatch<VdeMacroPadsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeMacroPadsV1,
        request: vde_macro_pads_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if shell.macros.pad_source.as_ref() != Some(raw) {
            return;
        }

        match request {
            vde_macro_pads_v1::Request::Button {
                pad,
                button,
                is_pressed,
            } => {
                if let Some(button) = GamepadButton::called(&button) {
                    shell.hear_gamepad_button(pad, button, is_pressed != 0);
                }
            }

            vde_macro_pads_v1::Request::PadGone { pad } => {
                shell.stop_macros_from_pad(Some(pad));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeMacroPadsV1, (): &()) {
        if shell
            .macros
            .pad_source
            .take_if(|known| known == raw)
            .is_some()
        {
            shell.stop_macros_from_pad(None);
        }
    }
}
