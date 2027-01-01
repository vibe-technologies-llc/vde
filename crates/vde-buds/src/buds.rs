#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Left,
    Right,
    Case,
    Whole,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Place {
    InEar,
    OutOfEar,
    InCase,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Mode {
    Off,
    NoiseCancellation,
    Transparency,
    Adaptive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    pub part: Part,
    pub share: u8,
    pub is_charging: bool,
    pub place: Option<Place>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Buds {
    pub charges: Vec<Charge>,
    pub mode: Option<Mode>,
    pub modes: Vec<Mode>,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Case, Self::Whole];

    pub const fn byte(self) -> u8 {
        match self {
            Self::Whole => 0x01,
            Self::Right => 0x02,
            Self::Left => 0x04,
            Self::Case => 0x08,
        }
    }

    pub fn of(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.byte() == byte)
    }

    pub const fn is_a_bud(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

impl Place {
    pub const ALL: [Self; 3] = [Self::InEar, Self::OutOfEar, Self::InCase];

    pub const fn byte(self) -> u8 {
        match self {
            Self::InEar => 0x00,
            Self::OutOfEar => 0x01,
            Self::InCase => 0x02,
        }
    }

    pub fn of(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.byte() == byte)
    }
}

impl Mode {
    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::NoiseCancellation,
        Self::Transparency,
        Self::Adaptive,
    ];

    pub const fn byte(self) -> u8 {
        match self {
            Self::Off => 0x01,
            Self::NoiseCancellation => 0x02,
            Self::Transparency => 0x03,
            Self::Adaptive => 0x04,
        }
    }

    pub fn of(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.byte() == byte)
    }
}
