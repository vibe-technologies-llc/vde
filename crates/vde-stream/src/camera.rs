use vde_core::Size;

use crate::{
    pod::{Field, How, Pod},
    said,
};

const FORMAT_OBJECT: u32 = 0x40003;
const PROPS_OBJECT: u32 = 0x40002;
const MEDIUM: u32 = 1;
const KIND: u32 = 2;
const PIXEL: u32 = 0x20001;
const SIZE: u32 = 0x20003;
const RATE: u32 = 0x20004;
const RANGE: u32 = 0x2000c;
const MATRIX: u32 = 0x2000d;
const VIDEO: u32 = 2;
const RAW: u32 = 1;
const MJPEG: u32 = 0x20002;
const YUY2: u32 = 4;
const NV12: u32 = 23;

pub mod knobs {
    const OF_THE_DRIVER: u32 = 0x0100_0000;

    pub const BRIGHTNESS: u32 = 0x20001;
    pub const AUTOMATIC_WARMTH: u32 = OF_THE_DRIVER + 0x0098_090c;
    pub const WARMTH: u32 = OF_THE_DRIVER + 0x0098_091a;
    pub const EXPOSURE_HOW: u32 = OF_THE_DRIVER + 0x009a_0901;
    pub const EXPOSURE: u32 = OF_THE_DRIVER + 0x009a_0902;
    pub const FOCUS: u32 = OF_THE_DRIVER + 0x009a_090a;
    pub const AUTOMATIC_FOCUS: u32 = OF_THE_DRIVER + 0x009a_090c;
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Packing {
    Yuy2,
    Nv12,
    Mjpeg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub count: u32,
    pub seconds: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub packing: Packing,
    pub size: Size,
    pub rate: Rate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tint {
    pub is_full_range: bool,
    pub is_bt709: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Form {
    pub mode: Mode,
    pub tint: Tint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dial {
    Range { least: i32, most: i32, step: i32 },
    Switch,
    Choice(Vec<i32>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Knob {
    pub id: u32,
    pub dial: Dial,
    pub usual: i32,
}

impl Rate {
    pub const fn a_second(self) -> u32 {
        let (count, seconds) = (self.count as u64, self.seconds as u64);

        match (count + seconds / 2).checked_div(seconds) {
            Some(a_second) => a_second as u32,
            None => 0,
        }
    }
}

pub fn modes_of(param: &Pod) -> Vec<Mode> {
    let Some(packing) = packing_of(param) else {
        return Vec::new();
    };
    let sizes = values_of_field(param, SIZE, |value| match value {
        Pod::Rectangle(width, height) => Some(Size {
            width: i32::try_from(*width).ok().filter(|width| *width > 0)?,
            height: i32::try_from(*height).ok().filter(|height| *height > 0)?,
        }),
        _ => None,
    });
    let rates = values_of_field(param, RATE, |value| match value {
        Pod::Fraction(count, seconds) if *count > 0 && *seconds > 0 => Some(Rate {
            count: *count,
            seconds: *seconds,
        }),
        _ => None,
    });

    sizes
        .iter()
        .flat_map(|&size| {
            rates.iter().map(move |&rate| Mode {
                packing,
                size,
                rate,
            })
        })
        .collect()
}

pub(crate) fn offered(modes: &[Mode]) -> Vec<Pod> {
    modes.iter().map(|mode| format_of(mode, None)).collect()
}

pub fn format_of(mode: &Mode, tint: Option<Tint>) -> Pod {
    let (kind, pixel) = match mode.packing {
        Packing::Yuy2 => (RAW, Some(YUY2)),
        Packing::Nv12 => (RAW, Some(NV12)),
        Packing::Mjpeg => (MJPEG, None),
    };
    let [width, height] = [mode.size.width, mode.size.height].map(i32::unsigned_abs);

    let mut fields = vec![
        Field::new(MEDIUM, Pod::Id(VIDEO)),
        Field::new(KIND, Pod::Id(kind)),
    ];

    fields.extend(pixel.map(|pixel| Field::new(PIXEL, Pod::Id(pixel))));
    fields.push(Field::new(SIZE, Pod::Rectangle(width, height)));
    fields.push(Field::new(
        RATE,
        Pod::Fraction(mode.rate.count, mode.rate.seconds),
    ));

    if let Some(tint) = tint {
        let range = if tint.is_full_range { 1 } else { 2 };
        let matrix = if tint.is_bt709 { 3 } else { 4 };

        fields.push(Field::new(RANGE, Pod::Id(range)));
        fields.push(Field::new(MATRIX, Pod::Id(matrix)));
    }

    Pod::Object {
        kind: FORMAT_OBJECT,
        id: said::ENUM_FORMAT,
        fields,
    }
}

pub(crate) fn form_of(format: &Pod) -> Option<Form> {
    let mode = modes_of(format).into_iter().next()?;
    let id_of = |key| match format.field(key)?.pod.values().first()? {
        Pod::Id(id) => Some(*id),
        _ => None,
    };

    Some(Form {
        mode,
        tint: Tint {
            is_full_range: id_of(RANGE) == Some(1),
            is_bt709: id_of(MATRIX) == Some(3),
        },
    })
}

pub fn knob_of(param: &Pod) -> Option<Knob> {
    const ID: u32 = 1;
    const TYPE: u32 = 3;

    let Pod::Id(id) = *param.field(ID)?.pod.values().first()? else {
        return None;
    };
    let kind = &param.field(TYPE)?.pod;
    let (how, values) = match kind {
        Pod::Choice(how, values) => (*how, values.as_slice()),
        one => (How::One, std::slice::from_ref(one)),
    };
    let numbers: Vec<i32> = values.iter().filter_map(number_of).collect();
    let usual = *numbers.first()?;

    let is_a_switch = matches!(values.first(), Some(Pod::Bool(_)));
    let dial = match (how, numbers.as_slice()) {
        _ if is_a_switch => Dial::Switch,
        (How::Range, &[_, least, most, ..]) => Dial::Range {
            least,
            most,
            step: 1,
        },
        (How::Step, &[_, least, most, step, ..]) => Dial::Range {
            least,
            most,
            step: step.max(1),
        },
        (How::Any, [_, choices @ ..]) if !choices.is_empty() => Dial::Choice(choices.to_vec()),
        _ => return None,
    };

    if matches!(dial, Dial::Range { least, most, .. } if least >= most) {
        return None;
    }

    Some(Knob { id, dial, usual })
}

pub fn values_of(props: &Pod) -> Vec<(u32, i32)> {
    let Pod::Object { fields, .. } = props else {
        return Vec::new();
    };

    fields
        .iter()
        .filter_map(|field| Some((field.key, number_of(field.pod.values().first()?)?)))
        .collect()
}

pub fn turned(knob: &Knob, value: i32) -> Pod {
    let pod = match knob.dial {
        Dial::Switch => Pod::Bool(value != 0),
        Dial::Range { .. } | Dial::Choice(_) => Pod::Int(value),
    };

    Pod::Object {
        kind: PROPS_OBJECT,
        id: crate::server::PROPS,
        fields: vec![Field::new(knob.id, pod)],
    }
}

fn packing_of(param: &Pod) -> Option<Packing> {
    let id_of = |key| match param.field(key)?.pod.values().first()? {
        Pod::Id(id) => Some(*id),
        _ => None,
    };

    match (id_of(MEDIUM)?, id_of(KIND)?) {
        (VIDEO, MJPEG) => Some(Packing::Mjpeg),
        (VIDEO, RAW) => match id_of(PIXEL)? {
            YUY2 => Some(Packing::Yuy2),
            NV12 => Some(Packing::Nv12),
            _ => None,
        },
        _ => None,
    }
}

fn values_of_field<T: PartialEq>(
    param: &Pod,
    key: u32,
    read: impl Fn(&Pod) -> Option<T>,
) -> Vec<T> {
    let Some(field) = param.field(key) else {
        return Vec::new();
    };
    let values: Vec<&Pod> = match &field.pod {
        Pod::Choice(How::Range | How::Step, values) => {
            values.iter().take(1).chain(values.get(2)).collect()
        }

        pod => pod.values().iter().collect(),
    };
    let mut found = Vec::new();

    for value in values.into_iter().filter_map(read) {
        if !found.contains(&value) {
            found.push(value);
        }
    }

    found
}

fn number_of(pod: &Pod) -> Option<i32> {
    match pod {
        Pod::Int(number) => Some(*number),
        Pod::Bool(is_on) => Some(i32::from(*is_on)),
        Pod::Id(id) => i32::try_from(*id).ok(),
        Pod::Long(number) => i32::try_from(*number).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Size;

    use super::{
        Dial, Knob, Mode, Packing, Rate, Tint, form_of, format_of, knob_of, knobs, modes_of,
        turned, values_of,
    };
    use crate::pod::{Field, How, Pod};

    const SIZE: Size = Size {
        width: 640,
        height: 480,
    };
    const THIRTY: Rate = Rate {
        count: 30,
        seconds: 1,
    };

    fn object(fields: Vec<Field>) -> Pod {
        Pod::Object {
            kind: 0x40003,
            id: 3,
            fields,
        }
    }

    fn said_of(kind: u32, pixel: Option<u32>, size: Pod, rate: Pod) -> Pod {
        let mut fields = vec![
            Field::new(1, Pod::Id(2)),
            Field::new(2, Pod::Id(kind)),
            Field::new(0x20003, size),
            Field::new(0x20004, rate),
        ];

        fields.extend(pixel.map(|pixel| Field::new(0x20001, Pod::Id(pixel))));
        object(fields)
    }

    #[test]
    fn every_size_a_camera_names_goes_with_every_rate_it_names_for_it() {
        let rates = Pod::Choice(
            How::Any,
            [30, 30, 15].map(|count| Pod::Fraction(count, 1)).to_vec(),
        );
        let modes = modes_of(&said_of(1, Some(4), Pod::Rectangle(640, 480), rates));

        assert_eq!(
            modes,
            [30, 15].map(|count| Mode {
                packing: Packing::Yuy2,
                size: SIZE,
                rate: Rate { count, seconds: 1 },
            })
        );
    }

    #[test]
    fn a_rate_is_rounded_to_whole_pictures_however_large_its_numbers_are() {
        for (count, seconds, a_second) in [
            (30_000, 1001, 30),
            (u32::MAX, 1, u32::MAX),
            (u32::MAX, u32::MAX, 1),
            (u32::MAX, 2, 1 << 31),
            (1, u32::MAX, 0),
            (30, 0, 0),
        ] {
            assert_eq!(Rate { count, seconds }.a_second(), a_second);
        }
    }

    #[test]
    fn a_camera_that_takes_any_size_between_two_offers_the_preferred_and_the_largest() {
        let sizes = Pod::Choice(
            How::Step,
            [(640, 480), (16, 16), (1920, 1080), (8, 8)]
                .map(|(width, height)| Pod::Rectangle(width, height))
                .to_vec(),
        );
        let modes = modes_of(&said_of(0x20002, None, sizes, Pod::Fraction(30, 1)));
        let sizes: Vec<_> = modes.iter().map(|mode| mode.size.width).collect();

        assert_eq!(sizes, [640, 1920]);
        assert!(modes.iter().all(|mode| mode.packing == Packing::Mjpeg));
    }

    #[test]
    fn what_is_not_a_picture_we_read_is_left_out() {
        for param in [
            said_of(1, Some(8), Pod::Rectangle(640, 480), Pod::Fraction(30, 1)),
            said_of(
                0x20001,
                None,
                Pod::Rectangle(640, 480),
                Pod::Fraction(30, 1),
            ),
            said_of(1, Some(4), Pod::Rectangle(0, 480), Pod::Fraction(30, 1)),
            said_of(1, Some(4), Pod::Rectangle(640, 480), Pod::Fraction(0, 1)),
            Pod::None,
        ] {
            assert!(modes_of(&param).is_empty(), "{param:?}");
        }
    }

    #[test]
    fn a_format_that_is_written_is_agreed_on_as_it_was_meant() {
        let mode = Mode {
            packing: Packing::Nv12,
            size: SIZE,
            rate: THIRTY,
        };
        let tint = Tint {
            is_full_range: true,
            is_bt709: true,
        };

        let form = form_of(&format_of(&mode, Some(tint))).unwrap();
        let untold = form_of(&format_of(&mode, None)).unwrap();

        assert_eq!((form.mode, form.tint), (mode, tint));
        assert_eq!(untold.tint, Tint::default());
    }

    #[test]
    fn what_can_be_turned_is_read_with_its_ends_and_its_usual_value() {
        let range = object(vec![
            Field::new(1, Pod::Id(knobs::BRIGHTNESS)),
            Field::new(
                3,
                Pod::Choice(How::Step, [128, 0, 255, 1].map(Pod::Int).to_vec()),
            ),
        ]);
        let switch = object(vec![
            Field::new(1, Pod::Id(knobs::AUTOMATIC_FOCUS)),
            Field::new(3, Pod::Bool(true)),
        ]);
        let choice = object(vec![
            Field::new(1, Pod::Id(knobs::EXPOSURE_HOW)),
            Field::new(3, Pod::Choice(How::Any, [3, 1, 3].map(Pod::Int).to_vec())),
        ]);
        let flat = object(vec![
            Field::new(1, Pod::Id(knobs::WARMTH)),
            Field::new(3, Pod::Choice(How::Range, [5, 5, 5].map(Pod::Int).to_vec())),
        ]);

        assert_eq!(
            knob_of(&range),
            Some(Knob {
                id: knobs::BRIGHTNESS,
                dial: Dial::Range {
                    least: 0,
                    most: 255,
                    step: 1
                },
                usual: 128,
            })
        );
        assert_eq!(knob_of(&switch).unwrap().dial, Dial::Switch);
        assert_eq!(knob_of(&choice).unwrap().dial, Dial::Choice(vec![1, 3]));
        assert_eq!(knob_of(&flat), None);
    }

    #[test]
    fn a_knob_is_turned_by_the_kind_of_value_it_takes() {
        let knob = Knob {
            id: knobs::AUTOMATIC_WARMTH,
            dial: Dial::Switch,
            usual: 1,
        };
        let said = turned(&knob, 0);

        assert_eq!(
            said.field(knobs::AUTOMATIC_WARMTH).unwrap().pod,
            Pod::Bool(false)
        );
        assert_eq!(values_of(&said), [(knobs::AUTOMATIC_WARMTH, 0)]);
    }
}
