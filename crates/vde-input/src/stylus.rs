use std::{f64::consts::PI, time::Duration};

use evdev::{
    AbsoluteAxisCode, EventSummary, KeyCode, MiscCode, RelativeAxisCode, SynchronizationCode,
};

use crate::{Input, device::Axis, tablet::TabletId};

const WHOLE: f64 = 65535.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Pen,
    Eraser,
    Brush,
    Pencil,
    Airbrush,
    Finger,
    Mouse,
    Lens,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    pub pressure: bool,
    pub distance: bool,
    pub tilt: bool,
    pub rotation: bool,
    pub slider: bool,
    pub wheel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub kind: ToolKind,
    pub serial: u32,
    pub hardware_id: u32,
    pub can: Abilities,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons(u16);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub tablet: TabletId,
    pub tool: Tool,
    pub at: Duration,
    pub is_near: bool,
    pub is_down: bool,
    pub across: f64,
    pub down: f64,
    pub pressure: u16,
    pub distance: u16,
    pub tilt: (f64, f64),
    pub rotation: Option<f64>,
    pub slider: i32,
    pub turned: i32,
    pub buttons: Buttons,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenManner {
    pub counts_from: f64,
    pub bend: f64,
    pub sends: [Option<u16>; 3],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Told {
    pub code: AbsoluteAxisCode,
    pub axis: Axis,
    pub resolution: i32,
}

#[derive(Clone, Copy, Debug)]
struct Tilt {
    axis: Axis,
    per_radian: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct Stylus {
    tablet: TabletId,
    across: Option<Axis>,
    down: Option<Axis>,
    pressure: Option<Axis>,
    distance: Option<Axis>,
    tilts: (Option<Tilt>, Option<Tilt>),
    rotation: Option<Axis>,
    slider: Option<Axis>,
    has_a_wheel: bool,
    coming: Option<ToolKind>,
    near: Option<Tool>,
    serial: u32,
    hardware_id: u32,
    manner: PenManner,
    touches: bool,
    is_down: bool,
    has_rotated: bool,
    turned: i32,
    buttons: Buttons,
}

impl PenManner {
    pub const BUTTONS: [u16; 3] = [0x14b, 0x14c, 0x149];

    fn counts(&self, share: f64, is_down: bool) -> bool {
        const KEEPS_COUNTING: f64 = 0.8;

        let needed = if is_down {
            self.counts_from * KEEPS_COUNTING
        } else {
            self.counts_from
        };

        share >= needed
    }

    fn felt(&self, share: f64) -> f64 {
        ((share - self.counts_from) / (1.0 - self.counts_from))
            .clamp(0.0, 1.0)
            .powf(self.bend)
    }

    fn sent(&self, held: Buttons) -> Buttons {
        if held.is_empty() {
            return held;
        }

        let others = Self::BUTTONS
            .into_iter()
            .fold(held, |left, code| left.with(code, false));

        Self::BUTTONS
            .into_iter()
            .zip(self.sends)
            .filter(|(code, _)| held.holds(*code))
            .filter_map(|(_, sent)| sent)
            .fold(others, |all, code| all.with(code, true))
    }
}

impl Default for PenManner {
    fn default() -> Self {
        Self {
            counts_from: 0.0,
            bend: 1.0,
            sends: Self::BUTTONS.map(Some),
        }
    }
}

impl ToolKind {
    const fn of(key: KeyCode) -> Option<Self> {
        Some(match key {
            KeyCode::BTN_TOOL_PEN => Self::Pen,
            KeyCode::BTN_TOOL_RUBBER => Self::Eraser,
            KeyCode::BTN_TOOL_BRUSH => Self::Brush,
            KeyCode::BTN_TOOL_PENCIL => Self::Pencil,
            KeyCode::BTN_TOOL_AIRBRUSH => Self::Airbrush,
            KeyCode::BTN_TOOL_FINGER => Self::Finger,
            KeyCode::BTN_TOOL_MOUSE => Self::Mouse,
            KeyCode::BTN_TOOL_LENS => Self::Lens,
            _ => return None,
        })
    }

    pub const fn draws(self) -> bool {
        !matches!(self, Self::Mouse | Self::Lens)
    }
}

impl Buttons {
    const CODES: [u16; 11] = [
        0x110, 0x111, 0x112, 0x113, 0x114, 0x115, 0x116, 0x117, 0x149, 0x14b, 0x14c,
    ];

    pub fn with(self, code: u16, is_pressed: bool) -> Self {
        let Some(place) = Self::CODES.iter().position(|known| *known == code) else {
            return self;
        };

        if is_pressed {
            Self(self.0 | 1 << place)
        } else {
            Self(self.0 & !(1 << place))
        }
    }

    pub fn holds(self, code: u16) -> bool {
        self.codes().any(|held| held == code)
    }

    pub fn codes(self) -> impl Iterator<Item = u16> {
        Self::CODES
            .into_iter()
            .enumerate()
            .filter(move |(place, _)| self.0 & (1 << place) != 0)
            .map(|(_, code)| code)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl Tilt {
    fn degrees(self) -> f64 {
        const HALF_OF_THE_USUAL_RANGE: f64 = 64.0;

        let Axis { least, most, at } = self.axis;

        if self.per_radian > 0 && least < 0 && most > 0 {
            f64::from(at) * 180.0 / PI / f64::from(self.per_radian)
        } else {
            (self.axis.share() * 2.0 - 1.0) * HALF_OF_THE_USUAL_RANGE
        }
    }
}

impl Stylus {
    pub fn of(tablet: TabletId, has_a_wheel: bool, told: &[Told]) -> Self {
        let found = |wanted| told.iter().find(|told| told.code == wanted);
        let axis = |wanted| found(wanted).map(|told| told.axis);
        let tilt = |wanted| {
            found(wanted).map(|told| Tilt {
                axis: told.axis,
                per_radian: told.resolution,
            })
        };

        Self {
            tablet,
            across: axis(AbsoluteAxisCode::ABS_X),
            down: axis(AbsoluteAxisCode::ABS_Y),
            pressure: axis(AbsoluteAxisCode::ABS_PRESSURE),
            distance: axis(AbsoluteAxisCode::ABS_DISTANCE),
            tilts: (
                tilt(AbsoluteAxisCode::ABS_TILT_X),
                tilt(AbsoluteAxisCode::ABS_TILT_Y),
            ),
            rotation: axis(AbsoluteAxisCode::ABS_Z),
            slider: axis(AbsoluteAxisCode::ABS_WHEEL),
            has_a_wheel,
            coming: None,
            near: None,
            serial: 0,
            hardware_id: axis(AbsoluteAxisCode::ABS_MISC).map_or(0, |axis| axis.at.cast_unsigned()),
            manner: PenManner::default(),
            touches: false,
            is_down: false,
            has_rotated: false,
            turned: 0,
            buttons: Buttons::default(),
        }
    }

    pub const fn is_held_by(&mut self, manner: PenManner) {
        self.manner = manner;
    }

    pub fn holds(&mut self, key: KeyCode) {
        self.pressed(key, true);
    }

    pub fn heard(&mut self, event: EventSummary, at: Duration, inputs: &mut Vec<Input>) {
        match event {
            EventSummary::Key(_, key, value) => self.pressed(key, value != 0),
            EventSummary::AbsoluteAxis(_, code, value) => self.moved(code, value),

            EventSummary::Misc(_, MiscCode::MSC_SERIAL, value) => {
                self.serial = value.cast_unsigned();
            }

            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_WHEEL, value) => {
                self.turned -= value;
            }

            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                self.finish(at, inputs);
            }

            _ => {}
        }
    }

    fn pressed(&mut self, key: KeyCode, is_pressed: bool) {
        if let Some(kind) = ToolKind::of(key) {
            if is_pressed {
                self.coming = Some(kind);
            } else if self.coming == Some(kind) {
                self.coming = None;
            }
        } else if key == KeyCode::BTN_TOUCH {
            self.touches = is_pressed;
        } else {
            self.buttons = self.buttons.with(key.0, is_pressed);
        }
    }

    fn moved(&mut self, code: AbsoluteAxisCode, value: i32) {
        let axis = match code {
            AbsoluteAxisCode::ABS_X => self.across.as_mut(),
            AbsoluteAxisCode::ABS_Y => self.down.as_mut(),
            AbsoluteAxisCode::ABS_PRESSURE => self.pressure.as_mut(),
            AbsoluteAxisCode::ABS_DISTANCE => self.distance.as_mut(),
            AbsoluteAxisCode::ABS_TILT_X => self.tilts.0.as_mut().map(|tilt| &mut tilt.axis),
            AbsoluteAxisCode::ABS_TILT_Y => self.tilts.1.as_mut().map(|tilt| &mut tilt.axis),
            AbsoluteAxisCode::ABS_WHEEL => self.slider.as_mut(),

            AbsoluteAxisCode::ABS_Z => {
                self.has_rotated = true;
                self.rotation.as_mut()
            }

            AbsoluteAxisCode::ABS_MISC => {
                self.hardware_id = value.cast_unsigned();
                None
            }

            _ => None,
        };

        if let Some(axis) = axis {
            axis.at = value;
        }
    }

    fn finish(&mut self, at: Duration, inputs: &mut Vec<Input>) {
        let turned = std::mem::take(&mut self.turned);

        if let Some(gone) = self.near.filter(|tool| Some(tool.kind) != self.coming) {
            self.near = None;
            self.has_rotated = false;
            inputs.push(Input::Pen(self.leaving(gone, at)));

            if self.coming.is_none() {
                self.serial = 0;
            }
        }

        let Some(kind) = self.coming else {
            self.is_down = false;
            return;
        };
        let tool = self.near.unwrap_or_else(|| Tool {
            kind,
            serial: self.serial,
            hardware_id: self.hardware_id,
            can: self.abilities(kind),
        });

        let pressed = self.pressure.filter(|_| tool.can.pressure);

        self.is_down = self.touches
            && pressed.is_none_or(|axis| self.manner.counts(axis.share(), self.is_down));
        self.near = Some(tool);
        inputs.push(Input::Pen(self.told(tool, at, turned)));
    }

    fn abilities(&self, kind: ToolKind) -> Abilities {
        let draws = kind.draws();

        Abilities {
            pressure: draws && self.pressure.is_some(),
            distance: self.distance.is_some(),
            tilt: draws && self.tilts.0.is_some() && self.tilts.1.is_some(),
            rotation: draws && self.rotation.is_some(),
            slider: kind == ToolKind::Airbrush && self.slider.is_some(),
            wheel: !draws && self.has_a_wheel,
        }
    }

    fn told(&self, tool: Tool, at: Duration, turned: i32) -> Pen {
        let share = |axis: Option<Axis>| axis.map_or(0.0, Axis::share);
        let whole = |share: f64| (share * WHOLE).round() as u16;
        let degrees = |tilt: Option<Tilt>| tilt.map_or(0.0, Tilt::degrees);
        let rotation = self
            .rotation
            .filter(|_| tool.can.rotation && self.has_rotated)
            .map(|Axis { least, most, at }| {
                let range = f64::from(most) - f64::from(least) + 1.0;
                let turn = (f64::from(at) - f64::from(least)) / range.max(1.0);

                (turn * 360.0 + 90.0).rem_euclid(360.0)
            });

        Pen {
            tablet: self.tablet,
            tool,
            at,
            is_near: true,
            is_down: self.is_down,
            across: share(self.across),
            down: share(self.down),
            pressure: self
                .pressure
                .filter(|_| tool.can.pressure)
                .map_or(0, |axis| whole(self.manner.felt(axis.share()))),
            distance: self
                .distance
                .filter(|_| tool.can.distance)
                .map_or(0, |axis| whole(axis.share())),
            tilt: if tool.can.tilt {
                (degrees(self.tilts.0), degrees(self.tilts.1))
            } else {
                (0.0, 0.0)
            },
            rotation,
            slider: self.slider.filter(|_| tool.can.slider).map_or(0, |axis| {
                ((axis.share() * 2.0 - 1.0) * WHOLE).round() as i32
            }),
            turned: if tool.can.wheel { turned } else { 0 },
            buttons: self.manner.sent(self.buttons),
        }
    }

    fn leaving(&self, tool: Tool, at: Duration) -> Pen {
        Pen {
            is_near: false,
            is_down: false,
            pressure: 0,
            buttons: Buttons::default(),
            ..self.told(tool, at, 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use evdev::{AbsoluteAxisCode, EventType, InputEvent, KeyCode};

    use super::{Abilities, Pen, PenManner, Stylus, Told, ToolKind};
    use crate::{Input, device::Axis, tablet::TabletId};

    const KEY: u16 = EventType::KEY.0;
    const REL: u16 = EventType::RELATIVE.0;
    const ABS: u16 = EventType::ABSOLUTE.0;
    const MSC: u16 = EventType::MISC.0;
    const DONE: (u16, u16, i32) = (0, 0, 0);
    const PEN: u16 = 0x140;
    const RUBBER: u16 = 0x141;
    const AIRBRUSH: u16 = 0x144;
    const MOUSE: u16 = 0x146;
    const TOUCH: u16 = 0x14a;
    const STYLUS: u16 = 0x14b;
    const SERIAL: u16 = 0;
    const X: u16 = 0x00;
    const Y: u16 = 0x01;
    const Z: u16 = 0x02;
    const WHEEL: u16 = 0x08;
    const PRESSURE: u16 = 0x18;
    const DISTANCE: u16 = 0x19;
    const TILT_X: u16 = 0x1a;
    const TILT_Y: u16 = 0x1b;
    const MISC: u16 = 0x28;

    fn told(code: AbsoluteAxisCode, least: i32, most: i32, resolution: i32) -> Told {
        Told {
            code,
            axis: Axis { least, most, at: 0 },
            resolution,
        }
    }

    fn tablet() -> Stylus {
        Stylus::of(
            TabletId(7),
            true,
            &[
                told(AbsoluteAxisCode::ABS_X, 0, 1000, 100),
                told(AbsoluteAxisCode::ABS_Y, 0, 500, 100),
                told(AbsoluteAxisCode::ABS_PRESSURE, 0, 8191, 0),
                told(AbsoluteAxisCode::ABS_DISTANCE, 0, 63, 0),
                told(AbsoluteAxisCode::ABS_TILT_X, -64, 63, 57),
                told(AbsoluteAxisCode::ABS_TILT_Y, -64, 63, 57),
                told(AbsoluteAxisCode::ABS_Z, -900, 899, 0),
                told(AbsoluteAxisCode::ABS_WHEEL, 0, 1023, 0),
                told(AbsoluteAxisCode::ABS_MISC, 0, 0, 0),
            ],
        )
    }

    fn read(stylus: &mut Stylus, events: &[(u16, u16, i32)]) -> Vec<Pen> {
        let mut inputs = Vec::new();

        for (kind, code, value) in events {
            stylus.heard(
                InputEvent::new(*kind, *code, *value).destructure(),
                Duration::from_millis(5),
                &mut inputs,
            );
        }

        inputs
            .into_iter()
            .map(|input| match input {
                Input::Pen(pen) => pen,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_pen_that_comes_near_says_which_it_is_and_where_and_how_it_is_held() {
        let mut stylus = tablet();

        let pens = read(
            &mut stylus,
            &[
                (KEY, PEN, 1),
                (ABS, X, 250),
                (ABS, Y, 250),
                (ABS, DISTANCE, 63),
                (ABS, TILT_X, 57),
                (ABS, TILT_Y, -57),
                (ABS, MISC, 0x802),
                (MSC, SERIAL, 0x1234),
                DONE,
            ],
        );
        let [pen] = pens[..] else {
            panic!("{pens:?}");
        };

        assert_eq!(pen.tablet, TabletId(7));
        assert_eq!(pen.at, Duration::from_millis(5));
        assert!(pen.is_near && !pen.is_down);
        assert_eq!(
            (pen.tool.kind, pen.tool.serial, pen.tool.hardware_id),
            (ToolKind::Pen, 0x1234, 0x802)
        );
        assert_eq!(
            pen.tool.can,
            Abilities {
                pressure: true,
                distance: true,
                tilt: true,
                rotation: true,
                slider: false,
                wheel: false,
            }
        );
        assert_eq!((pen.across, pen.down), (0.25, 0.5));
        assert_eq!((pen.pressure, pen.distance), (0, 65535));
        assert!((pen.tilt.0 - 57.0 * 180.0 / std::f64::consts::PI / 57.0).abs() < 1e-9);
        assert!((pen.tilt.0 + pen.tilt.1).abs() < 1e-9);
        assert_eq!(pen.rotation, None);
    }

    #[test]
    fn every_report_of_the_pen_is_passed_on_with_what_it_holds() {
        let mut stylus = tablet();

        read(&mut stylus, &[(KEY, PEN, 1), DONE]);

        let pens = read(
            &mut stylus,
            &[
                (KEY, TOUCH, 1),
                (ABS, PRESSURE, 8191),
                DONE,
                (ABS, PRESSURE, 100),
                DONE,
                DONE,
                (KEY, STYLUS, 1),
                DONE,
                (KEY, TOUCH, 0),
                (KEY, STYLUS, 0),
                (ABS, PRESSURE, 0),
                DONE,
            ],
        );
        let told: Vec<(bool, u16, Vec<u16>)> = pens
            .iter()
            .map(|pen| (pen.is_down, pen.pressure, pen.buttons.codes().collect()))
            .collect();

        assert_eq!(
            told,
            [
                (true, 65535, vec![]),
                (true, 800, vec![]),
                (true, 800, vec![]),
                (true, 800, vec![STYLUS]),
                (false, 0, vec![]),
            ]
        );
    }

    fn pressed_by(manner: PenManner, pressures: &[i32]) -> Vec<(bool, u16)> {
        let mut stylus = tablet();

        stylus.is_held_by(manner);
        read(&mut stylus, &[(KEY, PEN, 1), (KEY, TOUCH, 1), DONE]);

        pressures
            .iter()
            .flat_map(|pressure| read(&mut stylus, &[(ABS, PRESSURE, *pressure), DONE]))
            .map(|pen| (pen.is_down, pen.pressure))
            .collect()
    }

    #[test]
    fn a_pen_counts_only_once_it_is_pressed_hard_enough_and_then_does_not_flicker() {
        let hard = PenManner {
            counts_from: 0.5,
            ..PenManner::default()
        };

        assert_eq!(
            pressed_by(hard, &[2000, 4096, 3500, 3200, 3500, 8191]),
            [
                (false, 0),
                (true, 8),
                (true, 0),
                (false, 0),
                (false, 0),
                (true, 65535)
            ]
        );
    }

    #[test]
    fn pressure_grows_sooner_with_a_soft_tip_and_later_with_a_firm_one() {
        let felt = |bend| {
            pressed_by(
                PenManner {
                    bend,
                    ..PenManner::default()
                },
                &[0, 2048, 8191],
            )
            .into_iter()
            .map(|(_, pressure)| pressure)
            .collect::<Vec<_>>()
        };

        assert_eq!(felt(1.0), [0, 16386, 65535]);
        assert_eq!(felt(0.5), [0, 32770, 65535]);
        assert_eq!(felt(2.0), [0, 4097, 65535]);
    }

    #[test]
    fn a_button_of_the_pen_sends_what_it_was_given_or_nothing() {
        let mut stylus = tablet();

        stylus.is_held_by(PenManner {
            sends: [Some(0x113), None, Some(0x149)],
            ..PenManner::default()
        });

        let pens = read(
            &mut stylus,
            &[
                (KEY, PEN, 1),
                (KEY, STYLUS, 1),
                (KEY, 0x14c, 1),
                (KEY, 0x110, 1),
                DONE,
                (KEY, STYLUS, 0),
                DONE,
            ],
        );
        let sent: Vec<Vec<u16>> = pens
            .iter()
            .map(|pen| pen.buttons.codes().collect())
            .collect();

        assert_eq!(sent, [vec![0x110, 0x113], vec![0x110]]);
    }

    #[test]
    fn a_pen_that_goes_is_said_to_be_gone_once_and_nothing_is_heard_of_it_after() {
        let mut stylus = tablet();

        read(
            &mut stylus,
            &[(KEY, PEN, 1), (KEY, TOUCH, 1), (KEY, STYLUS, 1), DONE],
        );

        let pens = read(
            &mut stylus,
            &[(KEY, PEN, 0), DONE, (ABS, X, 10), DONE, DONE],
        );
        let [gone] = pens[..] else {
            panic!("{pens:?}");
        };

        assert!(!gone.is_near && !gone.is_down);
        assert!(gone.buttons.is_empty());
    }

    #[test]
    fn a_pen_turned_round_to_rub_out_leaves_as_the_eraser_comes() {
        let mut stylus = tablet();

        read(&mut stylus, &[(KEY, PEN, 1), (MSC, SERIAL, 9), DONE]);

        let pens = read(
            &mut stylus,
            &[(KEY, PEN, 0), (KEY, RUBBER, 1), (MSC, SERIAL, 9), DONE],
        );
        let told: Vec<(ToolKind, u32, bool)> = pens
            .iter()
            .map(|pen| (pen.tool.kind, pen.tool.serial, pen.is_near))
            .collect();

        assert_eq!(
            told,
            [(ToolKind::Pen, 9, false), (ToolKind::Eraser, 9, true)]
        );
    }

    #[test]
    fn a_pen_is_turned_and_an_airbrush_has_its_slider() {
        let mut stylus = tablet();

        let turned = read(&mut stylus, &[(KEY, PEN, 1), (ABS, Z, -900), DONE]);

        assert_eq!(turned[0].rotation, Some(90.0));

        let slid = read(
            &mut stylus,
            &[(KEY, PEN, 0), (KEY, AIRBRUSH, 1), (ABS, WHEEL, 1023), DONE],
        );

        assert!(slid[1].tool.can.slider);
        assert_eq!(slid[1].slider, 65535);
        assert_eq!(slid[1].rotation, None);
    }

    #[test]
    fn the_mouse_of_a_tablet_has_a_wheel_and_buttons_and_no_pressure() {
        let mut stylus = tablet();

        let pens = read(
            &mut stylus,
            &[
                (KEY, MOUSE, 1),
                (KEY, 0x110, 1),
                (REL, WHEEL, 1),
                (ABS, PRESSURE, 4000),
                DONE,
                DONE,
            ],
        );

        assert!(pens[0].tool.can.wheel && !pens[0].tool.can.pressure);
        assert_eq!((pens[0].turned, pens[0].pressure), (-1, 0));
        assert!(pens[0].buttons.holds(0x110));
        assert_eq!(pens[1].turned, 0);
    }

    #[test]
    fn a_tilt_without_a_resolution_is_taken_across_the_usual_range() {
        let mut stylus = Stylus::of(
            TabletId(1),
            false,
            &[
                told(AbsoluteAxisCode::ABS_TILT_X, 0, 127, 0),
                told(AbsoluteAxisCode::ABS_TILT_Y, 0, 127, 0),
            ],
        );

        stylus.holds(KeyCode::BTN_TOOL_PEN);

        let pens = read(&mut stylus, &[(ABS, TILT_X, 127), DONE]);

        assert_eq!(pens[0].tilt, (64.0, -64.0));
    }
}
