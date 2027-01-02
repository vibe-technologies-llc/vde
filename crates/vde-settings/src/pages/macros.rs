mod deeds;
mod editor;
mod leaves;
mod list;
mod recording;
mod said;
#[cfg(test)]
pub mod stage;
#[cfg(test)]
mod tests;
mod timeline;

use std::{cell::Cell, collections::BTreeSet, fmt, rc::Rc, sync::Arc, thread};

use parking_lot::Mutex;
use vde_config::{
    Does, GamepadButton, MAX_MACROS, MAX_NAME_LEN, MAX_PROGRAMS, MAX_STEPS, MAX_WAIT_MS,
    MAX_WHEEL_NOTCHES, Macro, MacroKey, MacroRepeat, MacroStep, MacroTrigger, MouseButton,
    Settings,
};
use vde_core::{Chord, Key, KeyEvent, Modifiers};
use vde_pads::{Access, GamepadInfo, LiveOptions, LivePad, PadState, Watcher};
use vde_toolkit::{
    Desk, Element, Heeded, Input, Leaf, Post, Shuffle,
    wayland::{PointerButton, RecordEndReason, RecordedEvent},
    widgets::{Question, Rect},
};
use vde_words::common;

#[cfg(test)]
pub use self::deeds::Stopper;
pub use self::{
    deeds::Door,
    recording::{RecordMode, RecordNotice},
};
use self::{
    recording::{RecordOutcome, RecordingSession},
    timeline::KeptTimeline,
};
use crate::{
    Message, SettingsApp,
    sheet::{Change, Sheet},
    words,
};

pub const NAME_FIELD: &str = "macros name field";
pub const REPEAT_LEAF: &str = "macros repeat leaf";
pub const PROGRAMS_LEAF: &str = "macros programs leaf";
pub const CHOOSE_TRIGGER_LEAF: &str = "macros choose trigger leaf";
pub const ADD_KEY_LEAF: &str = "macros add key leaf";
pub const ADD_CLICK_LEAF: &str = "macros add click leaf";
pub const ADD_ACTION_LEAF: &str = "macros add action leaf";
pub const EDIT_STEP_LEAF: &str = "macros edit step leaf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id(u64);

impl Id {
    pub fn key(self) -> String {
        format!("macro {}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyStepMode {
    #[default]
    Press,
    Down,
    Up,
}

#[derive(Clone, Debug)]
pub(crate) struct Deleted {
    place: usize,
    entry: Macro,
    name: String,
}

#[derive(Clone)]
pub struct OpenedLivePad(Arc<Mutex<Option<LivePad>>>);

impl OpenedLivePad {
    fn of(live: LivePad) -> Self {
        Self(Arc::new(Mutex::new(Some(live))))
    }

    fn take(&self) -> Option<LivePad> {
        self.0.lock().take()
    }
}

impl fmt::Debug for OpenedLivePad {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OpenedLivePad")
    }
}

#[derive(Clone, Debug)]
pub enum Asked {
    NewMacro,
    Open(Id),
    Back,
    Toggle(Id),
    AskRemove(Id),
    ConfirmRemove(Id),
    UndoRemove,
    OpenStopShortcut,
    TypeName(String),
    CommitName,
    StartTriggerListen,
    CancelTriggerListen,
    ClearTrigger,
    OpenChooseTrigger,
    SetTrigger(Option<MacroTrigger>),
    OpenRepeat,
    SetRepeat(MacroRepeat),
    OpenPrograms,
    ToggleProgram(String),
    ClearPrograms,
    RequestRecord,
    StartRecord(RecordMode),
    StopRecording,
    Recorded(u64, RecordedEvent),
    SelectStep(usize),
    OpenAddKey,
    OpenAddClick,
    OpenAddAction,
    OpenEditStep(usize),
    SetKeyMode(KeyStepMode),
    AddKey(MacroKey, KeyStepMode),
    AddClick(MouseButton),
    AddWait,
    AddStep(MacroStep),
    ChangeStep(usize, MacroStep),
    MoveStep(usize, usize),
    ShuffleStep(usize, Shuffle),
    RemoveStep(usize),
    Pads(Vec<GamepadInfo>),
    PadOpened(u64, OpenedLivePad),
    PadState(u64, Box<PadState>),
}

#[derive(Default)]
pub struct MacrosPage {
    door: Option<Door>,
    is_in_sight: bool,
    pub(crate) ids: Vec<Id>,
    followed: Vec<Macro>,
    last_id: u64,
    pub(crate) open: Option<Id>,
    pub(crate) draft_name: String,
    draft_dirty: bool,
    pub(crate) selected_step: Option<usize>,
    pub(crate) editing_step: Option<usize>,
    pub(crate) key_step_mode: KeyStepMode,
    pub(crate) is_listening_trigger: bool,
    pub(crate) trigger_warning: Option<String>,
    pub(crate) recording: Option<RecordingSession>,
    record_generation: u64,
    pub(crate) record_notice: Option<RecordNotice>,
    pub(crate) omitted_notice: bool,
    pub(crate) stop_rect: Rc<Cell<Option<Rect>>>,
    is_pointer_over_stop: bool,
    pub(crate) kept_timeline: KeptTimeline,
    pub(crate) deleted: Option<Deleted>,
    pad_watcher: Option<Watcher>,
    pads: Vec<GamepadInfo>,
    pad_lives: Vec<Arc<LivePad>>,
    pad_generation: u64,
    pad_previous: BTreeSet<GamepadButton>,
}

fn message(asked: Asked) -> Message {
    Message::Macros(asked)
}

impl MacrosPage {
    pub fn of_this_computer() -> Self {
        Self::through(Door::of_this_computer())
    }

    pub fn through(door: Door) -> Self {
        Self {
            door: Some(door),
            ..Self::default()
        }
    }

    pub fn depth(&self) -> &'static str {
        if self.open.is_some() { "edit" } else { "" }
    }

    pub fn goes_back(&self) -> Option<Message> {
        self.open.map(|_| message(Asked::Back))
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn active_steps<'a>(&'a self, entry: &'a Macro) -> &'a [MacroStep] {
        match &self.recording {
            Some(session) => &session.steps,
            None => &entry.steps,
        }
    }

    pub fn open_index(&self) -> Option<usize> {
        let open = self.open?;

        self.ids.iter().position(|&id| id == open)
    }

    pub fn open_macro<'a>(&self, settings: &'a Settings) -> Option<&'a Macro> {
        settings.macros.get(self.open_index()?)
    }

    pub fn follow(&mut self, macros: &[Macro]) {
        if self.followed == macros {
            return;
        }

        let is_as_long = self.followed.len() == macros.len();
        let mut old: Vec<Option<(Id, Macro)>> = self
            .ids
            .drain(..)
            .zip(self.followed.drain(..))
            .map(Some)
            .collect();

        let mut ids: Vec<Option<Id>> = macros
            .iter()
            .map(|entry| {
                old.iter_mut()
                    .find(|one| one.as_ref().is_some_and(|(_, known)| known == entry))
                    .and_then(Option::take)
                    .map(|(id, _)| id)
            })
            .collect();

        if is_as_long {
            for (id, one) in ids.iter_mut().zip(&mut old) {
                if id.is_none() {
                    *id = one.take().map(|(id, _)| id);
                }
            }
        }

        for id in ids {
            let id = id.unwrap_or_else(|| {
                self.last_id += 1;
                Id(self.last_id)
            });

            self.ids.push(id);
        }

        self.followed = macros.to_vec();

        if let Some(open) = self.open {
            if let Some(index) = self.ids.iter().position(|&id| id == open) {
                if !self.draft_dirty
                    && let Some(entry) = macros.get(index)
                {
                    self.draft_name = entry.name.clone();
                }

                if let Some(entry) = macros.get(index)
                    && self
                        .selected_step
                        .is_some_and(|selected| selected >= entry.steps.len())
                {
                    self.selected_step = entry.steps.len().checked_sub(1);
                }
            } else {
                self.close_editor();
            }
        }
    }

    pub fn leave(&mut self) {
        self.stop_active_recording();
        self.stop_pad_listening();
        self.is_listening_trigger = false;
        self.trigger_warning = None;
        self.open = None;
        self.draft_name.clear();
        self.draft_dirty = false;
        self.selected_step = None;
        self.editing_step = None;
        self.deleted = None;
    }

    pub fn turn_to(&mut self, is_in_sight: bool, settings: &Settings, post: &Post<Message>) {
        self.is_in_sight = is_in_sight;
        self.follow(&settings.macros);

        if !is_in_sight {
            self.stop_active_recording();
            self.stop_pad_listening();
            self.is_listening_trigger = false;
        } else if self.is_listening_trigger {
            self.ensure_pad_listening(post);
        }
    }

    pub fn commit_pending(&mut self, settings: &Settings) -> Option<Change> {
        if !self.draft_dirty {
            return None;
        }

        let index = self.open_index()?;
        let entry = settings.macros.get(index)?;
        let cleaned = truncate_name(&self.draft_name);

        self.draft_dirty = false;

        if cleaned == entry.name {
            return None;
        }

        let mut updated = entry.clone();

        updated.name = cleaned;
        Some(replace_macro(index, updated))
    }

    pub fn hears(
        &mut self,
        input: Input<'_>,
        settings: &Settings,
    ) -> Option<(Heeded, Option<Change>)> {
        if self.is_recording() {
            if let Input::Pointed(at) = input {
                self.is_pointer_over_stop = at.is_some_and(|(x, y)| {
                    self.stop_rect.get().is_some_and(|rect| {
                        x >= rect.x && x <= rect.right() && y >= rect.y && y <= rect.bottom()
                    })
                });
            }

            return None;
        }

        if self.is_listening_trigger {
            match input {
                Input::Key(event) => {
                    return Some(self.hear_trigger_key(event, settings));
                }

                Input::Pressed(_, button) => {
                    if button == PointerButton::Left {
                        return None;
                    }

                    let mouse = mouse_button_of(button);

                    return Some(self.apply_trigger(Some(MacroTrigger::Button(mouse)), settings));
                }

                _ => return None,
            }
        }

        if let Input::Key(event) = input
            && self.open.is_some()
            && let Some(selected) = self.selected_step
        {
            let mods = event.modifiers.without_locks();

            if mods == Modifiers::ALT {
                match event.key {
                    Key::Up if selected > 0 => {
                        let change = self.move_step(selected, selected - 1, settings);

                        return Some((Heeded::Anew, change));
                    }

                    Key::Down => {
                        let len = self
                            .open_macro(settings)
                            .map_or(0, |entry| entry.steps.len());

                        if selected + 1 < len {
                            let change = self.move_step(selected, selected + 1, settings);

                            return Some((Heeded::Anew, change));
                        }
                    }

                    _ => {}
                }
            }
        }

        None
    }

    fn hear_trigger_key(
        &mut self,
        event: &KeyEvent,
        settings: &Settings,
    ) -> (Heeded, Option<Change>) {
        if event.key == Key::Escape && event.modifiers.without_locks().is_empty() {
            self.is_listening_trigger = false;
            self.stop_pad_listening();
            return (Heeded::Anew, None);
        }

        if event.key == Key::Backspace && event.modifiers.without_locks().is_empty() {
            return self.apply_trigger(None, settings);
        }

        if matches!(event.key, Key::Held(_)) {
            return (Heeded::AsBefore, None);
        }

        let chord = Chord {
            held: event.modifiers.without_locks(),
            key: event.key,
        };

        if chord.is_needed_to_type() && !chord.can_be_spared_when_typing() {
            self.trigger_warning = Some(words::macros_trigger_needed().to_owned());
            return (Heeded::Anew, None);
        }

        self.apply_trigger(Some(MacroTrigger::Key(chord)), settings)
    }

    fn apply_trigger(
        &mut self,
        trigger: Option<MacroTrigger>,
        settings: &Settings,
    ) -> (Heeded, Option<Change>) {
        if trigger == Some(MacroTrigger::Button(MouseButton::Left)) {
            self.trigger_warning = Some(words::macros_trigger_left_blocked().to_owned());
            return (Heeded::Anew, None);
        }

        self.is_listening_trigger = false;
        self.stop_pad_listening();
        self.trigger_warning = None;

        let Some(index) = self.open_index() else {
            return (Heeded::Anew, None);
        };
        let Some(entry) = settings.macros.get(index) else {
            return (Heeded::Anew, None);
        };

        if entry.trigger == trigger {
            return (Heeded::Anew, None);
        }

        let mut updated = entry.clone();

        updated.trigger = trigger;
        (Heeded::Anew, Some(replace_macro(index, updated)))
    }

    pub fn take(
        &mut self,
        asked: Asked,
        settings: &Settings,
        desk: &mut Desk<Message>,
    ) -> Option<Change> {
        self.follow(&settings.macros);

        match asked {
            Asked::NewMacro => {
                if settings.macros.len() >= MAX_MACROS {
                    return None;
                }

                let new_macro = Macro::default();
                let new_index = settings.macros.len();

                self.last_id += 1;

                let new_id = Id(self.last_id);

                self.ids.push(new_id);
                self.followed.push(new_macro.clone());
                self.open_editor(new_id, &new_macro);

                Some(Change::by(move |settings| {
                    if settings.macros.len() < MAX_MACROS {
                        settings
                            .macros
                            .insert(new_index.min(settings.macros.len()), new_macro.clone());
                    }
                }))
            }

            Asked::Open(id) => {
                let pending = self.commit_pending(settings);
                let index = self.ids.iter().position(|&known| known == id)?;
                let entry = settings.macros.get(index)?;

                self.open_editor(id, entry);
                pending
            }

            Asked::Back => {
                let pending = self.commit_pending(settings);

                self.close_editor();
                pending
            }

            Asked::Toggle(id) => {
                let index = self.ids.iter().position(|&known| known == id)?;
                let entry = settings.macros.get(index)?;
                let mut updated = entry.clone();

                updated.is_on = !updated.is_on;
                Some(replace_macro(index, updated))
            }

            Asked::AskRemove(id) => {
                let index = self.ids.iter().position(|&known| known == id)?;
                let entry = settings.macros.get(index)?;
                let name = said::macro_name(entry);
                let question = Question::new(
                    words::macros_remove_title(&name),
                    words::macros_remove_body().to_owned(),
                    words::macros_remove(),
                    message(Asked::ConfirmRemove(id)),
                )
                .deletes();

                desk.ask(question);
                None
            }

            Asked::ConfirmRemove(id) => {
                let index = self.ids.iter().position(|&known| known == id)?;
                let entry = settings.macros.get(index)?.clone();
                let name = said::macro_name(&entry);

                self.deleted = Some(Deleted {
                    place: index,
                    entry: entry.clone(),
                    name,
                });

                if self.open == Some(id) {
                    self.close_editor();
                }

                Some(Change::by(move |settings| {
                    if let Some(pos) = settings
                        .macros
                        .get(index)
                        .filter(|existing| **existing == entry)
                        .map(|_| index)
                        .or_else(|| {
                            settings
                                .macros
                                .iter()
                                .position(|existing| *existing == entry)
                        })
                    {
                        settings.macros.remove(pos);
                    }
                }))
            }

            Asked::UndoRemove => {
                let deleted = self.deleted.take()?;
                let place = deleted.place;
                let entry = deleted.entry;

                Some(Change::by(move |settings| {
                    if settings.macros.len() < MAX_MACROS {
                        let at = place.min(settings.macros.len());

                        settings.macros.insert(at, entry.clone());
                    }
                }))
            }

            Asked::OpenStopShortcut => None,

            Asked::TypeName(text) => {
                self.draft_name = text;
                self.draft_dirty = true;
                None
            }

            Asked::CommitName => self.commit_pending(settings),

            Asked::StartTriggerListen => {
                let pending = self.commit_pending(settings);

                self.is_listening_trigger = true;
                self.trigger_warning = None;
                self.ensure_pad_listening(&desk.post());
                pending
            }

            Asked::CancelTriggerListen => {
                self.is_listening_trigger = false;
                self.stop_pad_listening();
                None
            }

            Asked::ClearTrigger => {
                let (_, change) = self.apply_trigger(None, settings);

                change
            }

            Asked::OpenChooseTrigger => None,

            Asked::SetTrigger(trigger) => {
                desk.leave_the_leaf();

                let (_, change) = self.apply_trigger(trigger, settings);

                change
            }

            Asked::OpenRepeat => None,

            Asked::SetRepeat(repeat) => {
                desk.leave_the_leaf();

                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;

                if entry.repeat == repeat {
                    return None;
                }

                let mut updated = entry.clone();

                updated.repeat = repeat;
                Some(replace_macro(index, updated))
            }

            Asked::OpenPrograms => None,

            Asked::ToggleProgram(program) => {
                let trimmed = program.trim();

                if trimmed.is_empty() {
                    return None;
                }

                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;
                let mut updated = entry.clone();

                if let Some(pos) = updated
                    .programs
                    .iter()
                    .position(|existing| existing.eq_ignore_ascii_case(trimmed))
                {
                    updated.programs.remove(pos);
                } else if updated.programs.len() < MAX_PROGRAMS {
                    updated.programs.push(trimmed.to_owned());
                }

                Some(replace_macro(index, updated))
            }

            Asked::ClearPrograms => {
                desk.leave_the_leaf();

                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;

                if entry.programs.is_empty() {
                    return None;
                }

                let mut updated = entry.clone();

                updated.programs.clear();
                Some(replace_macro(index, updated))
            }

            Asked::RequestRecord => {
                let pending = self.commit_pending(settings);
                let entry = self.open_macro(settings)?;

                if entry.steps.is_empty() {
                    self.begin_recording(RecordMode::Replace, settings, desk);
                } else {
                    let question = Question::new(
                        words::macros_replace_title().to_owned(),
                        words::macros_replace_body(said::steps_summary(entry.steps.len())),
                        words::macros_replace(),
                        message(Asked::StartRecord(RecordMode::Replace)),
                    )
                    .or_else(
                        words::macros_append(),
                        message(Asked::StartRecord(RecordMode::Append)),
                    )
                    .or(common::cancel());

                    desk.ask(question);
                }

                pending
            }

            Asked::StartRecord(mode) => {
                self.begin_recording(mode, settings, desk);
                None
            }

            Asked::StopRecording => {
                if let Some(session) = self.recording.take() {
                    session.stopper.stop();
                    self.stop_rect.set(None);
                    self.is_pointer_over_stop = false;

                    return self.finish_recording(session, RecordEndReason::Stopped, settings);
                }

                None
            }

            Asked::Recorded(generation, event) => {
                let is_current = self
                    .recording
                    .as_ref()
                    .is_some_and(|session| session.generation == generation);

                if !is_current {
                    return None;
                }

                let outcome = self
                    .recording
                    .as_mut()?
                    .take_event(event, self.is_pointer_over_stop);

                match outcome {
                    RecordOutcome::Continue => None,

                    RecordOutcome::StopNow => {
                        let session = self.recording.take()?;

                        self.stop_rect.set(None);
                        self.is_pointer_over_stop = false;
                        self.finish_recording(session, RecordEndReason::Stopped, settings)
                    }

                    RecordOutcome::Finished(reason) => {
                        let session = self.recording.take()?;

                        self.stop_rect.set(None);
                        self.is_pointer_over_stop = false;
                        self.finish_recording(session, reason, settings)
                    }
                }
            }

            Asked::SelectStep(index) => {
                self.selected_step = Some(index);
                None
            }

            Asked::OpenAddKey => {
                self.editing_step = None;
                self.key_step_mode = KeyStepMode::Press;
                None
            }

            Asked::OpenAddClick | Asked::OpenAddAction => {
                self.editing_step = None;
                None
            }

            Asked::OpenEditStep(index) => {
                self.editing_step = Some(index);

                if let Some(step) = self
                    .open_macro(settings)
                    .and_then(|entry| entry.steps.get(index))
                {
                    self.key_step_mode = match step {
                        MacroStep::KeyUp(_) => KeyStepMode::Up,
                        _ => KeyStepMode::Down,
                    };
                }

                None
            }

            Asked::SetKeyMode(mode) => {
                self.key_step_mode = mode;
                None
            }

            Asked::AddKey(key, mode) => {
                desk.leave_the_leaf();

                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;
                let mut updated = entry.clone();

                match mode {
                    KeyStepMode::Press => {
                        if updated.steps.len() + 2 <= MAX_STEPS {
                            updated.steps.push(MacroStep::KeyDown(key));
                            updated.steps.push(MacroStep::KeyUp(key));
                        } else if updated.steps.len() < MAX_STEPS {
                            updated.steps.push(MacroStep::KeyDown(key));
                        } else {
                            return None;
                        }
                    }

                    KeyStepMode::Down => {
                        if updated.steps.len() >= MAX_STEPS {
                            return None;
                        }

                        updated.steps.push(MacroStep::KeyDown(key));
                    }

                    KeyStepMode::Up => {
                        if updated.steps.len() >= MAX_STEPS {
                            return None;
                        }

                        updated.steps.push(MacroStep::KeyUp(key));
                    }
                }

                self.selected_step = updated.steps.len().checked_sub(1);
                Some(replace_macro(index, updated))
            }

            Asked::AddClick(button) => {
                desk.leave_the_leaf();

                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;
                let mut updated = entry.clone();

                if updated.steps.len() + 2 <= MAX_STEPS {
                    updated.steps.push(MacroStep::ButtonDown(button));
                    updated.steps.push(MacroStep::ButtonUp(button));
                } else if updated.steps.len() < MAX_STEPS {
                    updated.steps.push(MacroStep::ButtonDown(button));
                } else {
                    return None;
                }

                self.selected_step = updated.steps.len().checked_sub(1);
                Some(replace_macro(index, updated))
            }

            Asked::AddWait => {
                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;

                if entry.steps.len() >= MAX_STEPS {
                    return None;
                }

                let mut updated = entry.clone();

                updated.steps.push(MacroStep::Wait(50));
                self.selected_step = updated.steps.len().checked_sub(1);
                Some(replace_macro(index, updated))
            }

            Asked::AddStep(step) => {
                desk.leave_the_leaf();

                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;

                if entry.steps.len() >= MAX_STEPS {
                    return None;
                }

                let step = clamp_step(step)?;
                let mut updated = entry.clone();

                updated.steps.push(step);
                self.selected_step = updated.steps.len().checked_sub(1);
                Some(replace_macro(index, updated))
            }

            Asked::ChangeStep(step_index, step) => {
                let step = clamp_step(step)?;
                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;

                if entry.steps.get(step_index) == Some(&step) {
                    return None;
                }

                if !matches!(step, MacroStep::Wait(_)) {
                    desk.leave_the_leaf();
                }

                let mut updated = entry.clone();

                if let Some(slot) = updated.steps.get_mut(step_index) {
                    *slot = step;
                }

                self.selected_step = Some(step_index);
                Some(replace_macro(index, updated))
            }

            Asked::MoveStep(from, to) => self.move_step(from, to, settings),

            Asked::ShuffleStep(from, shuffle) => match shuffle {
                Shuffle::To(to) => self.move_step(from, to, settings),
                _ => None,
            },

            Asked::RemoveStep(step_index) => {
                let index = self.open_index()?;
                let entry = settings.macros.get(index)?;

                if step_index >= entry.steps.len() {
                    return None;
                }

                let mut updated = entry.clone();

                updated.steps.remove(step_index);
                self.selected_step = if updated.steps.is_empty() {
                    None
                } else {
                    Some(step_index.min(updated.steps.len() - 1))
                };
                Some(replace_macro(index, updated))
            }

            Asked::Pads(pads) => {
                self.pads = pads;

                if self.is_listening_trigger {
                    self.open_all_pads(&desk.post());
                }

                None
            }

            Asked::PadOpened(generation, opened) => {
                if generation == self.pad_generation
                    && self.is_listening_trigger
                    && let Some(live) = opened.take()
                {
                    self.pad_lives.push(Arc::new(live));
                }

                None
            }

            Asked::PadState(generation, state) => {
                if generation != self.pad_generation || !self.is_listening_trigger {
                    return None;
                }

                let newly_pressed = state
                    .raw_buttons
                    .iter()
                    .copied()
                    .find(|button| !self.pad_previous.contains(button));

                self.pad_previous = state.raw_buttons.clone();

                if let Some(button) = newly_pressed {
                    let (_, change) =
                        self.apply_trigger(Some(MacroTrigger::Gamepad(button)), settings);

                    return change;
                }

                None
            }
        }
    }

    fn move_step(&mut self, from: usize, to: usize, settings: &Settings) -> Option<Change> {
        let index = self.open_index()?;
        let entry = settings.macros.get(index)?;

        if from >= entry.steps.len() || to >= entry.steps.len() || from == to {
            return None;
        }

        let mut updated = entry.clone();

        let moved = updated.steps.remove(from);

        updated.steps.insert(to, moved);
        self.selected_step = Some(to);
        Some(replace_macro(index, updated))
    }

    fn open_editor(&mut self, id: Id, entry: &Macro) {
        self.stop_active_recording();
        self.stop_pad_listening();
        self.open = Some(id);
        self.draft_name = entry.name.clone();
        self.draft_dirty = false;
        self.selected_step = None;
        self.editing_step = None;
        self.is_listening_trigger = false;
        self.trigger_warning = None;
        self.record_notice = None;
        self.omitted_notice = false;
    }

    fn close_editor(&mut self) {
        self.stop_active_recording();
        self.stop_pad_listening();
        self.open = None;
        self.draft_name.clear();
        self.draft_dirty = false;
        self.selected_step = None;
        self.editing_step = None;
        self.is_listening_trigger = false;
        self.trigger_warning = None;
        self.record_notice = None;
        self.omitted_notice = false;
    }

    fn begin_recording(&mut self, mode: RecordMode, settings: &Settings, desk: &mut Desk<Message>) {
        self.stop_active_recording();
        self.record_notice = None;
        self.omitted_notice = false;
        self.is_listening_trigger = false;
        self.stop_pad_listening();

        let Some(door) = self.door.clone() else {
            self.record_notice = Some(RecordNotice::Unavailable(String::new()));
            return;
        };

        let existing = self
            .open_macro(settings)
            .map(|entry| entry.steps.as_slice())
            .unwrap_or_default();

        self.record_generation += 1;

        let generation = self.record_generation;

        match door.record(generation, desk.post()) {
            Ok(stopper) => {
                self.recording = Some(RecordingSession::start(generation, stopper, existing, mode));
            }

            Err(error) => {
                self.record_notice = Some(RecordNotice::Unavailable(error));
            }
        }
    }

    fn finish_recording(
        &mut self,
        session: RecordingSession,
        reason: RecordEndReason,
        settings: &Settings,
    ) -> Option<Change> {
        let had_omitted = session.had_omitted;
        let stop_chords = settings.keys.of(Does::StopMacros);
        let new_steps = session.finish(reason, &stop_chords);

        self.omitted_notice = had_omitted;
        self.record_notice = match reason {
            RecordEndReason::Stopped => None,
            RecordEndReason::LeftWindow => Some(RecordNotice::LeftWindow),
            RecordEndReason::Limit => Some(RecordNotice::Limit),
            RecordEndReason::Refused => Some(RecordNotice::Refused),
        };

        if reason == RecordEndReason::Refused {
            return None;
        }

        let index = self.open_index()?;
        let entry = settings.macros.get(index)?;

        if entry.steps == new_steps {
            return None;
        }

        let mut updated = entry.clone();

        updated.steps = new_steps;
        self.selected_step = updated.steps.len().checked_sub(1);
        Some(replace_macro(index, updated))
    }

    fn stop_active_recording(&mut self) {
        if let Some(session) = self.recording.take() {
            session.stopper.stop();
        }

        self.stop_rect.set(None);
        self.is_pointer_over_stop = false;
    }

    fn ensure_pad_listening(&mut self, post: &Post<Message>) {
        if self.pad_watcher.is_none()
            && let Some(door) = self.door.clone()
        {
            let watch_post = post.clone();

            self.pad_watcher = door.pads.watch(move |pads| {
                watch_post.send(message(Asked::Pads(pads)));
            });
        }

        self.open_all_pads(post);
    }

    fn open_all_pads(&mut self, post: &Post<Message>) {
        self.pad_lives.clear();
        self.pad_previous.clear();
        self.pad_generation += 1;

        let Some(door) = self.door.clone() else {
            return;
        };

        let generation = self.pad_generation;

        for pad in &self.pads {
            if !matches!(pad.access, Access::ReadWrite | Access::ReadOnly) {
                continue;
            }

            let pad_info = pad.clone();
            let post = post.clone();
            let door = door.clone();
            let config = vde_config::Gamepad::default();

            thread::spawn(move || {
                let state_post = post.clone();
                let opened =
                    door.pads
                        .open(&pad_info, config, LiveOptions::default(), move |state| {
                            let _ = state_post
                                .send(message(Asked::PadState(generation, Box::new(state))));
                        });

                if let Ok(live) = opened {
                    let _ = post.send(message(Asked::PadOpened(
                        generation,
                        OpenedLivePad::of(live),
                    )));
                }
            });
        }
    }

    fn stop_pad_listening(&mut self) {
        self.pad_generation += 1;
        self.pad_lives.clear();
        self.pad_watcher = None;
        self.pad_previous.clear();
    }
}

pub fn head(app: &SettingsApp) -> Option<Element<Message>> {
    let page = &app.macros;

    if let (Some(id), Some(entry)) = (page.open, page.open_macro(&app.settings)) {
        Some(editor::head(page, id, entry, &app.settings))
    } else {
        Some(list::head(page, app))
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let page = &app.macros;

    if let (Some(id), Some(index)) = (page.open, page.open_index())
        && let Some(entry) = app.settings.macros.get(index)
    {
        editor::fill(sheet, id, index, entry, app);
    } else {
        list::fill(sheet, app);
    }
}

pub fn foot(app: &SettingsApp) -> Option<Element<Message>> {
    let deleted = app.macros.deleted.as_ref()?;

    Some(Element::row(vec![
        Element::text(words::macros_removed(&deleted.name)),
        Element::Spread,
        Element::button(words::macros_undo(), message(Asked::UndoRemove)),
    ]))
}

pub fn leaf(app: &SettingsApp, name: &str) -> Option<Leaf<Message>> {
    leaves::leaf(app, name)
}

pub fn search_words() -> &'static str {
    words::macros_search_words()
}

fn replace_macro(index: usize, entry: Macro) -> Change {
    let entry = entry.sanitized();

    Change::by(move |settings| {
        if let Some(slot) = settings.macros.get_mut(index) {
            *slot = entry.clone();
        }
    })
}

fn truncate_name(text: &str) -> String {
    let trimmed = text.trim();

    if trimmed.len() <= MAX_NAME_LEN {
        return trimmed.to_owned();
    }

    let mut end = MAX_NAME_LEN;

    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }

    trimmed[..end].to_owned()
}

fn clamp_step(step: MacroStep) -> Option<MacroStep> {
    match step {
        MacroStep::Wait(ms) => Some(MacroStep::Wait(ms.clamp(1, MAX_WAIT_MS))),

        MacroStep::Wheel { x, y } => {
            let x = x.clamp(-MAX_WHEEL_NOTCHES, MAX_WHEEL_NOTCHES);
            let y = y.clamp(-MAX_WHEEL_NOTCHES, MAX_WHEEL_NOTCHES);

            (x != 0 || y != 0).then_some(MacroStep::Wheel { x, y })
        }

        other => Some(other),
    }
}

const fn mouse_button_of(button: PointerButton) -> MouseButton {
    match button {
        PointerButton::Left => MouseButton::Left,
        PointerButton::Right => MouseButton::Right,
        PointerButton::Middle => MouseButton::Middle,
        PointerButton::Back => MouseButton::Side,
        PointerButton::Forward => MouseButton::Extra,
    }
}
