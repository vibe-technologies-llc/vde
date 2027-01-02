use std::{fmt, ops::BitOr};

use crate::{
    Garbled,
    coding::{Field, Value, Writer},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[repr(u8)]
pub enum Power {
    SendFiles = 0,
    OpenLinks = 1,
    SetClipboard = 2,
    ShowNotices = 3,
    ActOnNotices = 4,
    ShowPlaying = 5,
    ControlPlaying = 6,
    ShowBattery = 7,
    Ring = 8,
    Steer = 9,
    PauseForCalls = 10,
    BrowseFiles = 11,
}

#[derive(Clone, Copy, Default, Hash, PartialEq, Eq)]
pub struct Powers(u64);

impl Power {
    pub const ALL: [Self; 12] = [
        Self::SendFiles,
        Self::OpenLinks,
        Self::SetClipboard,
        Self::ShowNotices,
        Self::ActOnNotices,
        Self::ShowPlaying,
        Self::ControlPlaying,
        Self::ShowBattery,
        Self::Ring,
        Self::Steer,
        Self::PauseForCalls,
        Self::BrowseFiles,
    ];

    const fn bit(self) -> u64 {
        1 << self as u8
    }
}

impl Powers {
    pub const NONE: Self = Self(0);

    pub fn all() -> Self {
        Power::ALL.into_iter().collect()
    }

    pub const fn has(self, power: Power) -> bool {
        self.0 & power.bit() != 0
    }

    #[must_use]
    pub const fn with(self, power: Power) -> Self {
        Self(self.0 | power.bit())
    }

    #[must_use]
    pub const fn without(self, power: Power) -> Self {
        Self(self.0 & !power.bit())
    }

    pub fn each(self) -> impl Iterator<Item = Power> {
        Power::ALL.into_iter().filter(move |power| self.has(*power))
    }
}

impl FromIterator<Power> for Powers {
    fn from_iter<T: IntoIterator<Item = Power>>(powers: T) -> Self {
        powers.into_iter().fold(Self::NONE, Self::with)
    }
}

impl BitOr<Power> for Powers {
    type Output = Self;

    fn bitor(self, power: Power) -> Self {
        self.with(power)
    }
}

impl fmt::Debug for Powers {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_set().entries(self.each()).finish()
    }
}

impl Field for Powers {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.number(field, self.0);
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        *held = Some(Self(value.number(field)?));
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

#[cfg(test)]
mod tests {
    use super::{Power, Powers};

    #[test]
    fn a_power_is_given_and_taken_alone() {
        let powers = Powers::NONE | Power::Ring | Power::SendFiles;

        assert!(powers.has(Power::Ring));
        assert!(!powers.without(Power::Ring).has(Power::Ring));
        assert!(powers.without(Power::Ring).has(Power::SendFiles));
        assert_eq!(Powers::all().each().count(), Power::ALL.len());
    }
}
