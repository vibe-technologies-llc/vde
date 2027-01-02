use vde_tether::{Known, Powers, Settings, Text, words};

use crate::ids::ComputerId;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, uniffi::Enum)]
pub enum Kind {
    Phone,
    Tablet,
    Computer,
    Laptop,
    Unknown,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, uniffi::Enum)]
pub enum Power {
    SendFiles,
    OpenLinks,
    SetClipboard,
    ShowNotices,
    ActOnNotices,
    ShowPlaying,
    ControlPlaying,
    ShowBattery,
    Ring,
    Steer,
    PauseForCalls,
    BrowseFiles,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PhoneSettings {
    pub name: String,
    pub kind: Kind,
    pub system: String,
    pub app_version: String,
    pub can: Vec<Power>,
    pub may_at_first: Vec<Power>,
    pub searches_by_itself: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Computer {
    pub id: ComputerId,
    pub name: String,
    pub kind: Kind,
    pub system: String,
    pub vde_version: String,
    pub can: Vec<Power>,
    pub allows: Vec<Power>,
    pub may: Vec<Power>,
    pub typed_places: Vec<String>,
}

impl From<Kind> for words::Kind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Phone => Self::Phone,
            Kind::Tablet => Self::Tablet,
            Kind::Computer => Self::Computer,
            Kind::Laptop => Self::Laptop,
            Kind::Unknown => Self::Unknown,
        }
    }
}

impl From<words::Kind> for Kind {
    fn from(kind: words::Kind) -> Self {
        match kind {
            words::Kind::Phone => Self::Phone,
            words::Kind::Tablet => Self::Tablet,
            words::Kind::Computer => Self::Computer,
            words::Kind::Laptop => Self::Laptop,
            words::Kind::Unknown => Self::Unknown,
        }
    }
}

macro_rules! the_same_powers {
    ($($power:ident),* $(,)?) => {
        impl From<Power> for vde_tether::Power {
            fn from(power: Power) -> Self {
                match power {
                    $(Power::$power => Self::$power,)*
                }
            }
        }

        impl From<vde_tether::Power> for Power {
            fn from(power: vde_tether::Power) -> Self {
                match power {
                    $(vde_tether::Power::$power => Self::$power,)*
                }
            }
        }
    };
}

the_same_powers!(
    SendFiles,
    OpenLinks,
    SetClipboard,
    ShowNotices,
    ActOnNotices,
    ShowPlaying,
    ControlPlaying,
    ShowBattery,
    Ring,
    Steer,
    PauseForCalls,
    BrowseFiles,
);

pub(crate) fn together(powers: &[Power]) -> Powers {
    powers.iter().copied().map(Into::into).collect()
}

fn each(powers: Powers) -> Vec<Power> {
    powers.each().map(Into::into).collect()
}

impl From<&Known> for Computer {
    fn from(known: &Known) -> Self {
        Self {
            id: known.key.into(),
            name: known.name.as_str().to_owned(),
            kind: known.kind.into(),
            system: known.system.as_str().to_owned(),
            vde_version: known.version.as_str().to_owned(),
            can: each(known.can),
            allows: each(known.allows),
            may: each(known.may),
            typed_places: known
                .typed
                .iter()
                .map(|typed| typed.as_str().to_owned())
                .collect(),
        }
    }
}

impl From<PhoneSettings> for Settings {
    fn from(said: PhoneSettings) -> Self {
        Self {
            system: Text::cut(&said.system),
            version: Text::cut(&said.app_version),
            can: together(&said.can),
            may: together(&said.may_at_first),
            is_on_the_network: said.searches_by_itself,
            ..Self::new(&said.name, said.kind.into())
        }
    }
}
