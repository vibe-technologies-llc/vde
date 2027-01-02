mod buttons;
mod deeds;
mod draw;
mod said;
#[cfg(test)]
pub mod stage;
mod sticks;
#[cfg(test)]
mod tests;
mod top;

use std::{collections::BTreeSet, sync::Arc, thread, time::Duration};

use vde_config::{GamepadButton, Settings};
use vde_pads::{
    Access, GamepadId, GamepadInfo, LiveOptions, LivePad, MotorGuard, MotorTest, PadState,
    StickCalibrator, StickPoint, TriggerCalibrator, Watcher,
};
use vde_toolkit::{Area, Desk, Element, Post, Tone, in_a_card, widgets::Icon};

pub use self::deeds::Door;
use self::{
    deeds::{ActiveMotor, OpenedPad},
    draw::{KeptPad, KeptStick},
    sticks::edit_gamepad,
};
use crate::{
    Message, large,
    sheet::{Change, Sheet},
    words,
};

const MAX_TRAIL: usize = 120;
const RUMBLE_DURATION: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    #[default]
    Top,
    Sticks,
    Buttons,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StickTab {
    #[default]
    Left,
    Right,
    Triggers,
}

impl StickTab {
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Triggers => 2,
        }
    }

    pub const fn beside(self, step: isize) -> Self {
        let next = (self.index() as isize + step).rem_euclid(3);

        match next {
            0 => Self::Left,
            1 => Self::Right,
            _ => Self::Triggers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationPhase {
    Center,
    Range,
}

#[derive(Clone, Debug)]
pub struct Calibration {
    pub phase: CalibrationPhase,
    pub left_stick: StickCalibrator,
    pub right_stick: StickCalibrator,
    pub left_trigger: TriggerCalibrator,
    pub right_trigger: TriggerCalibrator,
}

impl Calibration {
    fn start(state: &PadState) -> Self {
        let mut cal = Self {
            phase: CalibrationPhase::Center,
            left_stick: StickCalibrator::new(),
            right_stick: StickCalibrator::new(),
            left_trigger: TriggerCalibrator::new(),
            right_trigger: TriggerCalibrator::new(),
        };

        cal.record(state);
        cal
    }

    fn record(&mut self, state: &PadState) {
        match self.phase {
            CalibrationPhase::Center => {
                self.left_stick
                    .record_rest(state.left_stick.raw_x, state.left_stick.raw_y);
                self.right_stick
                    .record_rest(state.right_stick.raw_x, state.right_stick.raw_y);
            }

            CalibrationPhase::Range => {
                self.left_stick
                    .record_range(state.left_stick.raw_x, state.left_stick.raw_y);
                self.right_stick
                    .record_range(state.right_stick.raw_x, state.right_stick.raw_y);
                self.left_trigger.record(state.left_trigger.raw_value);
                self.right_trigger.record(state.right_trigger.raw_value);
            }
        }
    }

    pub fn has_any_range(&self) -> bool {
        self.left_stick.finish().is_some()
            || self.right_stick.finish().is_some()
            || self.left_trigger.finish().is_some()
            || self.right_trigger.finish().is_some()
    }
}

#[derive(Clone, Debug)]
pub enum Asked {
    Pads(Vec<GamepadInfo>),
    Opened(u64, Result<OpenedPad, String>),
    State(u64, Box<PadState>),
    Select(String),
    Open(Depth),
    Back,
    StickTab(StickTab),
    ClearPath,
    StartCalibration,
    AdvanceCalibration,
    SaveCalibration,
    CancelCalibration,
    StartListen(GamepadButton),
    CancelListen,
    ClearListening,
    AssignButton {
        pad_id: String,
        from: GamepadButton,
        to: GamepadButton,
    },
    ResetAllButtons,
    TestRumble,
    StopRumble,
    RumbleStarted(u64, Result<ActiveMotor, String>),
    RumbleEnded(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Chosen {
    id: GamepadId,
    connection: String,
}

impl Chosen {
    fn of(pad: &GamepadInfo) -> Self {
        Self {
            id: pad.id.clone(),
            connection: pad.connection_key.clone(),
        }
    }
}

#[derive(Default)]
pub struct GamepadPage {
    door: Option<Door>,
    is_in_sight: bool,
    watcher: Option<Watcher>,
    pub(crate) pads: Vec<GamepadInfo>,
    selected: Option<Chosen>,
    live_for: Option<String>,
    could_not_open: bool,
    live: Option<Arc<LivePad>>,
    open_generation: u64,
    rumble_generation: u64,
    motor: Option<MotorGuard>,
    is_rumbling: bool,
    pub(crate) state: PadState,
    previous_raw_buttons: BTreeSet<GamepadButton>,
    pub(crate) depth: Depth,
    pub(crate) stick_tab: StickTab,
    pub(crate) left_trail: Vec<StickPoint>,
    pub(crate) right_trail: Vec<StickPoint>,
    pub(crate) calibration: Option<Calibration>,
    pub(crate) listening_button: Option<GamepadButton>,
    pub(crate) kept_pad: KeptPad,
    pub(crate) kept_mini: KeptPad,
    pub(crate) kept_stick: KeptStick,
    #[cfg(test)]
    live_options: Option<LiveOptions>,
}

fn message(asked: Asked) -> Message {
    Message::Gamepad(asked)
}

impl GamepadPage {
    pub fn of_this_computer() -> Self {
        Self::through(Door::of_this_computer())
    }

    pub fn through(door: Door) -> Self {
        Self {
            door: Some(door),
            ..Self::default()
        }
    }

    pub fn leave(&mut self) {
        self.depth = Depth::Top;
        self.listening_button = None;
        self.calibration = None;
        self.release_device();
        self.watcher = None;
    }

    pub fn turn_to(&mut self, is_in_sight: bool, settings: &Settings, post: &Post<Message>) {
        self.is_in_sight = is_in_sight;

        if !is_in_sight {
            self.listening_button = None;
            self.calibration = None;
            self.release_device();
            self.watcher = None;
            return;
        }

        if self.watcher.is_none()
            && let Some(door) = self.door.clone()
        {
            let watch_post = post.clone();

            self.watcher = door.watch(move |pads| {
                watch_post.send(message(Asked::Pads(pads)));
            });
        }

        self.sync_live(settings, post);
    }

    pub fn sync_settings(&self, settings: &Settings) {
        let Some(pad) = self.selected_pad() else {
            return;
        };
        let Some(live) = &self.live else {
            return;
        };

        let pad_settings = settings
            .gamepads
            .get(pad.id.as_str())
            .cloned()
            .unwrap_or_default();

        live.update_settings(pad_settings);
    }

    pub fn depth(&self) -> &'static str {
        match self.depth {
            Depth::Top => "",
            Depth::Sticks => "sticks",
            Depth::Buttons => "buttons",
        }
    }

    pub fn goes_back(&self) -> Option<Message> {
        match self.depth {
            Depth::Top => None,
            Depth::Sticks | Depth::Buttons => Some(message(Asked::Back)),
        }
    }

    pub fn access_of(&self, pad: &GamepadInfo) -> Access {
        if self.could_not_open && self.is_selected(pad) {
            Access::Other
        } else {
            pad.access
        }
    }

    pub const fn is_listening(&self) -> bool {
        self.listening_button.is_some()
    }

    pub const fn is_calibrating(&self) -> bool {
        self.calibration.is_some()
    }

    pub const fn is_on_sticks(&self) -> bool {
        matches!(self.depth, Depth::Sticks)
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.live.is_some()
    }

    pub fn selected_pad(&self) -> Option<&GamepadInfo> {
        let selected = self.selected.as_ref()?;

        self.pads
            .iter()
            .find(|pad| pad.connection_key == selected.connection)
    }

    pub fn is_selected(&self, pad: &GamepadInfo) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selected| selected.connection == pad.connection_key)
    }

    pub fn take(
        &mut self,
        asked: Asked,
        settings: &Settings,
        desk: &mut Desk<Message>,
    ) -> Option<Change> {
        match asked {
            Asked::Pads(pads) => {
                self.pads = pads;

                if self.selected_pad().is_none() {
                    self.selected = self
                        .pads
                        .iter()
                        .find(|pad| {
                            self.selected
                                .as_ref()
                                .is_some_and(|selected| selected.id == pad.id)
                        })
                        .or_else(|| self.pads.first())
                        .map(Chosen::of);
                }

                if self.selected.is_none() {
                    self.depth = Depth::Top;
                    self.listening_button = None;
                    self.calibration = None;
                }

                self.sync_live(settings, &desk.post());
                None
            }

            Asked::Opened(generation, result) => {
                if !self.is_in_sight || generation != self.open_generation {
                    if let Ok(opened) = result {
                        drop(opened.take());
                    }

                    return None;
                }

                match result.map(|opened| opened.take()) {
                    Ok(Some(live)) => {
                        let initial = live.state();

                        self.previous_raw_buttons = initial.raw_buttons.clone();
                        self.state = initial;
                        self.live = Some(live);
                    }

                    Ok(None) => {}

                    Err(error) => {
                        eprintln!("vde-settings: a gamepad could not be opened: {error}");

                        self.live_for = None;
                        self.could_not_open = true;
                    }
                }

                None
            }

            Asked::State(generation, next_state) => {
                if generation != self.open_generation || !self.is_in_sight {
                    return None;
                }

                let next_state = *next_state;

                if next_state.disconnected {
                    self.listening_button = None;
                    self.calibration = None;
                    self.stop_rumble();
                    self.live = None;
                    self.live_for = None;
                    self.state = PadState::default();
                    return None;
                }

                if next_state == self.state {
                    return None;
                }

                let newly_pressed: Vec<GamepadButton> = next_state
                    .raw_buttons
                    .difference(&self.previous_raw_buttons)
                    .copied()
                    .collect();

                self.previous_raw_buttons = next_state.raw_buttons.clone();
                self.push_trail(&next_state);

                if let Some(cal) = &mut self.calibration {
                    cal.record(&next_state);
                }

                self.state = next_state;

                if let Some(from) = self.listening_button
                    && let Some(&to) = newly_pressed.first()
                    && let Some(pad) = self.selected_pad()
                {
                    let pad_id = pad.id.as_str().to_owned();

                    self.listening_button = None;

                    return Some(assign_button_change(pad_id, from, to));
                }

                None
            }

            Asked::Select(connection) => {
                let chosen = self
                    .pads
                    .iter()
                    .find(|pad| pad.connection_key == connection)
                    .map(Chosen::of);

                if chosen.is_some() && chosen != self.selected {
                    self.selected = chosen;
                    self.listening_button = None;
                    self.calibration = None;
                    self.sync_live(settings, &desk.post());
                }

                None
            }

            Asked::Open(depth) => {
                self.depth = depth;
                self.listening_button = None;
                self.calibration = None;
                None
            }

            Asked::Back => {
                self.depth = Depth::Top;
                self.listening_button = None;
                self.calibration = None;
                None
            }

            Asked::StickTab(tab) => {
                self.stick_tab = tab;
                None
            }

            Asked::ClearPath => {
                match self.stick_tab {
                    StickTab::Left => self.left_trail.clear(),
                    StickTab::Right => self.right_trail.clear(),
                    StickTab::Triggers => {}
                }

                None
            }

            Asked::StartCalibration => {
                if self
                    .selected_pad()
                    .is_some_and(|pad| pad.access.is_openable())
                {
                    self.calibration = Some(Calibration::start(&self.state));
                }

                None
            }

            Asked::AdvanceCalibration => {
                if let Some(cal) = &mut self.calibration {
                    cal.phase = CalibrationPhase::Range;
                }

                None
            }

            Asked::CancelCalibration => {
                self.calibration = None;
                None
            }

            Asked::SaveCalibration => {
                let cal = self.calibration.take()?;
                let pad_id = self.selected_pad()?.id.as_str().to_owned();
                let left_stick = cal.left_stick.finish();
                let right_stick = cal.right_stick.finish();
                let left_trigger = cal.left_trigger.finish();
                let right_trigger = cal.right_trigger.finish();

                if left_stick.is_none()
                    && right_stick.is_none()
                    && left_trigger.is_none()
                    && right_trigger.is_none()
                {
                    return None;
                }

                Some(Change::by(move |settings| {
                    edit_gamepad(settings, &pad_id, |pad| {
                        if let Some((rx, ry)) = left_stick {
                            pad.left_stick.range_x = Some(rx);
                            pad.left_stick.range_y = Some(ry);
                        }

                        if let Some((rx, ry)) = right_stick {
                            pad.right_stick.range_x = Some(rx);
                            pad.right_stick.range_y = Some(ry);
                        }

                        if let Some(range) = left_trigger {
                            pad.left_trigger.range = Some(range);
                        }

                        if let Some(range) = right_trigger {
                            pad.right_trigger.range = Some(range);
                        }
                    });
                }))
            }

            Asked::StartListen(button) => {
                self.listening_button = Some(button);
                None
            }

            Asked::CancelListen => {
                self.listening_button = None;
                None
            }

            Asked::ClearListening => {
                let from = self.listening_button.take()?;
                let pad_id = self.selected_pad()?.id.as_str().to_owned();

                Some(Change::by(move |settings| {
                    edit_gamepad(settings, &pad_id, |pad| {
                        pad.buttons.remove(&from);
                    });
                }))
            }

            Asked::AssignButton { pad_id, from, to } => {
                self.listening_button = None;
                Some(assign_button_change(pad_id, from, to))
            }

            Asked::ResetAllButtons => {
                self.listening_button = None;

                let pad_id = self.selected_pad()?.id.as_str().to_owned();

                Some(Change::by(move |settings| {
                    edit_gamepad(settings, &pad_id, |pad| {
                        pad.buttons.clear();
                    });
                }))
            }

            Asked::TestRumble => {
                self.start_rumble(&desk.post());
                None
            }

            Asked::StopRumble => {
                self.stop_rumble();
                None
            }

            Asked::RumbleStarted(generation, result) => {
                if !self.is_in_sight || generation != self.rumble_generation {
                    if let Ok(motor) = result {
                        drop(motor.take());
                    }

                    return None;
                }

                match result {
                    Ok(motor) => {
                        self.motor = motor.take();
                        self.is_rumbling = self.motor.is_some();

                        if self.is_rumbling {
                            let post = desk.post();

                            thread::spawn(move || {
                                thread::sleep(RUMBLE_DURATION);
                                post.send(message(Asked::RumbleEnded(generation)));
                            });
                        }
                    }

                    Err(_) => {
                        self.is_rumbling = false;
                        desk.say(words::gamepad_rumble_failed());
                    }
                }

                None
            }

            Asked::RumbleEnded(generation) => {
                if generation == self.rumble_generation {
                    self.stop_rumble();
                }

                None
            }
        }
    }

    fn sync_live(&mut self, settings: &Settings, post: &Post<Message>) {
        if !self.is_in_sight {
            self.release_device();
            return;
        }

        let Some(pad) = self.selected_pad().cloned() else {
            self.release_device();
            return;
        };

        if !pad.access.is_openable() {
            self.release_device();
            return;
        }

        if self.live_for.as_ref() == Some(&pad.connection_key) {
            if let Some(live) = &self.live {
                live.update_battery(pad.battery);
            }

            return;
        }

        self.release_device();

        let Some(door) = self.door.clone() else {
            return;
        };

        self.open_generation += 1;

        let generation = self.open_generation;
        let pad_settings = settings
            .gamepads
            .get(pad.id.as_str())
            .cloned()
            .unwrap_or_default();
        let options = self.live_options();
        let state_post = post.clone();
        let open_post = post.clone();

        self.live_for = Some(pad.connection_key.clone());

        thread::spawn(move || {
            let opened = door.open(&pad, pad_settings, options, move |state| {
                state_post.send(message(Asked::State(generation, Box::new(state))));
            });
            let result = opened
                .map(|live| OpenedPad::of(Arc::new(live)))
                .map_err(|error| error.to_string());

            open_post.send(message(Asked::Opened(generation, result)));
        });
    }

    fn live_options(&self) -> LiveOptions {
        #[cfg(test)]
        if let Some(options) = &self.live_options {
            return options.clone();
        }

        LiveOptions::default()
    }

    fn release_device(&mut self) {
        self.open_generation += 1;
        self.stop_rumble();
        self.live = None;
        self.live_for = None;
        self.could_not_open = false;
        self.state = PadState::default();
        self.previous_raw_buttons.clear();
        self.left_trail.clear();
        self.right_trail.clear();
    }

    fn start_rumble(&mut self, post: &Post<Message>) {
        let Some(live) = self.live.clone() else {
            return;
        };

        self.stop_rumble();
        self.rumble_generation += 1;
        self.is_rumbling = true;

        let generation = self.rumble_generation;
        let post = post.clone();

        thread::spawn(move || {
            let result = live
                .test_motors(MotorTest::rumble(0.7, 0.4, RUMBLE_DURATION))
                .map(ActiveMotor::of)
                .map_err(|error| error.to_string());

            post.send(message(Asked::RumbleStarted(generation, result)));
        });
    }

    fn stop_rumble(&mut self) {
        self.rumble_generation += 1;
        self.is_rumbling = false;

        if let Some(guard) = self.motor.take() {
            guard.stop();
        }
    }

    fn push_trail(&mut self, state: &PadState) {
        let push = |trail: &mut Vec<StickPoint>, point: StickPoint| {
            let moved = trail
                .last()
                .is_none_or(|prev| (prev.x - point.x).hypot(prev.y - point.y) > 0.015);

            if moved && point.x.hypot(point.y) > 0.02 {
                if trail.len() >= MAX_TRAIL {
                    trail.remove(0);
                }

                trail.push(point);
            }
        };

        push(&mut self.left_trail, state.left_stick.calibrated);
        push(&mut self.right_trail, state.right_stick.calibrated);
    }
}

fn assign_button_change(pad_id: String, from: GamepadButton, to: GamepadButton) -> Change {
    Change::by(move |settings| {
        edit_gamepad(settings, &pad_id, |pad| {
            if from == to {
                pad.buttons.remove(&from);
            } else {
                pad.buttons.insert(from, to);
            }
        });
    })
}

pub fn fill(sheet: &mut Sheet, page: &GamepadPage, settings: &Settings, is_narrow: bool) {
    let pad_settings = page
        .selected_pad()
        .and_then(|pad| settings.gamepads.get(pad.id.as_str()))
        .cloned()
        .unwrap_or_default();

    match (page.depth, page.selected_pad()) {
        (Depth::Sticks, Some(pad)) => sticks::fill(sheet, page, pad, &pad_settings, is_narrow),
        (Depth::Buttons, Some(pad)) => buttons::fill(sheet, page, pad, &pad_settings, is_narrow),
        _ => top::fill(sheet, page, &pad_settings, is_narrow),
    }
}

pub fn head(page: &GamepadPage, settings: &Settings) -> Option<Element<Message>> {
    match page.depth {
        Depth::Top => {
            let title =
                large(vde_config::Page::Gamepad.name()).spoken(vde_config::Page::Gamepad.name());
            let subtitle = match page.pads.as_slice() {
                [] => Some(vde_config::Page::Gamepad.about().to_owned()),
                [only] => Some(said::pad_subtitle(
                    only,
                    page.state.battery.or(only.battery),
                )),
                _ => None,
            };
            let left = match subtitle {
                Some(subtitle) => Element::stacked(vec![
                    title,
                    Element::gap(4.0),
                    Element::prose(subtitle, Tone::Faint),
                ]),
                None => title,
            };
            let rumble = page
                .selected_pad()
                .filter(|pad| pad.has_rumble() && pad.access.is_writable())
                .map(|_| {
                    let (text, asked) = if page.is_rumbling {
                        (words::gamepad_stop_rumble(), Asked::StopRumble)
                    } else {
                        (words::gamepad_test_rumble(), Asked::TestRumble)
                    };

                    in_a_card::button(
                        "test rumble",
                        text,
                        (
                            if page.is_rumbling {
                                Tone::Accent
                            } else {
                                Tone::Plain
                            },
                            Some(Icon::Loud),
                        ),
                        page.live.is_some().then(|| message(asked)),
                    )
                });

            let parts = std::iter::once(Area::of("gamepad head", left).into())
                .chain(rumble)
                .collect();

            Some(Element::apart(12, parts))
        }

        Depth::Sticks => {
            let calibrate = page
                .selected_pad()
                .filter(|pad| pad.access.is_openable())
                .map(|_| {
                    in_a_card::button(
                        "calibrate range",
                        words::gamepad_calibrate_range(),
                        (Tone::Plain, Some(Icon::Crosshair)),
                        page.calibration
                            .is_none()
                            .then(|| message(Asked::StartCalibration)),
                    )
                });

            Some(in_a_card::back_head(
                message(Asked::Back),
                words::gamepad_back(),
                words::gamepad_sticks_and_triggers(),
                calibrate,
            ))
        }

        Depth::Buttons => {
            let has_remaps = page
                .selected_pad()
                .and_then(|pad| settings.gamepads.get(pad.id.as_str()))
                .is_some_and(|pad| !pad.buttons.is_empty());

            let reset = in_a_card::button(
                "reset all buttons",
                words::gamepad_reset_all(),
                (Tone::Plain, Some(Icon::TurnBack)),
                has_remaps.then(|| message(Asked::ResetAllButtons)),
            );

            Some(in_a_card::back_head(
                message(Asked::Back),
                words::gamepad_back(),
                words::gamepad_button_mapping(),
                Some(reset),
            ))
        }
    }
}
