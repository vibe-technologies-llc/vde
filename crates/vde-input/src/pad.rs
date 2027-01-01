use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use evdev::{AbsoluteAxisCode, EventSummary, KeyCode, RelativeAxisCode, SynchronizationCode};

use crate::{
    Input,
    device::Axis,
    tablet::{PadSide, TabletId, side_of},
};

const A_NOTCH: i32 = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pad {
    Button {
        pad: TabletId,
        at: Duration,
        number: u32,
        is_pressed: bool,
        mode: u32,
    },
    Ring {
        pad: TabletId,
        at: Duration,
        number: u32,
        angle: Option<f64>,
        is_a_finger: bool,
    },
    Strip {
        pad: TabletId,
        at: Duration,
        number: u32,
        position: Option<u16>,
    },
    Dial {
        pad: TabletId,
        at: Duration,
        number: u32,
        by: i32,
    },
}

#[derive(Clone, Copy, Debug)]
struct Slide {
    code: AbsoluteAxisCode,
    axis: Axis,
    is_changed: bool,
    is_touched: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Lamps {
    brightnesses: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub(crate) struct Reader {
    pad: TabletId,
    buttons: Vec<u16>,
    rings: Vec<Slide>,
    strips: Vec<Slide>,
    dials: Vec<RelativeAxisCode>,
    turned: Vec<i32>,
    pressed: Vec<(u32, bool)>,
    tells_when_let_go: bool,
    is_let_go: bool,
    lamps: Vec<Lamps>,
}

impl Lamps {
    pub fn from_left_to_right(folder: &Path) -> Vec<Self> {
        const OF_A_MODE: &str = "::wacom-";

        let mut groups: BTreeMap<u32, BTreeMap<u32, PathBuf>> = BTreeMap::new();

        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let numbers = name
                .to_str()
                .and_then(|name| name.split_once(OF_A_MODE)?.1.split_once('.'))
                .and_then(|(group, mode)| Some((group.parse().ok()?, mode.parse().ok()?)));

            if let Some((group, mode)) = numbers {
                groups
                    .entry(group)
                    .or_default()
                    .insert(mode, entry.path().join("brightness"));
            }
        }

        groups
            .into_values()
            .rev()
            .map(|lamps| Self {
                brightnesses: lamps.into_values().collect(),
            })
            .collect()
    }

    pub fn count(&self) -> u32 {
        self.brightnesses.len().max(1) as u32
    }

    pub fn lit(&self) -> u32 {
        let is_lit = |path: &PathBuf| {
            fs::read_to_string(path).is_ok_and(|brightness| brightness.trim() != "0")
        };

        self.brightnesses.iter().position(is_lit).unwrap_or(0) as u32
    }
}

impl Reader {
    pub fn of(
        pad: TabletId,
        keys: impl Iterator<Item = KeyCode>,
        axes: &[(AbsoluteAxisCode, Axis)],
        relative: impl Fn(RelativeAxisCode) -> bool,
        mut lamps: Vec<Lamps>,
    ) -> Self {
        const BUTTONS: std::ops::Range<u16> = 0x100..0x140;

        let found = |wanted: &[AbsoluteAxisCode]| {
            wanted
                .iter()
                .filter_map(|wanted| axes.iter().find(|(code, _)| code == wanted))
                .map(|&(code, axis)| Slide {
                    code,
                    axis,
                    is_changed: false,
                    is_touched: false,
                })
                .collect()
        };
        let mut buttons: Vec<u16> = keys
            .map(|key| key.0)
            .filter(|code| BUTTONS.contains(code))
            .collect();
        let dials: Vec<RelativeAxisCode> = [
            [RelativeAxisCode::REL_WHEEL, RelativeAxisCode::REL_DIAL],
            [RelativeAxisCode::REL_HWHEEL, RelativeAxisCode::REL_HWHEEL],
        ]
        .into_iter()
        .filter_map(|either| either.into_iter().find(|code| relative(*code)))
        .collect();

        buttons.sort_unstable();

        if lamps.is_empty() {
            lamps.push(Lamps::default());
        }

        Self {
            pad,
            buttons,
            rings: found(&[AbsoluteAxisCode::ABS_WHEEL, AbsoluteAxisCode::ABS_THROTTLE]),
            strips: found(&[AbsoluteAxisCode::ABS_RX, AbsoluteAxisCode::ABS_RY]),
            turned: vec![0; dials.len()],
            dials,
            pressed: Vec::new(),
            tells_when_let_go: axes
                .iter()
                .any(|(code, _)| *code == AbsoluteAxisCode::ABS_MISC),
            is_let_go: false,
            lamps,
        }
    }

    pub const fn buttons(&self) -> u32 {
        self.buttons.len() as u32
    }

    pub const fn rings(&self) -> u32 {
        self.rings.len() as u32
    }

    pub const fn strips(&self) -> u32 {
        self.strips.len() as u32
    }

    pub const fn dials(&self) -> u32 {
        self.dials.len() as u32
    }

    pub fn sides(&self) -> Vec<PadSide> {
        self.lamps
            .iter()
            .map(|lamps| PadSide {
                modes: lamps.count(),
                mode: lamps.lit(),
            })
            .collect()
    }

    pub fn heard(&mut self, event: EventSummary, at: Duration, inputs: &mut Vec<Input>) {
        const REPEATED: i32 = 2;

        match event {
            EventSummary::Key(_, KeyCode(code), value) if value != REPEATED => {
                if let Some(number) = self.buttons.iter().position(|known| *known == code) {
                    self.pressed.push((number as u32, value != 0));
                }
            }

            EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MISC, value) => {
                self.is_let_go = value == 0;
            }

            EventSummary::AbsoluteAxis(_, code, value) => {
                if let Some(slide) = self
                    .rings
                    .iter_mut()
                    .chain(&mut self.strips)
                    .find(|slide| slide.code == code)
                {
                    slide.axis.at = value;
                    slide.is_changed = true;
                }
            }

            EventSummary::RelativeAxis(_, code, value) => self.turns(code, value),

            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                self.finish(at, inputs);
            }

            _ => {}
        }
    }

    fn turns(&mut self, code: RelativeAxisCode, value: i32) {
        let (dial, by) = match code {
            RelativeAxisCode::REL_WHEEL => (RelativeAxisCode::REL_WHEEL, -value * A_NOTCH),
            RelativeAxisCode::REL_DIAL => (RelativeAxisCode::REL_DIAL, value * A_NOTCH),
            RelativeAxisCode::REL_HWHEEL => (RelativeAxisCode::REL_HWHEEL, value * A_NOTCH),
            _ => return,
        };

        if let Some(place) = self.dials.iter().position(|known| *known == dial) {
            self.turned[place] += by;
        }
    }

    fn finish(&mut self, at: Duration, inputs: &mut Vec<Input>) {
        let pad = self.pad;
        let is_let_go = std::mem::take(&mut self.is_let_go);

        if !self.pressed.is_empty() {
            let (count, sides) = (self.buttons.len() as u32, self.lamps.len());

            for (number, is_pressed) in self.pressed.drain(..) {
                let mode = self.lamps[side_of(number, count, sides)].lit();

                inputs.push(Input::Pad(Pad::Button {
                    pad,
                    at,
                    number,
                    is_pressed,
                    mode,
                }));
            }
        }

        for (number, ring) in (0..).zip(&mut self.rings) {
            let is_changed = std::mem::take(&mut ring.is_changed);
            let is_lifted = is_let_go && (ring.is_touched || is_changed);

            if !is_lifted && !is_changed {
                continue;
            }

            ring.is_touched = !is_lifted;
            inputs.push(Input::Pad(Pad::Ring {
                pad,
                at,
                number,
                angle: (!is_lifted).then(|| angle_of(ring.axis)),
                is_a_finger: self.tells_when_let_go,
            }));
        }

        for (number, strip) in (0..).zip(&mut self.strips) {
            let is_changed = std::mem::take(&mut strip.is_changed);
            let is_lifted =
                (is_let_go || is_changed && strip.axis.at <= 0) && (strip.is_touched || is_changed);

            if !is_lifted && !is_changed {
                continue;
            }

            strip.is_touched = !is_lifted;
            inputs.push(Input::Pad(Pad::Strip {
                pad,
                at,
                number,
                position: (!is_lifted).then(|| position_of(strip.axis)),
            }));
        }

        for (number, turned) in (0..).zip(&mut self.turned) {
            let by = std::mem::take(turned);

            if by != 0 {
                inputs.push(Input::Pad(Pad::Dial {
                    pad,
                    at,
                    number,
                    by,
                }));
            }
        }
    }
}

fn angle_of(ring: Axis) -> f64 {
    let range = f64::from(ring.most) - f64::from(ring.least) + 1.0;
    let turn = (f64::from(ring.at) - f64::from(ring.least)) / range.max(1.0);

    (turn - 0.25).rem_euclid(1.0) * 360.0
}

fn position_of(strip: Axis) -> u16 {
    let most = f64::from(strip.most.max(2)).log2();
    let at = f64::from(strip.at.max(1)).log2();

    ((at / most).clamp(0.0, 1.0) * f64::from(u16::MAX)).round() as u16
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process, time::Duration};

    use evdev::{AbsoluteAxisCode, EventType, InputEvent, KeyCode, RelativeAxisCode};

    use super::{Lamps, Pad, Reader};
    use crate::{
        Input,
        device::Axis,
        tablet::{PadSide, TabletId},
    };

    const KEY: u16 = EventType::KEY.0;
    const REL: u16 = EventType::RELATIVE.0;
    const ABS: u16 = EventType::ABSOLUTE.0;
    const DONE: (u16, u16, i32) = (0, 0, 0);
    const RX: u16 = 0x03;
    const WHEEL: u16 = 0x08;
    const MISC: u16 = 0x28;
    const AT: Duration = Duration::from_millis(3);
    const ID: TabletId = TabletId(4);

    fn axis(code: AbsoluteAxisCode, most: i32) -> (AbsoluteAxisCode, Axis) {
        (
            code,
            Axis {
                least: 0,
                most,
                at: 0,
            },
        )
    }

    fn pad(lamps: Vec<Lamps>) -> Reader {
        Reader::of(
            ID,
            [
                KeyCode(0x130),
                KeyCode(0x101),
                KeyCode(0x100),
                KeyCode::BTN_STYLUS,
            ]
            .into_iter(),
            &[
                axis(AbsoluteAxisCode::ABS_WHEEL, 71),
                axis(AbsoluteAxisCode::ABS_RX, 4096),
                axis(AbsoluteAxisCode::ABS_MISC, 0),
            ],
            |code| code == RelativeAxisCode::REL_DIAL,
            lamps,
        )
    }

    fn read(reader: &mut Reader, events: &[(u16, u16, i32)]) -> Vec<Pad> {
        let mut inputs = Vec::new();

        for (kind, code, value) in events {
            reader.heard(
                InputEvent::new(*kind, *code, *value).destructure(),
                AT,
                &mut inputs,
            );
        }

        inputs
            .into_iter()
            .map(|input| match input {
                Input::Pad(pad) => pad,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn button(number: u32, is_pressed: bool, mode: u32) -> Pad {
        Pad::Button {
            pad: ID,
            at: AT,
            number,
            is_pressed,
            mode,
        }
    }

    #[test]
    fn the_buttons_of_a_pad_are_numbered_as_the_kernel_orders_them() {
        let mut reader = pad(Vec::new());

        assert_eq!(
            (reader.buttons(), reader.rings(), reader.strips()),
            (3, 1, 1)
        );
        assert_eq!(reader.dials(), 1);
        assert_eq!(reader.sides(), [PadSide { modes: 1, mode: 0 }]);
        assert_eq!(
            read(
                &mut reader,
                &[
                    (KEY, 0x130, 1),
                    DONE,
                    (KEY, 0x100, 1),
                    (KEY, 0x14b, 1),
                    DONE
                ]
            ),
            [button(2, true, 0), button(0, true, 0)]
        );
    }

    #[test]
    fn a_ring_tells_its_angle_from_the_top_and_when_the_finger_leaves_it() {
        let mut reader = pad(Vec::new());
        let ring = |angle| Pad::Ring {
            pad: ID,
            at: AT,
            number: 0,
            angle,
            is_a_finger: true,
        };

        assert_eq!(
            read(&mut reader, &[(ABS, MISC, 15), (ABS, WHEEL, 36), DONE]),
            [ring(Some(90.0))]
        );
        assert_eq!(
            read(&mut reader, &[(ABS, WHEEL, 0), (ABS, MISC, 0), DONE]),
            [ring(None)]
        );
        assert_eq!(
            read(&mut reader, &[(KEY, 0x100, 0), (ABS, MISC, 0), DONE]),
            [button(0, false, 0)]
        );
    }

    #[test]
    fn a_strip_tells_how_far_down_the_finger_is_and_when_it_leaves() {
        let mut reader = pad(Vec::new());
        let strip = |position| Pad::Strip {
            pad: ID,
            at: AT,
            number: 0,
            position,
        };

        assert_eq!(
            read(&mut reader, &[(ABS, RX, 1), DONE, (ABS, RX, 4096), DONE]),
            [strip(Some(0)), strip(Some(65535))]
        );
        assert_eq!(read(&mut reader, &[(ABS, RX, 0), DONE]), [strip(None)]);
    }

    #[test]
    fn a_dial_tells_how_far_it_was_turned() {
        let mut reader = pad(Vec::new());

        assert_eq!(
            read(&mut reader, &[(REL, 7, 2), (REL, 7, -3), DONE, DONE]),
            [Pad::Dial {
                pad: ID,
                at: AT,
                number: 0,
                by: -120
            }]
        );
    }

    fn lit(folder: &Path, lamps: &[(&str, &str)]) -> Vec<Lamps> {
        for (name, brightness) in lamps {
            let lamp = folder.join(format!("input23::{name}"));

            fs::create_dir_all(&lamp).unwrap();
            fs::write(lamp.join("brightness"), brightness).unwrap();
        }

        Lamps::from_left_to_right(folder)
    }

    #[test]
    fn the_mode_of_a_pad_is_the_lamp_the_kernel_has_lit() {
        let folder = env::temp_dir().join(format!("vde-lamps-{}", process::id()));
        let lamps = lit(
            &folder,
            &[
                ("wacom-0.0", "0\n"),
                ("wacom-0.1", "32\n"),
                ("capslock", "1\n"),
            ],
        );

        let mut reader = pad(lamps);

        assert_eq!(reader.sides(), [PadSide { modes: 2, mode: 1 }]);
        assert_eq!(
            read(&mut reader, &[(KEY, 0x101, 1), DONE]),
            [button(1, true, 1)]
        );

        fs::remove_dir_all(&folder).unwrap();

        assert!(Lamps::from_left_to_right(&folder).is_empty());
    }

    #[test]
    fn a_pad_with_a_mode_on_each_side_tells_every_button_the_mode_of_its_own_side() {
        let folder = env::temp_dir().join(format!("vde-lamps-of-two-sides-{}", process::id()));
        let lamps = lit(
            &folder,
            &[
                ("wacom-0.0", "0\n"),
                ("wacom-0.1", "0\n"),
                ("wacom-0.2", "32\n"),
                ("wacom-1.0", "0\n"),
                ("wacom-1.1", "32\n"),
                ("wacom-1.2", "0\n"),
            ],
        );

        let mut reader = pad(lamps);

        assert_eq!(
            reader.sides(),
            [PadSide { modes: 3, mode: 1 }, PadSide { modes: 3, mode: 2 }]
        );
        assert_eq!(
            read(&mut reader, &[(KEY, 0x100, 1), (KEY, 0x130, 1), DONE]),
            [button(0, true, 1), button(2, true, 2)]
        );

        fs::remove_dir_all(&folder).unwrap();
    }
}
