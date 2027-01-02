use vde_config::{StartButton, StartPage, StartPart, StartPlace};
use vde_toolkit::widgets::Icon;
use vde_words::common;

use crate::{Chosen, words};

pub fn name_of_a_page(page: StartPage) -> &'static str {
    match page {
        StartPage::Pinned => words::pinned(),
        StartPage::All => words::all_apps(),
        StartPage::Recent => words::recent_files(),
    }
}

pub const fn icon_of_a_page(page: StartPage) -> Icon {
    match page {
        StartPage::Pinned => Icon::Pin,
        StartPage::All => Icon::Start,
        StartPage::Recent => Icon::History,
    }
}

pub fn name_of_a_part(part: StartPart) -> &'static str {
    match part {
        StartPart::Pinned => words::pinned(),
        StartPart::MostUsed => words::most_used(),
        StartPart::Recent => words::recent_files(),
    }
}

pub const fn icon_of_a_part(part: StartPart) -> Icon {
    match part {
        StartPart::Pinned => Icon::Pin,
        StartPart::MostUsed => Icon::Star,
        StartPart::Recent => Icon::History,
    }
}

pub fn name_of_a_place(place: &StartPlace) -> String {
    match place {
        StartPlace::Home => words::home(),
        StartPlace::Desktop => words::desktop(),
        StartPlace::Documents => words::documents(),
        StartPlace::Downloads => words::downloads(),
        StartPlace::Pictures => words::pictures(),
        StartPlace::Music => words::music(),
        StartPlace::Videos => words::videos(),
        StartPlace::Settings => common::settings(),

        StartPlace::Own(path) => {
            return path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
        }
    }
    .to_owned()
}

pub const fn icon_of_a_place(place: &StartPlace) -> Icon {
    match place {
        StartPlace::Home => Icon::House,
        StartPlace::Desktop => Icon::Screen,
        StartPlace::Documents => Icon::Page,
        StartPlace::Downloads => Icon::Fetch,
        StartPlace::Pictures => Icon::Image,
        StartPlace::Music => Icon::Music,
        StartPlace::Videos => Icon::Strip,
        StartPlace::Settings => Icon::Settings,
        StartPlace::Own(_) => Icon::Folder,
    }
}

pub fn name_of_a_button(button: StartButton) -> &'static str {
    match button {
        StartButton::Power => words::power(),
        StartButton::Lock => common::lock(),
        StartButton::LogOut => common::log_out(),
        StartButton::Settings => common::settings(),
    }
}

pub const fn icon_of_a_button(button: StartButton) -> Icon {
    match button {
        StartButton::Power => Icon::Power,
        StartButton::Lock => Icon::Lock,
        StartButton::LogOut => Icon::SignOut,
        StartButton::Settings => Icon::Settings,
    }
}

pub fn name_of(chosen: &Chosen) -> String {
    match chosen {
        Chosen::Page(page) => name_of_a_page(*page).to_owned(),
        Chosen::Part(part) => name_of_a_part(*part).to_owned(),
        Chosen::Place(place) => name_of_a_place(place),
        Chosen::Button(button) => name_of_a_button(*button).to_owned(),
        Chosen::App(app) => app.clone(),
    }
}

pub const fn icon_of(chosen: &Chosen) -> Icon {
    match chosen {
        Chosen::Page(page) => icon_of_a_page(*page),
        Chosen::Part(part) => icon_of_a_part(*part),
        Chosen::Place(place) => icon_of_a_place(place),
        Chosen::Button(button) => icon_of_a_button(*button),
        Chosen::App(_) => Icon::Window,
    }
}
