use std::fmt;

use vde_config::{StartButton, StartPage, StartPart, StartPlace};

const PAGE: &str = "page:";
const PART: &str = "part:";
const PLACE: &str = "folder:";
const BUTTON: &str = "button:";
const APP: &str = "app:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    Page(StartPage),
    Part(StartPart),
    Place(StartPlace),
    Button(StartButton),
    App(String),
}

impl Chosen {
    pub fn called(key: &str) -> Option<Self> {
        let among = |begins: &str| key.strip_prefix(begins);

        if let Some(page) = among(PAGE) {
            StartPage::ALL
                .into_iter()
                .find(|known| name_of_a_page(*known) == page)
                .map(Self::Page)
        } else if let Some(part) = among(PART) {
            StartPart::ALL
                .into_iter()
                .find(|known| name_of_a_part(*known) == part)
                .map(Self::Part)
        } else if let Some(button) = among(BUTTON) {
            StartButton::USUALLY
                .into_iter()
                .find(|known| name_of_a_button(*known) == button)
                .map(Self::Button)
        } else if let Some(place) = among(PLACE) {
            StartPlace::read(place).map(Self::Place)
        } else {
            among(APP).map(|app| Self::App(app.to_owned()))
        }
    }
}

impl fmt::Display for Chosen {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(page) => write!(formatter, "{PAGE}{}", name_of_a_page(*page)),
            Self::Part(part) => write!(formatter, "{PART}{}", name_of_a_part(*part)),
            Self::Place(place) => write!(formatter, "{PLACE}{}", place.key()),
            Self::Button(button) => write!(formatter, "{BUTTON}{}", name_of_a_button(*button)),
            Self::App(app) => write!(formatter, "{APP}{app}"),
        }
    }
}

const fn name_of_a_page(page: StartPage) -> &'static str {
    match page {
        StartPage::Pinned => "pinned",
        StartPage::All => "all",
        StartPage::Recent => "recent",
    }
}

const fn name_of_a_part(part: StartPart) -> &'static str {
    match part {
        StartPart::Pinned => "pinned",
        StartPart::MostUsed => "most-used",
        StartPart::Recent => "recent",
    }
}

const fn name_of_a_button(button: StartButton) -> &'static str {
    match button {
        StartButton::Power => "power",
        StartButton::Lock => "lock",
        StartButton::LogOut => "log-out",
        StartButton::Settings => "settings",
    }
}

#[cfg(test)]
mod tests {
    use vde_config::{StartButton, StartPage, StartPart, StartPlace};

    use super::Chosen;

    #[test]
    fn what_is_chosen_is_known_again_by_its_key() {
        let pages = StartPage::ALL.map(Chosen::Page);
        let parts = StartPart::ALL.map(Chosen::Part);
        let buttons = StartButton::USUALLY.map(Chosen::Button);
        let places = StartPlace::ALL
            .into_iter()
            .chain([StartPlace::Own("/srv/the harbour".into())])
            .map(Chosen::Place);

        for chosen in pages
            .into_iter()
            .chain(parts)
            .chain(buttons)
            .chain(places)
            .chain([Chosen::App("heron: the browser".to_owned())])
        {
            assert_eq!(Chosen::called(&chosen.to_string()), Some(chosen));
        }

        assert_eq!(Chosen::called("page:nothing"), None);
        assert_eq!(Chosen::called("heron"), None);
    }
}
