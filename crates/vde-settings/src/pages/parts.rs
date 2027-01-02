use vde_config::Page;
use vde_input::Kind;
use vde_toolkit::{Choice, Element, Tone};

use crate::{Message, SettingsApp, sheet::value_of, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Displays,
    NightLight,
    Mouse,
    Touchpad,
    PenTablet,
    Touchscreen,
    Theme,
    Wallpaper,
    Blur,
    Text,
    IconsAndPointer,
    General,
    Tiling,
    TitleBars,
    Screenshots,
    ScreenRecording,
    AppPermissions,
    FingerprintAndKeys,
    DesktopAccess,
    StartupApps,
    Components,
    WindowKeys,
    DesktopKeys,
    AppKeys,
    ScreenshotKeys,
    MediaKeys,
    MagnifierKeys,
    OwnKeys,
    FixedKeys,
}

#[derive(Debug, Default)]
pub struct Parts {
    chosen: Vec<Part>,
}

impl Part {
    const ALL: [Self; 29] = [
        Self::Displays,
        Self::NightLight,
        Self::Mouse,
        Self::Touchpad,
        Self::PenTablet,
        Self::Touchscreen,
        Self::Theme,
        Self::Wallpaper,
        Self::Blur,
        Self::Text,
        Self::IconsAndPointer,
        Self::General,
        Self::Tiling,
        Self::TitleBars,
        Self::Screenshots,
        Self::ScreenRecording,
        Self::AppPermissions,
        Self::FingerprintAndKeys,
        Self::DesktopAccess,
        Self::StartupApps,
        Self::Components,
        Self::WindowKeys,
        Self::DesktopKeys,
        Self::AppKeys,
        Self::ScreenshotKeys,
        Self::MediaKeys,
        Self::MagnifierKeys,
        Self::OwnKeys,
        Self::FixedKeys,
    ];

    pub const fn page(self) -> Page {
        match self {
            Self::Displays | Self::NightLight => Page::Screens,
            Self::Mouse | Self::Touchpad | Self::PenTablet | Self::Touchscreen => Page::Pointing,

            Self::Theme | Self::Wallpaper | Self::Blur | Self::Text | Self::IconsAndPointer => {
                Page::Appearance
            }

            Self::General | Self::Tiling | Self::TitleBars => Page::Windows,
            Self::Screenshots | Self::ScreenRecording => Page::Pictures,
            Self::AppPermissions | Self::FingerprintAndKeys | Self::DesktopAccess => Page::Security,
            Self::StartupApps | Self::Components => Page::Beginning,

            Self::WindowKeys
            | Self::DesktopKeys
            | Self::AppKeys
            | Self::ScreenshotKeys
            | Self::MediaKeys
            | Self::MagnifierKeys
            | Self::OwnKeys
            | Self::FixedKeys => Page::Shortcuts,
        }
    }

    pub fn of(page: Page, app: &SettingsApp) -> Vec<Self> {
        let has = |kinds: &[Kind]| {
            app.plugged_in
                .iter()
                .any(|plugged| kinds.contains(&plugged.kind))
        };

        Self::ALL
            .into_iter()
            .filter(|part| part.page() == page)
            .filter(|part| match part {
                Self::PenTablet => has(&[Kind::PenTablet, Kind::PenDisplay]),
                Self::Touchpad => has(&[Kind::Touchpad]),
                Self::Touchscreen => has(&[Kind::Touchscreen]),
                _ => true,
            })
            .collect()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Displays => words::screens(),
            Self::NightLight => words::night_light(),
            Self::Mouse => words::pointing_mouse(),
            Self::Touchpad => words::pointing_touchpad(),
            Self::PenTablet => words::pointing_pen_tablet(),
            Self::Touchscreen => words::pointing_touchscreen(),
            Self::Theme => words::appearance_theme(),
            Self::Wallpaper => words::appearance_wallpaper(),
            Self::Blur => words::glass_tab(),
            Self::Text => words::appearance_text(),
            Self::IconsAndPointer => words::appearance_icons_and_pointer(),
            Self::General => words::windows_general(),
            Self::Tiling => words::windows_group_side_by_side(),
            Self::TitleBars => words::windows_group_title_bars(),
            Self::Screenshots | Self::ScreenshotKeys => words::shortcuts_group_pictures(),
            Self::ScreenRecording => words::pictures_group_films(),
            Self::AppPermissions => words::security_app_permissions(),
            Self::FingerprintAndKeys => words::security_fingerprint_and_keys(),
            Self::DesktopAccess => words::security_desktop_access(),
            Self::StartupApps | Self::AppKeys => words::shortcuts_group_programs(),
            Self::Components => words::beginning_components(),
            Self::WindowKeys => words::group_windows(),
            Self::DesktopKeys => words::group_desktops(),
            Self::MediaKeys => words::shortcuts_group_media(),
            Self::MagnifierKeys => words::ease_group_magnifier(),
            Self::OwnKeys => words::shortcuts_group_own(),
            Self::FixedKeys => words::shortcuts_group_fixed(),
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Displays => "displays",
            Self::NightLight => "night light",
            Self::Mouse => "mouse",
            Self::Touchpad => "touchpad",
            Self::PenTablet => "pen tablet",
            Self::Touchscreen => "touchscreen",
            Self::Theme => "theme",
            Self::Wallpaper => "wallpaper",
            Self::Blur => "blur",
            Self::Text => "text",
            Self::IconsAndPointer => "icons and pointer",
            Self::General => "general",
            Self::Tiling => "tiling",
            Self::TitleBars => "title bars",
            Self::Screenshots => "screenshots",
            Self::ScreenRecording => "screen recording",
            Self::AppPermissions => "app permissions",
            Self::FingerprintAndKeys => "fingerprint and keys",
            Self::DesktopAccess => "desktop access",
            Self::StartupApps => "startup apps",
            Self::Components => "components",
            Self::WindowKeys => "window keys",
            Self::DesktopKeys => "desktop keys",
            Self::AppKeys => "app keys",
            Self::ScreenshotKeys => "screenshot keys",
            Self::MediaKeys => "media keys",
            Self::MagnifierKeys => "magnifier keys",
            Self::OwnKeys => "own keys",
            Self::FixedKeys => "fixed keys",
        }
    }
}

impl Parts {
    #[cfg(test)]
    pub fn showing(part: Part) -> Self {
        Self { chosen: vec![part] }
    }

    pub fn choose(&mut self, part: Part) {
        self.chosen.retain(|known| known.page() != part.page());
        self.chosen.push(part);
    }

    pub fn of(&self, page: Page, app: &SettingsApp) -> Option<Part> {
        let all = Part::of(page, app);

        self.chosen
            .iter()
            .copied()
            .find(|part| all.contains(part))
            .or_else(|| all.first().copied())
    }
}

pub fn place_of(part: Part, all: &[Part]) -> usize {
    all.iter().position(|known| *known == part).unwrap_or(0)
}

pub fn beside(part: Part, by: isize, all: &[Part]) -> Part {
    let last = all.len().saturating_sub(1);

    all[place_of(part, all).saturating_add_signed(by).min(last)]
}

pub fn menu(part: Part, all: &[Part]) -> Element<Message> {
    let options = all
        .iter()
        .map(|part| (part.name().to_owned(), Message::Part(*part)))
        .collect();
    let chosen = value_of(options, Some(place_of(part, all)));

    Element::apart(
        0,
        vec![
            Element::setting("", "", chosen, None).called(part.name()),
            Element::Spread,
        ],
    )
}

pub fn tabs(shown: Part, all: &[Part]) -> Element<Message> {
    let choices = all
        .iter()
        .map(|part| Choice {
            text: part.name().to_owned(),
            tone: Tone::Plain,
            means: Message::Part(*part),
        })
        .collect();

    Element::Segmented(choices, Some(place_of(shown, all)))
}
