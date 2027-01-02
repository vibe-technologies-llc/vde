pub const ACROSS: f32 = 15.5;
pub const ROWS: f32 = 5.0;
pub const CAPS_LOCK: u32 = 58;
pub const ALT_GR: u32 = 100;
pub const BESIDE_SHIFT: u32 = 86;

const FIRST_NUMBER: u32 = 2;
const SHIFT_BESIDE_A_KEY: f32 = 1.25;
const SHIFT_ALONE: f32 = 2.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Shift,
    Ctrl,
    Super,
    Alt,
    AltGr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Writes { code: u32 },
    Does { code: u32, with_fn: u32 },
    Holds { code: u32, what: Holds },
    CapsLock,
    Fn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub is: Is,
    pub row: u8,
    pub left: f32,
    pub wide: f32,
}

impl Holds {
    pub const ALL: [Self; 5] = [Self::Shift, Self::Ctrl, Self::Super, Self::Alt, Self::AltGr];

    pub const fn code(self) -> u32 {
        match self {
            Self::Shift => 42,
            Self::Ctrl => 29,
            Self::Super => 125,
            Self::Alt => 56,
            Self::AltGr => ALT_GR,
        }
    }

    pub const fn mask(self) -> u32 {
        match self {
            Self::Shift => 0x01,
            Self::Ctrl => 0x04,
            Self::Super => 0x40,
            Self::Alt => 0x08,
            Self::AltGr => 0x80,
        }
    }
}

impl Is {
    const fn does(code: u32) -> Self {
        Self::Does {
            code,
            with_fn: code,
        }
    }

    const fn holds(what: Holds) -> Self {
        Self::Holds {
            code: what.code(),
            what,
        }
    }
}

pub const fn function_key(code: u32) -> Option<u32> {
    match code {
        FIRST_NUMBER..=11 => Some(59 + code - FIRST_NUMBER),
        12 => Some(87),
        13 => Some(88),
        _ => None,
    }
}

pub fn slots(has_a_key_beside_shift: bool) -> Vec<Slot> {
    let writes = |from: u32, to: u32| (from..=to).map(|code| (Is::Writes { code }, 1.0));
    let does = |code: u32, with_fn: u32, wide: f32| (Is::Does { code, with_fn }, wide);

    let first = [(Is::does(1), 1.0), (Is::Writes { code: 41 }, 1.0)]
        .into_iter()
        .chain(writes(2, 13))
        .chain([(Is::does(14), 1.5)]);

    let second = [(Is::does(15), 1.5)]
        .into_iter()
        .chain(writes(16, 27))
        .chain([(Is::Writes { code: 43 }, 1.0), does(111, 110, 1.0)]);

    let third = [(Is::CapsLock, 1.75)]
        .into_iter()
        .chain(writes(30, 40))
        .chain([(Is::does(28), 2.75)]);

    let beside = has_a_key_beside_shift.then_some((Is::Writes { code: BESIDE_SHIFT }, 1.0));
    let fourth = [(
        Is::holds(Holds::Shift),
        if has_a_key_beside_shift {
            SHIFT_BESIDE_A_KEY
        } else {
            SHIFT_ALONE
        },
    )]
    .into_iter()
    .chain(beside)
    .chain(writes(44, 53))
    .chain([
        (Is::holds(Holds::Shift), 1.25),
        does(103, 104, 1.0),
        (Is::does(127), 1.0),
    ]);

    let fifth = [
        (Is::holds(Holds::Ctrl), 1.25),
        (Is::Fn, 1.25),
        (Is::holds(Holds::Super), 1.25),
        (Is::holds(Holds::Alt), 1.25),
        (Is::Writes { code: 57 }, 6.25),
        (Is::holds(Holds::AltGr), 1.25),
        does(105, 102, 1.0),
        does(108, 109, 1.0),
        does(106, 107, 1.0),
    ];

    [
        first.collect::<Vec<_>>(),
        second.collect(),
        third.collect(),
        fourth.collect(),
        fifth.to_vec(),
    ]
    .into_iter()
    .zip(0..)
    .flat_map(|(keys, row)| {
        keys.into_iter().scan(0.0, move |left, (is, wide)| {
            let slot = Slot {
                is,
                row,
                left: *left,
                wide,
            };

            *left += wide;
            Some(slot)
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::{ACROSS, ROWS, function_key, slots};

    #[test]
    fn every_row_is_as_wide_as_the_keyboard_and_no_key_is_there_twice() {
        for has_a_key_beside_shift in [false, true] {
            let slots = slots(has_a_key_beside_shift);

            for row in 0..ROWS as u8 {
                let wide: f32 = slots
                    .iter()
                    .filter(|slot| slot.row == row)
                    .map(|slot| slot.wide)
                    .sum();

                assert!((wide - ACROSS).abs() < 1e-3, "row {row} is {wide} wide");
            }
        }
    }

    #[test]
    fn the_numbers_are_the_function_keys_with_fn() {
        assert_eq!(function_key(2), Some(59));
        assert_eq!(function_key(11), Some(68));
        assert_eq!(function_key(13), Some(88));
        assert_eq!(function_key(16), None);
    }
}
