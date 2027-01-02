use crate::packet::{
    ADAPTING_VOLUME, ADAPTIVE_STRENGTH, ALLOWS_OFF, CONVERSATION_AWARENESS, IS_NO, IS_YES,
    LONG_PRESS, MODE, ONE_BUD_CANCELLING,
};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    Mode(Mode),
    AdaptiveStrength(u8),
    ConversationAwareness(bool),
    OneBudCancelling(bool),
    OffAllowed(bool),
    LongPress(Vec<Mode>),
    AdaptingVolume(bool),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    pub adaptive_strength: Option<u8>,
    pub conversation_awareness: Option<bool>,
    pub one_bud_cancelling: Option<bool>,
    pub off_allowed: Option<bool>,
    pub long_press: Option<Vec<Mode>>,
    pub adapting_volume: Option<bool>,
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
    pub controls: Controls,
    pub is_speaking: bool,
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

impl Mode {
    const fn bit(self) -> u8 {
        match self {
            Self::Off => 0x01,
            Self::NoiseCancellation => 0x02,
            Self::Transparency => 0x04,
            Self::Adaptive => 0x08,
        }
    }
}

impl Control {
    const STRONGEST: u8 = 100;

    pub const fn identifier(&self) -> u8 {
        match self {
            Self::Mode(_) => MODE,
            Self::AdaptiveStrength(_) => ADAPTIVE_STRENGTH,
            Self::ConversationAwareness(_) => CONVERSATION_AWARENESS,
            Self::OneBudCancelling(_) => ONE_BUD_CANCELLING,
            Self::OffAllowed(_) => ALLOWS_OFF,
            Self::LongPress(_) => LONG_PRESS,
            Self::AdaptingVolume(_) => ADAPTING_VOLUME,
        }
    }

    pub fn value(&self) -> u8 {
        let told = |is_on: bool| if is_on { IS_YES } else { IS_NO };

        match self {
            Self::Mode(mode) => mode.byte(),
            Self::AdaptiveStrength(strength) => *strength,
            Self::ConversationAwareness(is_on)
            | Self::OneBudCancelling(is_on)
            | Self::OffAllowed(is_on)
            | Self::AdaptingVolume(is_on) => told(*is_on),
            Self::LongPress(modes) => modes.iter().fold(0, |mask, mode| mask | mode.bit()),
        }
    }

    pub fn read(identifier: u8, value: u8) -> Option<Self> {
        let flag = || match value {
            IS_YES => Some(true),
            IS_NO => Some(false),
            _ => None,
        };

        match identifier {
            MODE => Mode::of(value).map(Self::Mode),

            ADAPTIVE_STRENGTH => {
                (value <= Self::STRONGEST).then_some(Self::AdaptiveStrength(value))
            }

            CONVERSATION_AWARENESS => flag().map(Self::ConversationAwareness),
            ONE_BUD_CANCELLING => flag().map(Self::OneBudCancelling),
            ALLOWS_OFF => flag().map(Self::OffAllowed),
            ADAPTING_VOLUME => flag().map(Self::AdaptingVolume),

            LONG_PRESS => {
                let modes: Vec<Mode> = Mode::ALL
                    .into_iter()
                    .filter(|mode| value & mode.bit() != 0)
                    .collect();
                let every = Mode::ALL
                    .into_iter()
                    .fold(0, |mask, mode| mask | mode.bit());

                (!modes.is_empty() && value & !every == 0).then_some(Self::LongPress(modes))
            }

            _ => None,
        }
    }
}

impl Controls {
    pub fn take(&mut self, control: Control) {
        match control {
            Control::Mode(_) => {}
            Control::AdaptiveStrength(strength) => self.adaptive_strength = Some(strength),
            Control::ConversationAwareness(is_on) => self.conversation_awareness = Some(is_on),
            Control::OneBudCancelling(is_on) => self.one_bud_cancelling = Some(is_on),
            Control::OffAllowed(is_on) => self.off_allowed = Some(is_on),
            Control::LongPress(modes) => self.long_press = Some(modes),
            Control::AdaptingVolume(is_on) => self.adapting_volume = Some(is_on),
        }
    }

    pub fn all(&self) -> Vec<Control> {
        [
            self.adaptive_strength.map(Control::AdaptiveStrength),
            self.conversation_awareness
                .map(Control::ConversationAwareness),
            self.one_bud_cancelling.map(Control::OneBudCancelling),
            self.off_allowed.map(Control::OffAllowed),
            self.long_press.clone().map(Control::LongPress),
            self.adapting_volume.map(Control::AdaptingVolume),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
