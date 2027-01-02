pub mod about;
pub mod accent;
mod animations;
pub mod appearance;
pub mod beginning;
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
pub mod people;
pub mod permitting;
pub mod phones;
pub mod picker;
pub mod pictures;
pub mod pointing;
pub mod printers;
pub mod region;
mod rest;
pub mod screens;
mod security;
pub mod security_keys;
pub mod shortcuts;
pub mod sound;
pub mod sound_quality;
pub mod start;
pub mod system_security;
pub mod times;
pub mod window_rules;
mod windows;
mod without_a_password;

use vde_config::Page;
use vde_toolkit::{Element, widgets::Icon};

use crate::{Message, SettingsApp, large, pages::connections::Connection, sheet::Sheet, words};

pub const fn icon_of(page: Page) -> Icon {
    match page {
        Page::Appearance => Icon::Palette,
        Page::Panel => Icon::Window,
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

pub fn sheet_of(page: Page, app: &SettingsApp) -> Sheet {
    let mut sheet = Sheet::of(&app.settings);

    match page {
        Page::Appearance => appearance::fill(&mut sheet, app),
        Page::Panel => panel::fill(&mut sheet, app),
        Page::Start => start::fill(&mut sheet, app),
        Page::Windows => windows::fill(&mut sheet, app),
        Page::WindowRules => {}
        Page::Animations => animations::fill(&mut sheet),
        Page::Notifications => notifications::fill(&mut sheet, app),
        Page::Pictures => pictures::fill(&mut sheet, app),

        Page::Screens => {
            screens::fill(&mut sheet, app);
            night_light::fill(&mut sheet, app);
        }

        Page::Keyboard => keyboard::fill(&mut sheet, app),
        Page::Pointing => pointing::fill(&mut sheet, app),
        Page::Gamepad => gamepad::fill(&mut sheet, &app.gamepad, &app.settings, app.is_narrow()),
        Page::Macros => macros::fill(&mut sheet, app),
        Page::Printers => printers::fill(&mut sheet, &app.printers, app.is_narrow()),
        Page::Phones => phones::fill(&mut sheet, &app.phones, app.is_narrow()),

        Page::Security if app.key_care.is_deeper() => {
            key_care::fill(&mut sheet, &app.key_care);
        }

        Page::Security => {
            fingers::fill(&mut sheet, &app.fingers);
            security_keys::fill(&mut sheet, &app.security_keys);
            security::fill(&mut sheet, app);
        }

        Page::SystemSecurity => system_security::fill(&mut sheet, &app.system_security),
        Page::Rest => rest::fill(&mut sheet, app),
        Page::People => people::fill(&mut sheet, app),
        Page::DateAndTime => date_and_time::fill(&mut sheet, app),
        Page::Ease => ease::fill(&mut sheet),

        Page::Language => {
            language::fill(&mut sheet);
            region::fill(&mut sheet, app);
        }

        Page::Shortcuts => shortcuts::fill(&mut sheet, app),
        Page::About => about::fill(&mut sheet, app),
        Page::Defaults => defaults::fill(&mut sheet, app),

        Page::Beginning => {
            let comes_back = sheet.switch(
                words::beginning_opens_again(),
                words::beginning_opens_again_about(),
                |settings| &mut settings.windows.come_back,
            );

            sheet.group("", vec![comes_back]);
            sheet.free("", app.beginning.view(&app.faces));
            beginning::fill_the_parts(&mut sheet);
        }

        Page::Network => networks::fill(&mut sheet, app),
        Page::Vpn => networks::vpn::fill(&mut sheet, app),

        Page::Sound => sound::fill(&mut sheet, app),

        Page::Bluetooth => {
            if let Some(view) = app.connections.view_of_bluetooth() {
                sheet.free("", view);
            }
        }
    }

    sheet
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
        _ => None,
    }
}

pub fn head_of(page: Page, app: &SettingsApp) -> Element<Message> {
    const BELOW_A_WAY_BACK: f32 = 14.0;
    const BELOW_A_NAME: f32 = 16.0;
    const ABOVE_A_GROUP: f32 = 12.0;

    let deeper = match page {
        Page::Network | Page::Vpn => networks::head(&app.networks),
        Page::Sound => app.quality.is_deeper().then(sound_quality::head),
        Page::Security => app.key_care.is_deeper().then(key_care::head),
        Page::Gamepad => gamepad::head(&app.gamepad, &app.settings),
        Page::Macros => macros::head(app),
        Page::Printers => printers::head(&app.printers),
        Page::Phones => phones::head(&app.phones),
        _ => None,
    };
    let below = match (&deeper, page) {
        (Some(_), _) => BELOW_A_WAY_BACK,
        (None, Page::Sound) => ABOVE_A_GROUP,
        (None, _) => BELOW_A_NAME,
    };
    let head = deeper.unwrap_or_else(|| large(page.name()).spoken(page.name()));

    Element::stacked(vec![head, Element::gap(below)])
}
