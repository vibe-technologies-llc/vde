use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    administrator::Administrator,
    protocols::{Offered, PROTOCOLS},
    words,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Power {
    Clipboard,
    Windows,
    ControlWindows,
    Desktops,
    Overlay,
    Lock,
    Screens,
    Headset,
    InputMethod,
    Typing,
    DesktopKeys,
    HoldPointer,
    KeepAwake,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Strangers {
    #[default]
    Refused,
    Allowed,
    Asked,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Powers {
    pub unknown: Strangers,
    pub programs: BTreeMap<String, BTreeMap<Power, bool>>,
}

impl Power {
    pub const ALL: [Self; 13] = [
        Self::Clipboard,
        Self::Windows,
        Self::ControlWindows,
        Self::Desktops,
        Self::Overlay,
        Self::Lock,
        Self::Screens,
        Self::Headset,
        Self::InputMethod,
        Self::Typing,
        Self::DesktopKeys,
        Self::HoldPointer,
        Self::KeepAwake,
    ];

    pub fn behind(interface: &str) -> Option<Self> {
        Some(match interface {
            "ext_data_control_manager_v1" | "zwlr_data_control_manager_v1" => Self::Clipboard,
            "ext_foreign_toplevel_list_v1" => Self::Windows,
            "zwlr_foreign_toplevel_manager_v1" => Self::ControlWindows,
            "ext_workspace_manager_v1" => Self::Desktops,
            "zwlr_layer_shell_v1" => Self::Overlay,
            "ext_session_lock_manager_v1" => Self::Lock,
            "zwlr_output_manager_v1"
            | "zwlr_output_power_manager_v1"
            | "zwlr_gamma_control_manager_v1" => Self::Screens,
            "wp_drm_lease_device_v1" => Self::Headset,
            "zwp_input_method_manager_v2" => Self::InputMethod,
            "zwlr_virtual_pointer_manager_v1" | "zwp_virtual_keyboard_manager_v1" => Self::Typing,
            "zwp_keyboard_shortcuts_inhibit_manager_v1" => Self::DesktopKeys,
            "wp_pointer_warp_v1" | "zwp_pointer_constraints_v1" => Self::HoldPointer,
            "zwp_idle_inhibit_manager_v1" => Self::KeepAwake,
            _ => return None,
        })
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Clipboard => "clipboard",
            Self::Windows => "windows",
            Self::ControlWindows => "control-windows",
            Self::Desktops => "desktops",
            Self::Overlay => "overlay",
            Self::Lock => "lock",
            Self::Screens => "screens",
            Self::Headset => "headset",
            Self::InputMethod => "input-method",
            Self::Typing => "typing",
            Self::DesktopKeys => "desktop-keys",
            Self::HoldPointer => "hold-pointer",
            Self::KeepAwake => "keep-awake",
        }
    }

    pub fn called(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|power| power.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Clipboard => words::power_clipboard(),
            Self::Windows => words::power_windows(),
            Self::ControlWindows => words::power_control_windows(),
            Self::Desktops => words::power_desktops(),
            Self::Overlay => words::power_overlay(),
            Self::Lock => words::power_lock(),
            Self::Screens => words::power_screens(),
            Self::Headset => words::power_headset(),
            Self::InputMethod => words::power_input_method(),
            Self::Typing => words::power_typing(),
            Self::DesktopKeys => words::power_desktop_keys(),
            Self::HoldPointer => words::power_hold_pointer(),
            Self::KeepAwake => words::power_keep_awake(),
        }
    }

    pub const fn is_usual(self) -> bool {
        matches!(
            self,
            Self::DesktopKeys | Self::HoldPointer | Self::KeepAwake
        )
    }
}

impl Administrator {
    pub fn forbids(&self, power: Power) -> bool {
        PROTOCOLS
            .iter()
            .filter(|protocol| Power::behind(protocol.interface) == Some(power))
            .all(|protocol| self.offered(protocol) == Offered::Nobody)
    }
}

impl Powers {
    pub fn said_of(&self, program: &str, power: Power) -> Option<bool> {
        self.programs.get(program)?.get(&power).copied()
    }

    pub fn say(&mut self, program: &str, power: Power, may: bool) {
        self.programs
            .entry(program.to_owned())
            .or_default()
            .insert(power, may);
    }

    pub fn forget(&mut self, program: &str, power: Power) {
        if let Some(said) = self.programs.get_mut(program) {
            said.remove(&power);
        }

        self.programs.retain(|_, said| !said.is_empty());
    }

    pub fn allow(&self, program: Option<&str>, power: Power) -> bool {
        program
            .and_then(|program| self.said_of(program, power))
            .unwrap_or(power.is_usual() || self.unknown == Strangers::Allowed)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Power, Powers, Strangers};
    use crate::{
        administrator::Administrator,
        protocols::{Kind, Offered, PROTOCOLS},
    };

    const BAR: &str = "/usr/bin/bar";

    #[test]
    fn every_power_has_a_key_a_name_and_a_protocol_of_its_own() {
        let keys: BTreeSet<_> = Power::ALL.map(Power::key).into();
        let names: BTreeSet<_> = Power::ALL.map(Power::name).into();
        let behind: BTreeSet<_> = PROTOCOLS
            .iter()
            .filter_map(|protocol| Power::behind(protocol.interface))
            .collect();

        assert_eq!(keys.len(), Power::ALL.len());
        assert_eq!(names.len(), Power::ALL.len());
        assert_eq!(behind, Power::ALL.into());

        for power in Power::ALL {
            assert_eq!(Power::called(power.key()), Some(power));
        }
    }

    #[test]
    fn what_a_sandbox_never_has_is_a_power_unless_the_screen_is_seen_by_it() {
        for protocol in PROTOCOLS {
            let sees = ["capture", "screencopy"]
                .iter()
                .any(|word| protocol.interface.contains(word));
            let is_unusual =
                Power::behind(protocol.interface).is_some_and(|power| !power.is_usual());

            assert_eq!(
                is_unusual,
                protocol.kind == Kind::Power && !sees,
                "{}",
                protocol.interface
            );
        }
    }

    #[test]
    fn what_nobody_said_is_refused_unless_it_is_usual() {
        let mut powers = Powers::default();

        assert!(!powers.allow(Some(BAR), Power::Overlay));
        assert!(!powers.allow(None, Power::Overlay));
        assert!(powers.allow(Some(BAR), Power::KeepAwake));

        powers.say(BAR, Power::Overlay, true);
        powers.say(BAR, Power::KeepAwake, false);

        assert!(powers.allow(Some(BAR), Power::Overlay));
        assert!(!powers.allow(Some(BAR), Power::Clipboard));
        assert!(!powers.allow(Some("/usr/bin/other"), Power::Overlay));
        assert!(!powers.allow(Some(BAR), Power::KeepAwake));

        powers.unknown = Strangers::Allowed;
        powers.say(BAR, Power::Lock, false);

        assert!(powers.allow(None, Power::Overlay));
        assert!(!powers.allow(Some(BAR), Power::Lock));

        powers.unknown = Strangers::Asked;

        assert!(!powers.allow(Some(BAR), Power::Clipboard));
        assert!(powers.allow(Some(BAR), Power::Overlay));
    }

    #[test]
    fn a_power_is_forbidden_once_the_administrator_leaves_no_way_to_it() {
        let ruled = |interfaces: &[&str]| {
            Administrator::Ruled(
                interfaces
                    .iter()
                    .map(|interface| ((*interface).to_owned(), Offered::Nobody))
                    .collect(),
            )
        };
        let half = ruled(&["ext_data_control_manager_v1"]);
        let whole = ruled(&[
            "ext_data_control_manager_v1",
            "zwlr_data_control_manager_v1",
        ]);

        assert!(!Administrator::Silent.forbids(Power::Clipboard));
        assert!(!half.forbids(Power::Clipboard));
        assert!(whole.forbids(Power::Clipboard));
        assert!(!whole.forbids(Power::Overlay));
    }

    #[test]
    fn what_is_forgotten_leaves_nothing_behind() {
        let mut powers = Powers::default();

        powers.say(BAR, Power::Overlay, true);
        powers.forget(BAR, Power::Overlay);

        assert_eq!(powers, Powers::default());
    }
}
