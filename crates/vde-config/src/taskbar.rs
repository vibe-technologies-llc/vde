use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::settings::{OwnSign, Panel};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Start,
    Desks,
    Windows,
    Space,
    SecondSpace,
    Spacer(u8),
    Line,
    Separator(u8),
    Search,
    ShowTheDesktop,
    AllWindows,
    StaysLit,
    Clipboard,
    Keyboard,
    Progress,
    Player,
    Signs,
    Status,
    Day,
    Time,
    Own(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClockShows {
    DateAndTime,
    Time,
    Date,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DateLook {
    #[default]
    Short,
    WithoutTheWeekday,
    Numbers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LetterSize {
    Small,
    #[default]
    Usual,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MiddleClick {
    #[default]
    NewWindow,
    Close,
    Minimize,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DesksLook {
    #[default]
    Maps,
    Numbers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProgressLook {
    #[default]
    CurveAndPercent,
    Curve,
    Percent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerButtons {
    #[default]
    PlayAndPause,
    All,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Clock {
    pub shows: Option<ClockShows>,
    pub date: DateLook,
    #[serde(rename = "seconds")]
    pub has_seconds: bool,
    #[serde(rename = "week-number")]
    pub has_the_week: bool,
    #[serde(rename = "date-below")]
    pub is_in_two_lines: bool,
    pub second_zone: Option<String>,
    pub size: LetterSize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Apps {
    #[serde(rename = "badges")]
    pub has_badges: bool,
    #[serde(rename = "progress")]
    pub shows_progress: bool,
    pub middle_click: MiddleClick,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct OwnApp {
    #[serde(rename = "title")]
    pub shows_its_title: Option<bool>,
    pub name: Option<String>,
    pub icon: Option<String>,
    #[serde(rename = "badge")]
    pub has_a_badge: Option<bool>,
    pub middle_click: Option<MiddleClick>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Tray {
    #[serde(rename = "battery-percent")]
    pub tells_the_battery: bool,
    #[serde(rename = "unfolds")]
    pub unfolds_in_the_bar: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Player {
    #[serde(rename = "title")]
    pub shows_the_title: bool,
    pub buttons: PlayerButtons,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct OwnItem {
    pub number: u8,
    pub name: String,
    pub icon: String,
    pub opens: String,
    #[serde(rename = "folder")]
    pub is_a_folder: bool,
    #[serde(rename = "named")]
    pub shows_its_name: bool,
}

struct NameOfAnItem;

impl Default for Apps {
    fn default() -> Self {
        Self {
            has_badges: true,
            shows_progress: true,
            middle_click: MiddleClick::default(),
        }
    }
}

impl Default for Player {
    fn default() -> Self {
        Self {
            shows_the_title: true,
            buttons: PlayerButtons::default(),
        }
    }
}

impl OwnApp {
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

impl Part {
    pub const MOST_OF_A_KIND: u8 = 9;
    pub const IN_ORDER: [Self; 17] = [
        Self::Start,
        Self::Search,
        Self::AllWindows,
        Self::Line,
        Self::SecondSpace,
        Self::Windows,
        Self::Space,
        Self::Progress,
        Self::Player,
        Self::StaysLit,
        Self::Signs,
        Self::Keyboard,
        Self::Clipboard,
        Self::Status,
        Self::Desks,
        Self::Time,
        Self::ShowTheDesktop,
    ];
    pub const USUALLY: [Self; 11] = [
        Self::Start,
        Self::Windows,
        Self::Space,
        Self::Progress,
        Self::Player,
        Self::Signs,
        Self::Keyboard,
        Self::Clipboard,
        Self::Status,
        Self::Desks,
        Self::Time,
    ];

    const NAMES: [(Self, &str); 18] = [
        (Self::Start, "start"),
        (Self::Desks, "desktops"),
        (Self::Windows, "windows"),
        (Self::Space, "space"),
        (Self::SecondSpace, "second-space"),
        (Self::Line, "line"),
        (Self::Search, "search"),
        (Self::ShowTheDesktop, "show-the-desktop"),
        (Self::AllWindows, "all-windows"),
        (Self::StaysLit, "stays-lit"),
        (Self::Clipboard, "clipboard"),
        (Self::Keyboard, "keyboard"),
        (Self::Progress, "progress"),
        (Self::Player, "player"),
        (Self::Signs, "signs"),
        (Self::Status, "status"),
        (Self::Day, "day"),
        (Self::Time, "time"),
    ];

    pub const fn is_a_space(self) -> bool {
        matches!(self, Self::Space | Self::SecondSpace | Self::Spacer(_))
    }

    pub const fn is_a_line(self) -> bool {
        matches!(self, Self::Line | Self::Separator(_))
    }

    pub fn another_space(among: &[Self]) -> Option<Self> {
        [Self::Space, Self::SecondSpace]
            .into_iter()
            .chain((1..=Self::MOST_OF_A_KIND).map(Self::Spacer))
            .find(|space| !among.contains(space))
    }

    pub fn another_line(among: &[Self]) -> Option<Self> {
        std::iter::once(Self::Line)
            .chain((1..=Self::MOST_OF_A_KIND).map(Self::Separator))
            .find(|line| !among.contains(line))
    }

    pub fn called(name: &str) -> Option<Self> {
        let of_a_kind = |kind: &str| {
            name.strip_prefix(kind)?
                .parse()
                .ok()
                .filter(|number| (1..=Self::MOST_OF_A_KIND).contains(number))
        };

        Self::NAMES
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(part, _)| *part)
            .or_else(|| of_a_kind("spacer-").map(Self::Spacer))
            .or_else(|| of_a_kind("separator-").map(Self::Separator))
            .or_else(|| of_a_kind("own-").map(Self::Own))
    }

    const fn comes_back_by_itself(self) -> bool {
        !self.is_a_space() && !self.is_a_line()
    }

    const fn was_among_the_signs(self) -> bool {
        matches!(self, Self::Progress | Self::Player | Self::Status)
    }

    const fn was_known_before_removals_were_kept(self) -> bool {
        matches!(
            self,
            Self::Start | Self::Windows | Self::Keyboard | Self::Clipboard | Self::Signs
        )
    }
}

impl fmt::Display for Part {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let named = Self::NAMES.iter().find(|(part, _)| part == self);

        match (self, named) {
            (Self::Spacer(number), _) => write!(formatter, "spacer-{number}"),
            (Self::Separator(number), _) => write!(formatter, "separator-{number}"),
            (Self::Own(number), _) => write!(formatter, "own-{number}"),
            (_, Some((_, name))) => formatter.write_str(name),
            (_, None) => Ok(()),
        }
    }
}

impl<'de> Deserialize<'de> for Part {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(NameOfAnItem)
    }
}

impl de::Visitor<'_> for NameOfAnItem {
    type Value = Part;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an item of the taskbar")
    }

    fn visit_str<E: de::Error>(self, name: &str) -> Result<Part, E> {
        Part::called(name).ok_or_else(|| E::invalid_value(de::Unexpected::Str(name), &self))
    }
}

impl Serialize for Part {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Panel {
    pub fn items(&self) -> Vec<Part> {
        let gone = self.gone();
        let mut items = self.clock_as_one();

        if self.removed.is_none() {
            stand_after_the_signs(&mut items);
        }

        for part in Part::USUALLY {
            if part.comes_back_by_itself() && !items.contains(&part) && !gone.contains(&part) {
                items.insert(place_among(&items, part), part);
            }
        }

        items.retain(|part| match part {
            Part::Own(number) => self.own.iter().any(|own| own.number == *number),
            _ => true,
        });
        items
    }

    pub fn clock_shows(&self) -> ClockShows {
        let has = |part| self.parts.contains(&part);

        self.clock
            .shows
            .unwrap_or_else(|| match (has(Part::Day), has(Part::Time)) {
                _ if self.removed.is_some() => ClockShows::DateAndTime,
                (true, false) => ClockShows::Date,
                (false, true) if self.parts != Part::USUALLY => ClockShows::Time,
                _ => ClockShows::DateAndTime,
            })
    }

    pub fn moves(&mut self, part: Part, place: usize) {
        self.settle_the_items();
        self.parts.retain(|known| *known != part);
        self.parts.insert(place.min(self.parts.len()), part);
        self.forget_that_it_was_removed(part);
    }

    pub fn removes(&mut self, part: Part) {
        self.settle_the_items();
        self.parts.retain(|known| *known != part);

        if let Part::Own(number) = part {
            self.own.retain(|own| own.number != number);
        } else if part.comes_back_by_itself() {
            self.forget_that_it_was_removed(part);
            self.removed.get_or_insert_default().push(part);
        }
    }

    pub fn brings(&mut self, part: Part) {
        self.settle_the_items();

        if !self.parts.contains(&part) {
            self.parts.insert(place_among(&self.parts, part), part);
        }

        self.forget_that_it_was_removed(part);
    }

    pub fn turn(&mut self, part: Part) {
        if self.items().contains(&part) {
            self.removes(part);
        } else {
            self.brings(part);
        }
    }

    pub fn has_items_as_at_first(&mut self) {
        self.parts = Part::USUALLY.to_vec();
        self.removed = None;
        self.own.clear();
        self.clock = Clock::default();
        self.apps = Apps::default();
        self.own_apps = BTreeMap::new();
        self.tray = Tray::default();
        self.player = Player::default();
        self.desks_look = DesksLook::default();
        self.progress_look = ProgressLook::default();
    }

    pub fn own_item(&self, number: u8) -> Option<&OwnItem> {
        self.own.iter().find(|own| own.number == number)
    }

    pub fn adds_an_own(&mut self, item: OwnItem) -> Option<Part> {
        let number = (1..=Part::MOST_OF_A_KIND)
            .find(|number| !self.own.iter().any(|own| own.number == *number))?;

        self.settle_the_items();
        self.own.push(OwnItem { number, ..item });
        Some(Part::Own(number))
    }

    fn clock_as_one(&self) -> Vec<Part> {
        let mut has_a_clock = false;

        self.parts
            .iter()
            .filter_map(|part| {
                let is_a_clock = matches!(part, Part::Day | Part::Time);

                if !is_a_clock {
                    return Some(*part);
                }

                (!std::mem::replace(&mut has_a_clock, true)).then_some(Part::Time)
            })
            .collect()
    }

    fn gone(&self) -> Vec<Part> {
        let has = |part| self.parts.contains(&part);

        self.removed.clone().unwrap_or_else(|| {
            Part::USUALLY
                .into_iter()
                .filter(|part| {
                    part.was_known_before_removals_were_kept()
                        || part.was_among_the_signs() && !has(Part::Signs)
                })
                .filter(|part| !has(*part))
                .collect()
        })
    }

    fn settle_the_items(&mut self) {
        let shows = self.clock_shows();

        if shows != ClockShows::DateAndTime {
            self.clock.shows = Some(shows);
        }

        let gone = self.gone();

        self.parts = self.items();
        self.removed = Some(gone);
    }

    fn forget_that_it_was_removed(&mut self, part: Part) {
        if let Some(removed) = &mut self.removed {
            removed.retain(|known| *known != part);
        }
    }
}

pub(crate) fn usually_behind_the_arrow() -> Vec<String> {
    [OwnSign::Clipboard, OwnSign::LitScreen]
        .map(|sign| sign.id().to_owned())
        .into()
}

fn stand_after_the_signs(items: &mut [Part]) {
    let Some(signs) = items.iter().position(|part| *part == Part::Signs) else {
        return;
    };
    let before = items[..signs]
        .iter()
        .rev()
        .take_while(|part| matches!(part, Part::Keyboard | Part::Clipboard))
        .count();

    items[signs - before..=signs].rotate_right(1);
}

fn place_among(items: &[Part], part: Part) -> usize {
    Part::IN_ORDER
        .iter()
        .take_while(|known| **known != part)
        .filter_map(|known| items.iter().position(|shown| shown == known))
        .max()
        .map_or(0, |last| last + 1)
}

#[cfg(test)]
mod tests {
    use super::{ClockShows, Part};
    use crate::settings::{Panel, Settings};

    fn read(text: &str) -> Panel {
        toml::from_str::<Settings>(text).unwrap().panel
    }

    #[test]
    fn a_bar_that_nobody_changed_has_every_usual_item() {
        assert_eq!(Panel::default().items(), Part::USUALLY);
        assert_eq!(Panel::default().clock_shows(), ClockShows::DateAndTime);
    }

    #[test]
    fn no_saved_order_loses_the_clock_unless_the_person_took_it_off() {
        for kept in [
            r#"["start", "windows", "space", "signs"]"#,
            "[]",
            r#"["signs", "start"]"#,
        ] {
            let mut panel = read(&format!("[panel]\nparts = {kept}"));

            assert!(panel.items().contains(&Part::Time), "{kept}");

            panel.removes(Part::Time);

            assert!(!panel.items().contains(&Part::Time), "{kept}");

            panel.moves(Part::Start, 0);

            assert!(!panel.items().contains(&Part::Time), "{kept}");

            panel.brings(Part::Time);

            assert!(panel.items().contains(&Part::Time), "{kept}");
        }
    }

    #[test]
    fn what_was_taken_off_an_older_bar_stays_off_and_what_is_new_comes() {
        let panel = read(
            r#"[panel]
parts = ["start", "windows", "space", "signs", "day", "time"]"#,
        );

        assert_eq!(
            panel.items(),
            [
                Part::Start,
                Part::Windows,
                Part::Space,
                Part::Progress,
                Part::Player,
                Part::Signs,
                Part::Status,
                Part::Desks,
                Part::Time,
            ]
        );
    }

    #[test]
    fn a_bar_without_a_tray_gets_nothing_back_that_was_among_its_icons() {
        let panel = read(
            r#"[panel]
parts = ["start", "windows", "space", "time"]"#,
        );

        assert_eq!(
            panel.items(),
            [
                Part::Start,
                Part::Windows,
                Part::Space,
                Part::Desks,
                Part::Time,
            ]
        );
    }

    #[test]
    fn the_keyboard_and_the_clipboard_of_an_older_bar_stand_after_the_icons_of_programs() {
        let older =
            r#"parts = ["start", "windows", "space", "keyboard", "clipboard", "signs", "time"]"#;
        let mut panel = read(&format!("[panel]\n{older}"));
        let among = |panel: &Panel, wanted: [Part; 3]| {
            panel.items().windows(3).any(|three| three == wanted)
        };

        assert!(among(
            &panel,
            [Part::Signs, Part::Keyboard, Part::Clipboard]
        ));

        let before = panel
            .items()
            .iter()
            .position(|part| *part == Part::Signs)
            .unwrap();

        panel.moves(Part::Clipboard, before);

        assert!(among(
            &panel,
            [Part::Clipboard, Part::Signs, Part::Keyboard]
        ));
    }

    #[test]
    fn a_date_and_a_time_of_an_older_bar_are_one_clock_that_shows_what_they_did() {
        for (kept, shows) in [
            (r#"["start", "day", "time"]"#, ClockShows::DateAndTime),
            (r#"["start", "time"]"#, ClockShows::Time),
            (r#"["day", "start"]"#, ClockShows::Date),
        ] {
            let mut panel = read(&format!("[panel]\nparts = {kept}"));
            let clocks = |panel: &Panel| {
                panel
                    .items()
                    .iter()
                    .filter(|part| **part == Part::Time)
                    .count()
            };

            assert_eq!((panel.clock_shows(), clocks(&panel)), (shows, 1), "{kept}");

            panel.moves(Part::Start, 1);

            assert_eq!((panel.clock_shows(), clocks(&panel)), (shows, 1), "{kept}");
        }
    }

    #[test]
    fn an_item_is_moved_to_its_place_among_the_others() {
        let mut panel = Panel::default();

        panel.moves(Part::Time, 0);
        panel.moves(Part::Start, 2);

        assert_eq!(panel.items()[..3], [Part::Time, Part::Windows, Part::Start]);
        assert_eq!(panel.items().len(), Part::USUALLY.len());
    }

    #[test]
    fn spaces_and_lines_can_be_had_more_than_once_and_are_read_again() {
        let mut panel = Panel::default();

        for _ in 0..3 {
            let space = Part::another_space(&panel.items()).unwrap();
            let line = Part::another_line(&panel.items()).unwrap();

            panel.moves(space, 0);
            panel.moves(line, 0);
        }

        for part in panel.items() {
            assert_eq!(Part::called(&part.to_string()), Some(part));
        }

        assert_eq!(panel.items().len(), Part::USUALLY.len() + 6);
    }
}
