pub mod about;
pub mod accent;
pub mod animations;
pub mod app_list;
pub mod appearance;
pub mod beginning;
mod bluetooth;
pub mod connections;
pub mod date_and_time;
pub mod defaults;
mod ease;
pub mod fingers;
pub mod gamepad;
mod glass;
pub mod key_care;
pub mod keyboard;
mod language;
pub mod macros;
pub mod networks;
mod night_light;
mod notifications;
pub mod panel;
pub mod parts;
pub mod people;
pub mod permitting;
pub mod phones;
pub mod picker;
pub mod pictures;
pub mod pointing;
pub mod printers;
pub mod quick;
pub mod region;
pub mod rest;
pub mod screens;
pub mod security;
pub mod security_keys;
pub mod shortcuts;
pub mod sound;
pub mod sound_quality;
pub mod start;
pub mod system_security;
pub mod times;
pub mod uploaders;
pub mod window_rules;
mod windows;
mod without_a_password;

use vde_config::Page;
use vde_toolkit::{Area, Element, Way, widgets::Icon};

use crate::{
    Message, SettingsApp,
    pages::{connections::Connection, parts::Part},
    sheet::Sheet,
};

const LINE_OF_A_HEAD: f32 = 28.0;

pub const fn icon_of(page: Page) -> Icon {
    match page {
        Page::Appearance => Icon::Palette,
        Page::Panel => Icon::Window,
        Page::Quick => Icon::Sliders,
        Page::Start => Icon::Start,
        Page::Windows => Icon::Windows,
        Page::WindowRules => Icon::Rows,
        Page::Animations => Icon::Play,
        Page::Notifications => Icon::Bell,
        Page::Pictures => Icon::Crop,
        Page::Screens => Icon::Screen,
        Page::Sound => Icon::Loud,
        Page::Keyboard => Icon::Keys,
        Page::Pointing => Icon::Mouse,
        Page::Gamepad => Icon::Games,
        Page::Macros => Icon::Command,
        Page::Printers => Icon::Printer,
        Page::Bluetooth => Icon::Bluetooth,
        Page::Phones => Icon::Phone,
        Page::Network => Icon::Strong,
        Page::Vpn => Icon::Unshielded,
        Page::Security => Icon::Shield,
        Page::SystemSecurity => Icon::Sliders,
        Page::Rest => Icon::Lock,
        Page::People => Icon::Person,
        Page::DateAndTime => Icon::Clock,
        Page::Language => Icon::Globe,
        Page::Ease => Icon::Reaching,
        Page::Beginning => Icon::Power,
        Page::Defaults => Icon::Open,
        Page::Shortcuts => Icon::Command,
        Page::About => Icon::Drive,
    }
}

pub const fn connection_of(page: Page) -> Option<Connection> {
    match page {
        Page::Sound => Some(Connection::Sound),
        Page::Network | Page::Vpn => Some(Connection::Network),
        Page::Bluetooth => Some(Connection::Bluetooth),
        _ => None,
    }
}

pub fn sheets_of(page: Page, app: &SettingsApp) -> Vec<(Option<Part>, Sheet)> {
    let parts = Part::of(page, app);
    let of = |part| {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app, page, part);
        (part, sheet)
    };

    if parts.is_empty() {
        vec![of(None)]
    } else {
        parts.into_iter().map(|part| of(Some(part))).collect()
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, page: Page, part: Option<Part>) {
    match page {
        Page::Appearance => appearance::fill(sheet, app, part),
        Page::Panel => panel::fill(sheet, app),
        Page::Quick => quick::fill(sheet, app),
        Page::Start => start::fill(sheet, app),
        Page::Windows => windows::fill(sheet, app, part),
        Page::WindowRules => {}
        Page::Animations => animations::fill(sheet, app),
        Page::Notifications => notifications::fill(sheet, app),

        Page::Pictures if part.is_none() && app.uploaders.depth().is_some() => {
            uploaders::fill_the_opened_one(sheet, &app.uploaders)
        }

        Page::Pictures => pictures::fill(sheet, app, part),
        Page::Screens if part == Some(Part::NightLight) => night_light::fill(sheet, app),
        Page::Screens => screens::fill(sheet, app),
        Page::Keyboard => keyboard::fill(sheet, app),
        Page::Pointing => pointing::fill(sheet, app, part),
        Page::Printers => printers::fill(sheet, &app.printers, app.is_narrow()),
        Page::Phones => phones::fill(sheet, &app.phones, app.is_narrow()),

        Page::Security if part.is_none() && app.key_care.is_deeper() => {
            key_care::fill(sheet, &app.key_care)
        }

        Page::Macros => macros::fill(sheet, app),
        Page::Gamepad => gamepad::fill(sheet, &app.gamepad, &app.settings, app.is_narrow()),
        Page::Security => security::fill(sheet, app, part),
        Page::SystemSecurity => system_security::fill(sheet, app),
        Page::Rest => rest::fill(sheet, app),
        Page::People => people::fill(sheet, app),
        Page::DateAndTime => date_and_time::fill(sheet, app),
        Page::Ease => ease::fill(sheet, app),

        Page::Language => {
            language::fill(sheet);
            region::fill(sheet, app);
        }

        Page::Shortcuts => shortcuts::fill(sheet, app, part),
        Page::About => about::fill(sheet, app),
        Page::Defaults => defaults::fill(sheet, app),
        Page::Beginning => beginning::fill(sheet, app, part),
        Page::Network => networks::fill(sheet, app),
        Page::Vpn => networks::vpn::fill(sheet, app),
        Page::Sound => sound::fill(sheet, app),
        Page::Bluetooth => bluetooth::fill(sheet, app),
    }
}

pub fn named(page: Page, app: &SettingsApp) -> &'static str {
    match (page, &Part::of(page, app)[..]) {
        (Page::Pointing, [only]) => only.name(),
        _ => page.name(),
    }
}

pub fn name_of_a_group(group: &str, part: Option<Part>) -> &str {
    match part {
        Some(part) if group.is_empty() => part.name(),
        _ => group,
    }
}

pub fn depth_of(page: Page, app: &SettingsApp) -> Option<&'static str> {
    match page {
        Page::Network | Page::Vpn => Some(app.networks.depth()),
        Page::Sound => Some(app.quality.depth()),
        Page::Security => app.key_care.depth(),
        Page::Gamepad => Some(app.gamepad.depth()),
        Page::Macros => Some(app.macros.depth()),
        Page::Printers => Some(app.printers.depth()),
        Page::Phones => Some(app.phones.depth()),
        Page::Defaults => app.defaults.depth(),
        Page::Pictures => app.uploaders.depth(),
        _ => None,
    }
}

pub fn head_of(page: Page, app: &SettingsApp) -> Element<Message> {
    let deeper = match page {
        Page::Network | Page::Vpn => networks::head(&app.networks),
        Page::Sound => app.quality.is_deeper().then(sound_quality::head),
        Page::Security => app.key_care.is_deeper().then(key_care::head),
        Page::Gamepad => gamepad::head(&app.gamepad, &app.settings),
        Page::Macros => macros::head(app),
        Page::Printers => printers::head(&app.printers),
        Page::Phones => phones::head(&app.phones),
        Page::Pictures => app.uploaders.head(),
        Page::Defaults => app.defaults.is_deeper().then(defaults::by_type_head),
        _ => None,
    };
    let end = || match page {
        Page::Screens if app.parts.of(Page::Screens, app) != Some(Part::NightLight) => {
            screens::head(app)
        }

        Page::About => Some(about::head(app)),
        Page::Bluetooth => bluetooth::head(app),
        Page::Vpn => networks::vpn::new_one(app),
        Page::Shortcuts => Some(shortcuts::head()),
        _ => None,
    };

    deeper.unwrap_or_else(|| title_of(named(page, app), end()))
}

pub fn title_of(name: &str, end: Option<Element<Message>>) -> Element<Message> {
    const BETWEEN: u16 = 10;

    let title = Element::wrapped_title(name).spoken(name);
    let end = end.map(|end| Element::as_tall_as(LINE_OF_A_HEAD, end));

    Element::Several(
        Way::Titled(BETWEEN),
        [title].into_iter().chain(end).collect(),
    )
}

pub fn below_a_head(
    key: &str,
    head: Element<Message>,
    below: Element<Message>,
) -> Element<Message> {
    const ABOVE: f32 = 18.0;
    const BELOW: f32 = 14.0;

    let line = Area {
        least: LINE_OF_A_HEAD,
        ..Area::of(format!("line of {key}"), head)
    };
    let head = Area::of(
        key,
        Element::stacked(vec![Element::gap(ABOVE), line.into()]),
    );

    Element::stacked(vec![head.into(), Element::gap(BELOW), below])
}
