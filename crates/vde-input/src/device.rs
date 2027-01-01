use std::{
    fs, io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use evdev::{
    AbsoluteAxisCode, EventSummary, EventType, InputEvent, KeyCode, LedCode, PropType,
    RelativeAxisCode, SynchronizationCode,
};

use crate::{
    Kind, Traits,
    error::{Error, Result},
    held::{Held, MIDDLE},
    motion::{Haste, Manner, mouse_factor},
    pad::{Lamps, Pad, Reader},
    stylus::{Pen, PenManner, Stylus, Told},
    tablet::{About, PadShape, Tablet, TabletDevice, TabletId, group_of},
    touchpad::{MOST_FINGERS, Sheet, TouchManner, Touchpad},
    touchscreen::{Touch, Touchscreen},
};

const A_NOTCH: i32 = 120;
const LIFTED: i32 = -1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Key {
        code: u16,
        is_pressed: bool,
    },
    Button {
        code: u16,
        is_pressed: bool,
    },
    Moved {
        right: f64,
        down: f64,
        bare: (f64, f64),
    },
    PointedAt {
        across: f64,
        down: f64,
    },
    PointedInAWindow(PlaceInAWindow),
    MovedInAWindow(MovementInAWindow),
    Scrolled {
        right: i32,
        down: i32,
        is_inverted: bool,
    },
    Glided {
        right: f64,
        down: f64,
        by: Drives,
        is_inverted: bool,
    },
    GlideEnds(Drives),
    Gesture(Gesture),
    Touch(Touch),
    Pen(Pen),
    Pad(Pad),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenWindow(pub usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceInAWindow {
    pub window: ScreenWindow,
    pub across: f64,
    pub down: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementInAWindow {
    pub window: ScreenWindow,
    pub right: f64,
    pub down: f64,
    pub bare: (f64, f64),
}

impl ScreenWindow {
    const NAMED: &str = "WINDOW-";

    pub fn name(self) -> String {
        format!("{}{}", Self::NAMED, self.0 + 1)
    }

    pub fn named(name: &str) -> Option<Self> {
        let number: usize = name.strip_prefix(Self::NAMED)?.parse().ok()?;

        number.checked_sub(1).map(Self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drives {
    Fingers,
    Button,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    SwipeBegins {
        fingers: u32,
    },
    Swiped {
        right: f64,
        down: f64,
    },
    SwipeEnds {
        is_cancelled: bool,
    },
    PinchBegins {
        fingers: u32,
    },
    Pinched {
        right: f64,
        down: f64,
        scale: f64,
        turned: f64,
    },
    PinchEnds {
        is_cancelled: bool,
    },
    HoldBegins {
        fingers: u32,
    },
    HoldEnds {
        is_cancelled: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lights {
    pub capitals: bool,
    pub numbers: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Manners {
    pub pointer: Manner,
    pub touchpad: TouchManner,
}

impl Input {
    pub const fn moved(right: f64, down: f64) -> Self {
        Self::Moved {
            right,
            down,
            bare: (right, down),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Axis {
    pub least: i32,
    pub most: i32,
    pub at: i32,
}

impl Axis {
    pub fn share(self) -> f64 {
        let length = f64::from(self.most) - f64::from(self.least);

        if length <= 0.0 {
            return 0.0;
        }

        ((f64::from(self.at) - f64::from(self.least)) / length).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Gathered {
    moved: (i32, i32),
    scrolled: (i32, i32),
    has_pointed: bool,
}

#[derive(Clone, Debug, Default)]
struct Reading {
    places: Option<(Axis, Axis)>,
    scrolls_finely: bool,
    gathered: Gathered,
    manner: Manner,
    haste: Haste,
    held: Held,
    is_a_stick: bool,
    touchpad: Option<Touchpad>,
    touchscreen: Option<Touchscreen>,
    stylus: Option<Stylus>,
    pad: Option<Reader>,
}

impl Reading {
    fn heard(&mut self, event: EventSummary, at: Duration, inputs: &mut Vec<Input>) {
        if let Some(stylus) = &mut self.stylus {
            stylus.heard(event, at, inputs);
        } else if let Some(pad) = &mut self.pad {
            pad.heard(event, at, inputs);
        } else if self.touchpad.is_some() {
            self.touched(event, at, inputs);
        } else if self.touchscreen.is_some() {
            self.touched_a_screen(event, inputs);
        } else {
            self.turned(event, at, inputs);
        }
    }

    fn touched(&mut self, event: EventSummary, at: Duration, inputs: &mut Vec<Input>) {
        const PALM: i32 = 2;

        let Some(touchpad) = &mut self.touchpad else {
            return;
        };

        match event {
            EventSummary::AbsoluteAxis(_, axis, value) => match axis {
                AbsoluteAxisCode::ABS_MT_SLOT => {
                    touchpad.turns_to(usize::try_from(value).unwrap_or(MOST_FINGERS));
                }

                AbsoluteAxisCode::ABS_MT_TRACKING_ID => touchpad.touches(value != LIFTED),
                AbsoluteAxisCode::ABS_MT_POSITION_X => touchpad.is_across(value),
                AbsoluteAxisCode::ABS_MT_POSITION_Y => touchpad.is_down(value),
                AbsoluteAxisCode::ABS_MT_TOOL_TYPE if value == PALM => touchpad.is_a_palm(),
                _ => {}
            },

            EventSummary::Key(_, KeyCode::BTN_LEFT, value) => {
                touchpad.is_pressed(value != 0, inputs);
            }

            EventSummary::Key(_, KeyCode(code @ 0x111..=0x112), value) => {
                inputs.push(Input::Button {
                    code,
                    is_pressed: value != 0,
                });
            }

            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                touchpad.finish(at, inputs);
            }

            _ => {}
        }
    }

    fn touched_a_screen(&mut self, event: EventSummary, inputs: &mut Vec<Input>) {
        let Some(screen) = &mut self.touchscreen else {
            return;
        };

        match event {
            EventSummary::AbsoluteAxis(_, axis, value) => match axis {
                AbsoluteAxisCode::ABS_MT_SLOT => {
                    screen.turns_to(usize::try_from(value).unwrap_or(MOST_FINGERS));
                }

                AbsoluteAxisCode::ABS_MT_TRACKING_ID => screen.touches(value != LIFTED),
                AbsoluteAxisCode::ABS_MT_POSITION_X => screen.is_across(value),
                AbsoluteAxisCode::ABS_MT_POSITION_Y => screen.is_down(value),
                _ => {}
            },

            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                inputs.extend(screen.finish().into_iter().map(Input::Touch));
            }

            _ => {}
        }
    }

    fn turned(&mut self, event: EventSummary, at: Duration, inputs: &mut Vec<Input>) {
        const BUTTONS: std::ops::Range<u16> = 0x110..0x120;
        const KEYS: std::ops::Range<u16> = 0..0x100;
        const MORE_KEYS: std::ops::Range<u16> = 0x160..0x2c0;
        const REPEATED: i32 = 2;

        let gathered = &mut self.gathered;

        match event {
            EventSummary::Key(_, KeyCode(code), value) if value != REPEATED => {
                let is_pressed = value != 0;

                if BUTTONS.contains(&code) {
                    let code = self.manner.button(code);

                    self.finish(at, inputs);
                    self.pressed(code, is_pressed, inputs);
                } else if KEYS.contains(&code) || MORE_KEYS.contains(&code) {
                    inputs.push(Input::Key { code, is_pressed });
                }
            }

            EventSummary::RelativeAxis(_, axis, value) => match axis {
                RelativeAxisCode::REL_X => gathered.moved.0 += value,
                RelativeAxisCode::REL_Y => gathered.moved.1 += value,
                RelativeAxisCode::REL_WHEEL_HI_RES => gathered.scrolled.1 -= value,
                RelativeAxisCode::REL_HWHEEL_HI_RES => gathered.scrolled.0 += value,

                RelativeAxisCode::REL_WHEEL if !self.scrolls_finely => {
                    gathered.scrolled.1 -= value * A_NOTCH;
                }

                RelativeAxisCode::REL_HWHEEL if !self.scrolls_finely => {
                    gathered.scrolled.0 += value * A_NOTCH;
                }

                _ => {}
            },

            EventSummary::AbsoluteAxis(_, axis, value) => {
                if let Some((across, down)) = &mut self.places {
                    match axis {
                        AbsoluteAxisCode::ABS_X => across.at = value,
                        AbsoluteAxisCode::ABS_Y => down.at = value,
                        _ => return,
                    }

                    gathered.has_pointed = true;
                }
            }

            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                self.finish(at, inputs);
            }

            _ => {}
        }
    }

    fn pressed(&mut self, code: u16, is_pressed: bool, inputs: &mut Vec<Input>) {
        let scrolls_when_held = self.is_a_stick || self.manner.scrolls_with_the_middle_held;

        if code == MIDDLE {
            if is_pressed && scrolls_when_held {
                self.held.is_pressed();
                return;
            }

            if !is_pressed && self.held.is_released(inputs) {
                return;
            }
        }

        inputs.push(Input::Button { code, is_pressed });
    }

    fn finish(&mut self, at: Duration, inputs: &mut Vec<Input>) {
        let Gathered {
            moved,
            scrolled,
            has_pointed,
        } = std::mem::take(&mut self.gathered);

        if moved != (0, 0) {
            let bare = (f64::from(moved.0), f64::from(moved.1));
            let haste = self.haste.after(bare.0.hypot(bare.1), at);

            if !self
                .held
                .takes_the_motion(bare, haste, &self.manner, inputs)
            {
                let factor = mouse_factor(&self.manner, haste);

                inputs.push(Input::Moved {
                    right: bare.0 * factor,
                    down: bare.1 * factor,
                    bare,
                });
            }
        }

        if let Some((across, down)) = self.places.filter(|_| has_pointed) {
            inputs.push(Input::PointedAt {
                across: across.share(),
                down: down.share(),
            });
        }

        let gathered = scrolled;

        if gathered != (0, 0) {
            let scrolled = |by: i32| self.manner.scrolled(by.into()).round() as i32;

            inputs.push(Input::Scrolled {
                right: scrolled(gathered.0),
                down: scrolled(gathered.1),
                is_inverted: self.manner.scrolls_naturally,
            });
        }
    }
}

pub struct Device {
    kind: Kind,
    raw: evdev::Device,
    reading: Reading,
    tablet_device: Option<TabletDevice>,
}

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.raw.as_fd()
    }
}

impl Device {
    pub fn over(fd: OwnedFd) -> Result<Option<Self>> {
        let unknown = |source| Error::Unknown { source };
        let path = fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd())).ok();
        let raw = evdev::Device::from_fd(fd).map_err(unknown)?;
        let kind = Traits::of(&raw).kind();

        if !matches!(
            kind,
            Kind::Keyboard
                | Kind::Mouse
                | Kind::Pointer
                | Kind::Touchpad
                | Kind::Touchscreen
                | Kind::PenDisplay
                | Kind::PenTablet
                | Kind::TabletPad
        ) {
            return Ok(None);
        }

        raw.set_nonblocking(true).map_err(unknown)?;

        let mut across = None;
        let mut down = None;

        if kind == Kind::Pointer {
            for (code, told) in raw.get_absinfo().map_err(unknown)? {
                let axis = Axis {
                    least: told.minimum(),
                    most: told.maximum(),
                    at: told.value(),
                };

                match code {
                    AbsoluteAxisCode::ABS_X => across = Some(axis),
                    AbsoluteAxisCode::ABS_Y => down = Some(axis),
                    _ => {}
                }
            }
        }

        let mut touchpad = None;
        let mut touchscreen = None;

        if matches!(kind, Kind::Touchpad | Kind::Touchscreen) {
            let Some(sheet) = sheet_of(&raw).map_err(unknown)? else {
                return Ok(None);
            };

            if kind == Kind::Touchpad {
                touchpad = Some(Touchpad::of(sheet));
            } else {
                touchscreen = Some(Touchscreen::of(sheet.least, sheet.size));
            }
        }

        let mut stylus = None;
        let mut pad = None;
        let mut tablet_device = None;

        if matches!(kind, Kind::PenDisplay | Kind::PenTablet) {
            let (reading, tablet) = pens_of(&raw, path, kind).map_err(unknown)?;

            stylus = Some(reading);
            tablet_device = Some(TabletDevice::Tablet(tablet));
        } else if kind == Kind::TabletPad {
            let (reading, shape) = pad_of(&raw, path).map_err(unknown)?;

            pad = Some(reading);
            tablet_device = Some(TabletDevice::Pad(shape));
        }

        Ok(Some(Self {
            kind,
            tablet_device,
            reading: Reading {
                stylus,
                pad,
                places: across.zip(down),
                scrolls_finely: raw
                    .supported_relative_axes()
                    .is_some_and(|axes| axes.contains(RelativeAxisCode::REL_WHEEL_HI_RES)),
                is_a_stick: raw.properties().contains(PropType::POINTING_STICK),
                touchpad,
                touchscreen,
                ..Reading::default()
            },
            raw,
        }))
    }

    pub fn name(&self) -> &str {
        self.raw.name().unwrap_or_default()
    }

    pub const fn is_a_keyboard(&self) -> bool {
        matches!(self.kind, Kind::Keyboard)
    }

    pub const fn is_a_touchscreen(&self) -> bool {
        matches!(self.kind, Kind::Touchscreen)
    }

    pub const fn tablet_device(&self) -> Option<&TabletDevice> {
        self.tablet_device.as_ref()
    }

    pub const fn holds_the_pointer(&mut self) {}

    pub const fn lets_go_of_the_pointer(&mut self, _: &[PlaceInAWindow]) {}

    pub fn lights_up(&mut self, lights: Lights) {
        let Some(has) = self.raw.supported_leds() else {
            return;
        };
        let told: Vec<InputEvent> = [
            (LedCode::LED_CAPSL, lights.capitals),
            (LedCode::LED_NUML, lights.numbers),
        ]
        .into_iter()
        .filter(|(light, _)| has.contains(*light))
        .map(|(light, is_lit)| InputEvent::new(EventType::LED.0, light.0, is_lit.into()))
        .collect();

        if !told.is_empty() {
            let _ = self.raw.send_events(&told);
        }
    }

    pub fn behaves(&mut self, manners: &Manners) {
        self.reading.manner = manners.pointer;

        if let Some(touchpad) = &mut self.reading.touchpad {
            touchpad.manner = manners.touchpad;
        }
    }

    pub const fn draws_by(&mut self, manner: PenManner) {
        if let Some(stylus) = &mut self.reading.stylus {
            stylus.is_held_by(manner);
        }
    }

    pub fn a_key_was_pressed(&mut self, now: Duration) {
        if let Some(touchpad) = &mut self.reading.touchpad {
            touchpad.a_key_was_pressed(now);
        }
    }

    pub fn due(&self) -> Option<Duration> {
        self.reading.touchpad.as_ref()?.due()
    }

    pub fn inputs_due(&mut self, now: Duration) -> Vec<Input> {
        let mut inputs = Vec::new();

        if let Some(touchpad) = &mut self.reading.touchpad {
            touchpad.is_due(now, &mut inputs);
        }

        inputs
    }

    pub fn inputs(&mut self, now: Duration) -> Result<Vec<(Duration, Input)>> {
        let wall = SystemTime::now();
        let mut inputs = Vec::new();
        let mut heard = Vec::new();

        match self.raw.fetch_events() {
            Ok(events) => {
                for event in events {
                    let ago = wall.duration_since(event.timestamp()).unwrap_or_default();
                    let at = now.saturating_sub(ago);

                    self.reading.heard(event.destructure(), at, &mut inputs);
                    heard.extend(inputs.drain(..).map(|input| (at, input)));
                }
            }

            Err(source) if source.kind() == io::ErrorKind::WouldBlock => {}
            Err(source) => return Err(Error::Reading { source }),
        }

        Ok(heard)
    }
}

fn about(raw: &evdev::Device, path: Option<PathBuf>) -> About {
    let id = raw.input_id();
    let physically = raw
        .physical_path()
        .filter(|path| !path.is_empty())
        .or_else(|| raw.unique_name())
        .unwrap_or_default();

    About {
        id: TabletId::next(),
        name: raw.name().unwrap_or_default().to_owned(),
        bus: id.bus_type().0,
        vendor: id.vendor(),
        product: id.product(),
        group: group_of(physically).to_owned(),
        path,
    }
}

fn axes_of(raw: &evdev::Device) -> io::Result<Vec<Told>> {
    Ok(raw
        .get_absinfo()?
        .map(|(code, told)| Told {
            code,
            axis: Axis {
                least: told.minimum(),
                most: told.maximum(),
                at: told.value(),
            },
            resolution: told.resolution(),
        })
        .collect())
}

fn pens_of(raw: &evdev::Device, path: Option<PathBuf>, kind: Kind) -> io::Result<(Stylus, Tablet)> {
    let about = about(raw, path);
    let axes = axes_of(raw)?;
    let has_a_wheel = raw
        .supported_relative_axes()
        .is_some_and(|axes| axes.contains(RelativeAxisCode::REL_WHEEL));

    let mut stylus = Stylus::of(about.id, has_a_wheel, &axes);

    for key in raw.get_key_state()?.iter() {
        stylus.holds(key);
    }

    let length = |wanted| {
        axes.iter()
            .find(|told| told.code == wanted && told.resolution > 0)
            .map(|told| {
                (f64::from(told.axis.most) - f64::from(told.axis.least))
                    / f64::from(told.resolution)
            })
    };
    let tablet = Tablet {
        millimetres: length(AbsoluteAxisCode::ABS_X).zip(length(AbsoluteAxisCode::ABS_Y)),
        is_a_screen: kind == Kind::PenDisplay,
        about,
    };

    Ok((stylus, tablet))
}

fn pad_of(raw: &evdev::Device, path: Option<PathBuf>) -> io::Result<(Reader, PadShape)> {
    let lamps = path
        .as_deref()
        .and_then(Path::file_name)
        .map(|node| {
            Lamps::from_left_to_right(&Path::new("/sys/class/input").join(node).join("device"))
        })
        .unwrap_or_default();
    let about = about(raw, path);
    let axes: Vec<(AbsoluteAxisCode, Axis)> = axes_of(raw)?
        .into_iter()
        .map(|told| (told.code, told.axis))
        .collect();
    let relative = raw.supported_relative_axes();

    let reader = Reader::of(
        about.id,
        raw.supported_keys()
            .into_iter()
            .flat_map(|keys| keys.iter()),
        &axes,
        |code| relative.is_some_and(|axes| axes.contains(code)),
        lamps,
    );
    let shape = PadShape {
        buttons: reader.buttons(),
        rings: reader.rings(),
        strips: reader.strips(),
        dials: reader.dials(),
        sides: reader.sides(),
        about,
    };

    Ok((reader, shape))
}

fn sheet_of(raw: &evdev::Device) -> io::Result<Option<Sheet>> {
    const USUAL_PER_MM: f64 = 12.0;

    let mut axes = [None; 2];

    for (code, told) in raw.get_absinfo()? {
        let place = match code {
            AbsoluteAxisCode::ABS_MT_POSITION_X => 0,
            AbsoluteAxisCode::ABS_MT_POSITION_Y => 1,
            _ => continue,
        };
        let per_mm = f64::from(told.resolution());

        axes[place] = Some((
            f64::from(told.minimum()),
            f64::from(told.maximum()) - f64::from(told.minimum()),
            if per_mm > 0.0 { per_mm } else { USUAL_PER_MM },
        ));
    }

    let [Some(across), Some(down)] = axes else {
        return Ok(None);
    };

    Ok((across.1 > 0.0 && down.1 > 0.0).then(|| Sheet {
        least: (across.0, down.0),
        size: (across.1, down.1),
        per_mm: (across.2, down.2),
        is_one_button: raw.properties().contains(PropType::BUTTONPAD)
            || !raw
                .supported_keys()
                .is_some_and(|keys| keys.contains(KeyCode::BTN_RIGHT)),
    }))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use evdev::{EventType, InputEvent};

    use super::{Axis, Drives, Input, MIDDLE, Manner, Reading, ScreenWindow};

    const KEY: u16 = EventType::KEY.0;
    const REL: u16 = EventType::RELATIVE.0;
    const ABS: u16 = EventType::ABSOLUTE.0;
    const DONE: (u16, u16, i32) = (0, 0, 0);

    fn read(mut reading: Reading, events: &[(u16, u16, i32)]) -> Vec<Input> {
        let mut inputs = Vec::new();

        for (kind, code, value) in events {
            reading.heard(
                InputEvent::new(*kind, *code, *value).destructure(),
                Duration::ZERO,
                &mut inputs,
            );
        }

        inputs
    }

    #[test]
    fn a_window_that_stands_for_a_screen_is_known_by_its_name_and_back() {
        assert_eq!(ScreenWindow(1).name(), "WINDOW-2");
        assert_eq!(ScreenWindow::named("WINDOW-2"), Some(ScreenWindow(1)));

        for other in ["DP-1", "WINDOW-0", "WINDOW-", "WINDOW-two"] {
            assert_eq!(ScreenWindow::named(other), None);
        }
    }

    #[test]
    fn what_a_mouse_says_at_once_is_one_movement_and_comes_before_its_button() {
        assert_eq!(
            read(
                Reading::default(),
                &[
                    (REL, 0, 3),
                    (REL, 1, -2),
                    (KEY, 0x110, 1),
                    DONE,
                    (REL, 0, 1),
                    DONE,
                    DONE
                ]
            ),
            [
                Input::moved(3.0, -2.0),
                Input::Button {
                    code: 0x110,
                    is_pressed: true
                },
                Input::moved(1.0, 0.0),
            ]
        );
    }

    fn held_down(moves: &[(u16, u16, i32)]) -> Vec<Input> {
        let stick = Reading {
            is_a_stick: true,
            ..Reading::default()
        };
        let pressed = [(KEY, MIDDLE, 1), DONE];
        let released = [(KEY, MIDDLE, 0), DONE];

        read(stick, &[&pressed, moves, &released].concat())
    }

    #[test]
    fn the_middle_button_held_scrolls_the_way_the_mouse_goes_and_moves_no_pointer() {
        let down = |down| Input::Glided {
            right: 0.0,
            down,
            by: Drives::Button,
            is_inverted: false,
        };

        assert_eq!(
            held_down(&[
                (REL, 1, 8),
                DONE,
                (REL, 1, 3),
                (REL, 0, 1),
                DONE,
                (REL, 1, -2),
                DONE
            ]),
            [down(3.0), down(-2.0), Input::GlideEnds(Drives::Button)]
        );
    }

    #[test]
    fn a_middle_button_that_is_only_pressed_still_clicks_even_if_the_hand_slips() {
        let click = [true, false].map(|is_pressed| Input::Button {
            code: MIDDLE,
            is_pressed,
        });

        assert_eq!(held_down(&[]), click);
        assert_eq!(held_down(&[(REL, 0, 2), DONE, (REL, 1, -1), DONE]), click);
    }

    #[test]
    fn the_middle_button_of_a_mouse_is_a_button_unless_it_is_to_scroll() {
        let events = [(KEY, MIDDLE, 1), (REL, 1, 9), DONE, (KEY, MIDDLE, 0), DONE];
        let scrolls = Reading {
            manner: Manner {
                scrolls_with_the_middle_held: true,
                ..Manner::default()
            },
            ..Reading::default()
        };
        let button = |is_pressed| Input::Button {
            code: MIDDLE,
            is_pressed,
        };

        assert_eq!(
            read(Reading::default(), &events),
            [button(true), Input::moved(0.0, 9.0), button(false)]
        );
        assert_eq!(read(scrolls, &events), [Input::GlideEnds(Drives::Button)]);
    }

    #[test]
    fn a_wheel_that_turns_finely_is_not_counted_twice() {
        let turned = [(REL, 8, 1), (REL, 11, 120), DONE];
        let fine = Reading {
            scrolls_finely: true,
            ..Reading::default()
        };

        assert_eq!(
            read(fine, &turned),
            [Input::Scrolled {
                right: 0,
                down: -120,
                is_inverted: false
            }]
        );
        assert_eq!(read(Reading::default(), &turned[..1]), []);
        assert_eq!(
            read(Reading::default(), &[(REL, 8, -2), DONE]),
            [Input::Scrolled {
                right: 0,
                down: 240,
                is_inverted: false
            }]
        );
    }

    #[test]
    fn a_place_is_told_as_a_share_of_the_whole() {
        let axis = Axis {
            least: 0,
            most: 100,
            at: 0,
        };
        let reading = Reading {
            places: Some((axis, axis)),
            ..Reading::default()
        };

        assert_eq!(
            read(reading, &[(ABS, 0, 25), (ABS, 1, 400), DONE]),
            [Input::PointedAt {
                across: 0.25,
                down: 1.0
            }]
        );
    }

    #[test]
    fn a_key_held_down_is_pressed_once() {
        assert_eq!(
            read(
                Reading::default(),
                &[(KEY, 30, 1), DONE, (KEY, 30, 2), DONE, (KEY, 30, 0), DONE]
            ),
            [
                Input::Key {
                    code: 30,
                    is_pressed: true
                },
                Input::Key {
                    code: 30,
                    is_pressed: false
                }
            ]
        );
    }
}
