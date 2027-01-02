use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{known, settings::Opens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartPage {
    #[default]
    Pinned,
    All,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartPart {
    Pinned,
    MostUsed,
    Recent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartPlace {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    Settings,
    Own(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartButton {
    Power,
    Settings,
    Lock,
    LogOut,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartStands {
    #[default]
    Button,
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "WrittenStart")]
pub struct Start {
    pub opens: Opens,
    pub opens_with: StartPage,
    pub pages: Vec<StartPage>,
    pub parts: Vec<StartPart>,
    pub places: Vec<StartPlace>,
    pub buttons: Vec<StartButton>,
    pub most_used: u32,
    pub recent_files: bool,
    pub pinned: Vec<String>,
    pub has_a_sidebar: bool,
    pub stands: StartStands,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Lists {
    PinnedFirst,
    AllFirst,
    OnlyPinned,
    OnlyAll,
}

#[derive(Debug, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct WrittenStart {
    opens: Opens,
    opens_with: Option<StartPage>,
    lists: Option<Lists>,
    #[serde(deserialize_with = "known::each_once")]
    pages: Vec<StartPage>,
    #[serde(deserialize_with = "known::each_once")]
    parts: Vec<StartPart>,
    #[serde(deserialize_with = "known::each_once")]
    places: Vec<StartPlace>,
    #[serde(deserialize_with = "known::each_once")]
    buttons: Vec<StartButton>,
    most_used: Option<u32>,
    most_used_count: u32,
    recent_files: bool,
    pinned: Vec<String>,
    sidebar: bool,
    position: StartStands,
    width: u32,
    height: u32,
}

impl StartPage {
    pub const ALL: [Self; 3] = [Self::Pinned, Self::All, Self::Recent];
}

impl StartPart {
    pub const ALL: [Self; 3] = [Self::Pinned, Self::MostUsed, Self::Recent];
    const USUALLY: [Self; 2] = [Self::Pinned, Self::Recent];
}

impl StartPlace {
    pub const ALL: [Self; 8] = [
        Self::Home,
        Self::Documents,
        Self::Downloads,
        Self::Pictures,
        Self::Music,
        Self::Videos,
        Self::Desktop,
        Self::Settings,
    ];
    pub const USUALLY: [Self; 3] = [Self::Home, Self::Documents, Self::Downloads];

    fn written(&self) -> String {
        match self {
            Self::Home => "home".to_owned(),
            Self::Desktop => "desktop".to_owned(),
            Self::Documents => "documents".to_owned(),
            Self::Downloads => "downloads".to_owned(),
            Self::Pictures => "pictures".to_owned(),
            Self::Music => "music".to_owned(),
            Self::Videos => "videos".to_owned(),
            Self::Settings => "settings".to_owned(),
            Self::Own(path) => path.to_string_lossy().into_owned(),
        }
    }

    pub fn read(written: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|place| place.written() == written)
            .or_else(|| {
                let path = PathBuf::from(written);

                path.is_absolute().then_some(Self::Own(path))
            })
    }

    pub fn key(&self) -> String {
        self.written()
    }
}

impl Serialize for StartPlace {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.written())
    }
}

impl<'de> Deserialize<'de> for StartPlace {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = String::deserialize(deserializer)?;

        Self::read(&written).ok_or_else(|| {
            de::Error::invalid_value(de::Unexpected::Str(&written), &"a place or a whole path")
        })
    }
}

impl StartButton {
    pub const USUALLY: [Self; 4] = [Self::Power, Self::Lock, Self::LogOut, Self::Settings];
    pub const TO_CHOOSE: [Self; 3] = [Self::Lock, Self::LogOut, Self::Settings];
}

impl StartStands {
    pub const ALL: [Self; 4] = [Self::Button, Self::Start, Self::Middle, Self::End];
}

impl Default for WrittenStart {
    fn default() -> Self {
        let Start {
            opens,
            opens_with: _,
            pages,
            parts,
            places,
            buttons,
            most_used,
            recent_files,
            pinned,
            has_a_sidebar,
            stands,
            width,
            height,
        } = Start::default();

        Self {
            opens,
            opens_with: None,
            lists: None,
            pages,
            parts,
            places,
            buttons,
            most_used: None,
            most_used_count: most_used,
            recent_files,
            pinned,
            sidebar: has_a_sidebar,
            position: stands,
            width,
            height,
        }
    }
}

impl From<WrittenStart> for Start {
    fn from(written: WrittenStart) -> Self {
        let (mut pages, mut parts) = (written.pages, written.parts);
        let mut most_used = written.most_used_count;

        match written.lists {
            Some(Lists::OnlyPinned) => pages.retain(|page| *page != StartPage::All),
            Some(Lists::OnlyAll) => pages.retain(|page| *page != StartPage::Pinned),
            Some(Lists::PinnedFirst | Lists::AllFirst) | None => {}
        }

        let of_the_lists = match written.lists {
            Some(Lists::AllFirst | Lists::OnlyAll) => StartPage::All,
            _ => StartPage::Pinned,
        };

        if let Some(count) = written.most_used.filter(|count| *count > 0) {
            most_used = count;

            if !parts.contains(&StartPart::MostUsed) {
                let after_the_pinned = parts
                    .iter()
                    .position(|part| *part == StartPart::Pinned)
                    .map_or(0, |place| place + 1);

                parts.insert(after_the_pinned, StartPart::MostUsed);
            }
        }

        Self {
            opens: written.opens,
            opens_with: written.opens_with.unwrap_or(of_the_lists),
            pages,
            parts,
            places: written.places,
            buttons: written.buttons,
            most_used: most_used.clamp(1, Self::MOST_USED_AT_MOST),
            recent_files: written.recent_files,
            pinned: written.pinned,
            has_a_sidebar: written.sidebar,
            stands: written.position,
            width: written.width,
            height: written.height,
        }
    }
}

impl Default for Start {
    fn default() -> Self {
        Self {
            opens: Opens::default(),
            opens_with: StartPage::default(),
            pages: StartPage::ALL.to_vec(),
            parts: StartPart::USUALLY.to_vec(),
            places: StartPlace::USUALLY.to_vec(),
            buttons: StartButton::USUALLY.to_vec(),
            most_used: 5,
            recent_files: true,
            pinned: Vec::new(),
            has_a_sidebar: true,
            stands: StartStands::default(),
            width: 660,
            height: 412,
        }
    }
}

impl Start {
    pub const SMALLEST: u32 = 400;
    pub const LARGEST: u32 = 1200;
    pub const MOST_USED_AT_MOST: u32 = 24;

    pub fn size(&self) -> (u32, u32) {
        let fitting = |length: u32| length.clamp(Self::SMALLEST, Self::LARGEST);

        (fitting(self.width), fitting(self.height))
    }

    pub fn shown_pages(&self) -> Vec<StartPage> {
        self.pages
            .iter()
            .copied()
            .filter(|page| self.recent_files || *page != StartPage::Recent)
            .collect()
    }

    pub fn shown_parts(&self) -> Vec<StartPart> {
        self.parts
            .iter()
            .copied()
            .filter(|part| self.recent_files || *part != StartPart::Recent)
            .collect()
    }

    pub fn first_page(&self) -> StartPage {
        let pages = self.shown_pages();

        if pages.contains(&self.opens_with) {
            self.opens_with
        } else {
            pages.first().copied().unwrap_or_default()
        }
    }

    pub fn shown_buttons(&self) -> impl Iterator<Item = StartButton> {
        self.buttons
            .iter()
            .copied()
            .filter(|button| *button != StartButton::Power)
    }

    pub fn looks_as_at_first(&mut self) {
        let Self {
            opens,
            pinned,
            recent_files,
            ..
        } = self.clone();

        *self = Self {
            opens,
            pinned,
            recent_files,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::{Start, StartPage, StartPart, StartPlace};

    fn read(text: &str) -> Start {
        #[derive(serde::Deserialize)]
        struct File {
            start: Start,
        }

        toml::from_str::<File>(&format!("[start]\n{text}"))
            .unwrap()
            .start
    }

    #[test]
    fn a_start_menu_kept_before_it_had_pages_shows_the_lists_it_showed() {
        use StartPage::{All, Pinned, Recent};

        for (lists, pages, first) in [
            ("pinned-first", vec![Pinned, All, Recent], Pinned),
            ("all-first", vec![Pinned, All, Recent], All),
            ("only-pinned", vec![Pinned, Recent], Pinned),
            ("only-all", vec![All, Recent], All),
        ] {
            let start = read(&format!("lists = \"{lists}\""));

            assert_eq!((start.pages.clone(), start.first_page()), (pages, first));
        }
    }

    #[test]
    fn the_most_used_apps_are_shown_to_who_asked_for_a_number_of_them_and_to_nobody_else() {
        assert_eq!(read("").parts, [StartPart::Pinned, StartPart::Recent]);
        assert_eq!(read("most-used = 0").parts, read("").parts);

        let start = read("most-used = 7");

        assert_eq!(start.parts, StartPart::ALL);
        assert_eq!(start.most_used, 7);
    }

    #[test]
    fn a_folder_of_ones_own_is_kept_by_its_path_among_the_others() {
        let start = read("places = [\"home\", \"/srv/harbour\"]");

        assert_eq!(
            start.places,
            [StartPlace::Home, StartPlace::Own("/srv/harbour".into())]
        );
        assert_eq!(StartPlace::read("harbour"), None);

        for place in start.places {
            assert_eq!(StartPlace::read(&place.key()), Some(place));
        }
    }

    #[test]
    fn nothing_of_recent_files_is_shown_once_they_are_not_kept_and_a_page_is_always_there() {
        let start = read("recent-files = false\nopens-with = \"recent\"");

        assert_eq!(start.first_page(), StartPage::Pinned);
        assert!(!start.shown_pages().contains(&StartPage::Recent));
        assert!(!start.shown_parts().contains(&StartPart::Recent));
        assert_eq!(read("pages = []").first_page(), StartPage::Pinned);
    }
}
