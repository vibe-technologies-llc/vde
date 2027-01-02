use crate::words;

type Said = fn() -> &'static str;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Appearance,
    Panel,
    Quick,
    Start,
    Windows,
    WindowRules,
    Animations,
    Notifications,
    Screens,
    Sound,
    Keyboard,
    Pointing,
    Gamepad,
    Macros,
    Printers,
    Bluetooth,
    Phones,
    Network,
    Vpn,
    Security,
    SystemSecurity,
    Pictures,
    Rest,
    People,
    DateAndTime,
    Language,
    Ease,
    Beginning,
    Defaults,
    Shortcuts,
    About,
}

impl Page {
    pub const GROUPS: [(Said, &[Self]); 4] = [
        (
            words::group_connections,
            &[Self::Network, Self::Vpn, Self::Bluetooth, Self::Phones],
        ),
        (
            words::group_devices,
            &[
                Self::Screens,
                Self::Sound,
                Self::Keyboard,
                Self::Pointing,
                Self::Gamepad,
                Self::Macros,
                Self::Printers,
            ],
        ),
        (
            words::group_desktop,
            &[
                Self::Appearance,
                Self::Panel,
                Self::Quick,
                Self::Start,
                Self::Windows,
                Self::WindowRules,
                Self::Notifications,
                Self::Pictures,
                Self::Animations,
            ],
        ),
        (
            words::group_system,
            &[
                Self::Rest,
                Self::Security,
                Self::SystemSecurity,
                Self::People,
                Self::Ease,
                Self::Defaults,
                Self::Beginning,
                Self::DateAndTime,
                Self::Language,
                Self::Shortcuts,
                Self::About,
            ],
        ),
    ];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::GROUPS
            .into_iter()
            .flat_map(|(_, pages)| pages)
            .copied()
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::all()
            .find(|page| page.id() == name)
            .or_else(|| Self::all().find(|page| page.name() == name))
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Panel => "Panel",
            Self::Quick => "Quick settings",
            Self::Start => "Start menu",
            Self::Windows => "Windows",
            Self::WindowRules => "Window rules",
            Self::Animations => "Animations",
            Self::Notifications => "Notifications",
            Self::Pictures => "Screenshots",
            Self::Screens => "Screens",
            Self::Sound => "Sound",
            Self::Keyboard => "Keyboard",
            Self::Pointing => "Mouse and touchpad",
            Self::Gamepad => "Gamepad",
            Self::Macros => "Macros",
            Self::Printers => "Printers",
            Self::Bluetooth => "Bluetooth",
            Self::Phones => "Phones and PCs",
            Self::Network => "Network",
            Self::Vpn => "VPN",
            Self::Security => "Security",
            Self::SystemSecurity => "System security",
            Self::Rest => "Power and lock",
            Self::People => "People",
            Self::DateAndTime => "Date and time",
            Self::Language => "Language",
            Self::Ease => "Accessibility",
            Self::Beginning => "Start-up programs",
            Self::Defaults => "Default programs",
            Self::Shortcuts => "Shortcuts",
            Self::About => "About",
        }
    }

    pub fn name(self) -> &'static str {
        (self.told().0)()
    }

    pub fn about(self) -> &'static str {
        (self.told().1)()
    }

    const fn told(self) -> (Said, Said) {
        match self {
            Self::Appearance => (words::page_appearance, words::page_appearance_about),
            Self::Panel => (words::page_panel, words::page_panel_about),
            Self::Quick => (words::page_quick, words::page_quick_about),
            Self::Start => (words::page_start, words::page_start_about),
            Self::Windows => (words::page_windows, words::page_windows_about),
            Self::WindowRules => (words::page_window_rules, words::page_window_rules_about),
            Self::Animations => (words::page_animations, words::page_animations_about),
            Self::Notifications => (words::page_notifications, words::page_notifications_about),
            Self::Pictures => (words::page_pictures, words::page_pictures_about),
            Self::Screens => (words::page_screens, words::page_screens_about),
            Self::Sound => (words::page_sound, words::page_sound_about),
            Self::Keyboard => (words::page_keyboard, words::page_keyboard_about),
            Self::Pointing => (words::page_pointing, words::page_pointing_about),
            Self::Gamepad => (words::page_gamepad, words::page_gamepad_about),
            Self::Macros => (words::page_macros, words::page_macros_about),
            Self::Printers => (words::page_printers, words::page_printers_about),
            Self::Bluetooth => (words::page_bluetooth, words::page_bluetooth_about),
            Self::Phones => (words::page_phones, words::page_phones_about),
            Self::Network => (words::page_network, words::page_network_about),
            Self::Vpn => (words::page_vpn, words::page_vpn_about),
            Self::Security => (words::page_security, words::page_security_about),

            Self::SystemSecurity => (
                words::page_system_security,
                words::page_system_security_about,
            ),

            Self::Rest => (words::page_rest, words::page_rest_about),
            Self::People => (words::page_people, words::page_people_about),
            Self::DateAndTime => (words::page_date_and_time, words::page_date_and_time_about),
            Self::Language => (words::page_language, words::page_language_about),
            Self::Ease => (words::page_ease, words::page_ease_about),
            Self::Beginning => (words::page_beginning, words::page_beginning_about),
            Self::Defaults => (words::page_defaults, words::page_defaults_about),
            Self::Shortcuts => (words::page_shortcuts, words::page_shortcuts_about),
            Self::About => (words::page_about, words::page_about_about),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Page;

    #[test]
    fn every_page_is_found_by_its_name() {
        for page in Page::all() {
            assert_eq!(Page::named(page.id()), Some(page));
            assert_eq!(Page::named(page.name()), Some(page));
        }

        assert_eq!(Page::named("Nothing"), None);
    }

    #[test]
    fn the_pages_come_in_the_order_of_how_much_they_are_needed() {
        let order: Vec<&str> = Page::all().map(Page::id).collect();

        assert_eq!(
            order,
            [
                "Network",
                "VPN",
                "Bluetooth",
                "Phones and PCs",
                "Screens",
                "Sound",
                "Keyboard",
                "Mouse and touchpad",
                "Gamepad",
                "Macros",
                "Printers",
                "Appearance",
                "Panel",
                "Quick settings",
                "Start menu",
                "Windows",
                "Window rules",
                "Notifications",
                "Screenshots",
                "Animations",
                "Power and lock",
                "Security",
                "System security",
                "People",
                "Accessibility",
                "Default programs",
                "Start-up programs",
                "Date and time",
                "Language",
                "Shortcuts",
                "About",
            ]
        );
        assert_eq!(Page::default(), Page::Appearance);
    }
}
