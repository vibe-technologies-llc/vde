use vde_stream::{Dial, Knob, knobs};
use vde_toolkit::widgets::Number;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Brightness,
    Exposure,
    Warmth,
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByItself {
    pub id: u32,
    pub is_on: bool,
    pub on: i32,
    pub off: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub sort: Sort,
    pub id: u32,
    pub dial: Dial,
    pub usual: i32,
    pub value: i32,
    pub number: Number,
    pub by_itself: Option<ByItself>,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::Brightness, Self::Exposure, Self::Warmth, Self::Focus];

    pub const fn id(self) -> u32 {
        match self {
            Self::Brightness => knobs::BRIGHTNESS,
            Self::Exposure => knobs::EXPOSURE,
            Self::Warmth => knobs::WARMTH,
            Self::Focus => knobs::FOCUS,
        }
    }

    pub const fn by_itself(self) -> Option<u32> {
        match self {
            Self::Brightness => None,
            Self::Exposure => Some(knobs::EXPOSURE_HOW),
            Self::Warmth => Some(knobs::AUTOMATIC_WARMTH),
            Self::Focus => Some(knobs::AUTOMATIC_FOCUS),
        }
    }

    pub const fn leaf(self) -> &'static str {
        match self {
            Self::Brightness => "brightness",
            Self::Exposure => "exposure",
            Self::Warmth => "white balance",
            Self::Focus => "focus",
        }
    }

    pub fn of_the_leaf(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.leaf() == name)
    }

    pub fn that_turns(id: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.id() == id)
    }
}

impl ByItself {
    fn of((knob, value): &(Knob, i32)) -> Option<Self> {
        const APERTURE: i32 = 3;
        const WHOLLY: i32 = 0;
        const BY_HAND: i32 = 1;

        match &knob.dial {
            Dial::Switch => Some(Self {
                id: knob.id,
                is_on: *value != 0,
                on: 1,
                off: 0,
            }),

            Dial::Choice(choices) => Some(Self {
                id: knob.id,
                is_on: *value != BY_HAND,
                on: [APERTURE, WHOLLY]
                    .into_iter()
                    .find(|choice| choices.contains(choice))?,
                off: BY_HAND,
            }),

            Dial::Range { .. } => None,
        }
    }
}

impl Control {
    pub fn of(sort: Sort, dials: &[(Knob, i32)]) -> Option<Self> {
        let dial = |id| dials.iter().find(|(knob, _)| knob.id == id);
        let (knob, value) = dial(sort.id())?;

        Some(Self {
            sort,
            id: knob.id,
            dial: knob.dial.clone(),
            usual: knob.usual,
            value: *value,
            number: share_of(&knob.dial, *value)?,
            by_itself: sort.by_itself().and_then(dial).and_then(ByItself::of),
        })
    }

    pub fn is_by_itself(&self) -> bool {
        self.by_itself.is_some_and(|by_itself| by_itself.is_on)
    }

    pub fn share(&self) -> f64 {
        self.number.value
    }

    pub fn away_from_the_usual(&self) -> f64 {
        let usual = share_of(&self.dial, self.usual).map_or(0.5, |number| number.value);
        let by = self.share() - usual;

        let reach = if by < 0.0 { usual } else { 1.0 - usual };

        if reach > 0.0 { by / reach } else { 0.0 }
    }
}

pub fn share_of(dial: &Dial, value: i32) -> Option<Number> {
    let Dial::Range { least, most, step } = *dial else {
        return None;
    };

    let reach = f64::from(most) - f64::from(least);

    (reach > 0.0).then(|| Number {
        value: (f64::from(value) - f64::from(least)) / reach,
        least: 0.0,
        most: 1.0,
        step: (f64::from(step.max(1)) / reach).max(0.01),
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    })
}

pub fn turned_to(dial: &Dial, share: f64) -> i32 {
    match *dial {
        Dial::Range { least, most, .. } => {
            let (least, most) = (f64::from(least), f64::from(most));

            (least + share * (most - least)).round() as i32
        }

        Dial::Switch | Dial::Choice(_) => share.round() as i32,
    }
}

#[cfg(test)]
mod tests {
    use vde_stream::{Dial, Knob, knobs};

    use super::{Control, Sort, share_of, turned_to};

    fn range(id: u32, usual: i32, value: i32) -> (Knob, i32) {
        let dial = Dial::Range {
            least: 0,
            most: 200,
            step: 1,
        };

        (Knob { id, dial, usual }, value)
    }

    #[test]
    fn a_dial_of_the_camera_is_told_in_percent_and_turned_to_the_same_place() {
        let dial = Dial::Range {
            least: -64,
            most: 64,
            step: 1,
        };

        for (value, share) in [(-64, 0.0), (0, 0.5), (64, 1.0)] {
            let told = share_of(&dial, value).unwrap().value;

            assert!((told - share).abs() < f64::EPSILON);
            assert_eq!(turned_to(&dial, told), value);
        }
    }

    #[test]
    fn the_exposure_is_told_from_where_it_usually_stands_in_both_directions() {
        for (value, told) in [(0, -1.0), (25, -0.5), (50, 0.0), (125, 0.5), (200, 1.0)] {
            let dials = [range(knobs::EXPOSURE, 50, value)];
            let control = Control::of(Sort::Exposure, &dials).unwrap();

            assert!((control.away_from_the_usual() - told).abs() < 1e-9);
        }
    }

    #[test]
    fn what_a_camera_sets_by_itself_is_known_whether_it_is_a_switch_or_a_choice() {
        let dials = [
            range(knobs::EXPOSURE, 50, 50),
            (
                Knob {
                    id: knobs::EXPOSURE_HOW,
                    dial: Dial::Choice(vec![1, 3]),
                    usual: 3,
                },
                1,
            ),
            range(knobs::FOCUS, 50, 50),
            (
                Knob {
                    id: knobs::AUTOMATIC_FOCUS,
                    dial: Dial::Switch,
                    usual: 1,
                },
                1,
            ),
        ];
        let exposure = Control::of(Sort::Exposure, &dials).unwrap();
        let focus = Control::of(Sort::Focus, &dials).unwrap();

        assert!(!exposure.is_by_itself());
        assert_eq!(exposure.by_itself.unwrap().on, 3);
        assert!(focus.is_by_itself());
        assert_eq!(Control::of(Sort::Warmth, &dials), None);
    }
}
