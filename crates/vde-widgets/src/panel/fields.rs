use vde_core::{Chord, Rgb};
use vde_words::{mid_sentence, numbers};

use super::Shown;
use crate::{Icon, Word, words};

const KIND: &str = "kind";

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Yes(bool),
    Number(i64),
    Fraction(f64),
    Text(String),
    Several(Vec<String>),
    Pairs(Vec<(String, String)>),
    AsMade,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub name: &'static str,
    pub icon: Icon,
    pub groups: Vec<&'static str>,
    pub head: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number {
    pub value: f64,
    pub least: f64,
    pub most: f64,
    pub step: f64,
    pub unit: &'static str,
    pub is_whole: bool,
    pub is_slid: bool,
    pub is_said_at_the_end: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub options: Vec<String>,
    pub chosen: String,
    pub sought: &'static str,
    pub nothing: &'static str,
    pub heading: &'static str,
    pub are_families: bool,
    pub is_beside: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kinds {
    pub label: &'static str,
    pub about: &'static str,
    pub names: &'static [&'static str],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub kind: usize,
    pub when: Option<&'static str>,
    pub ground: Rgb,
    pub ink: Rgb,
    pub words: Vec<Word>,
    pub said: Said,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cards {
    pub cards: Vec<Card>,
    pub chosen: String,
    pub kinds: Option<Kinds>,
    pub can_be_copied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub icon: Icon,
    pub is_on: bool,
    pub shown_with: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub leaves_out: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticks {
    pub ticks: Vec<Tick>,
    pub presets: Vec<Preset>,
    pub chips: &'static [&'static str],
    pub groups: Vec<Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Switch { is_on: bool, turned: Said },
    Choice(Vec<(&'static str, Said)>, usize),
    Kinds(&'static [&'static str], usize),
    Number(Number),
    Pick(Pick),
    Text(String, &'static str),
    Chords(Vec<Chord>),
    Button(&'static str),
    Cards(Cards),
    Ticks(Ticks),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub section: usize,
    pub group: &'static str,
    pub key: String,
    pub label: &'static str,
    pub about: &'static str,
    pub control: Control,
    pub needs: Option<&'static str>,
    pub is_said: bool,
    pub is_a_change: bool,
}

impl Number {
    pub fn at(self, value: f64) -> Self {
        Self { value, ..self }
    }

    pub fn shown(&self) -> String {
        match self.unit {
            "%" => words::percent(numbers().decimal(self.value * 100.0, 0)),
            "s" if self.value == 0.0 => words::never().to_owned(),
            "" => grouped(self.value),
            unit => with_unit(&grouped(self.value), unit),
        }
    }

    pub fn written(&self) -> String {
        if self.unit == "%" {
            numbers().decimal(self.value * 100.0, 0)
        } else {
            grouped(self.value)
        }
    }

    pub fn unit_beside(&self) -> String {
        with_unit("", self.unit)
            .trim_end()
            .trim_matches(char::is_control)
            .to_owned()
    }

    pub fn read(&self, written: &str) -> Option<f64> {
        let shown_unit = with_unit("", self.unit);
        let bare = written
            .trim()
            .trim_end_matches(self.unit)
            .trim_end_matches(shown_unit.trim())
            .trim();

        let number = typed_number(bare)?;
        let value = if self.unit == "%" {
            number / 100.0
        } else {
            number
        };
        let value = value.clamp(self.least, self.most);

        Some(if self.is_whole { value.round() } else { value })
    }

    pub fn said(&self) -> Said {
        if self.is_whole {
            Said::Number(self.value as i64)
        } else {
            Said::Fraction(rounded(self.value))
        }
    }

    pub fn stepped(self, by: f64) -> Self {
        let next = (((self.value + by * self.step) / self.step).round() * self.step)
            .clamp(self.least.min(self.value), self.most.max(self.value));

        self.settled_at(next)
    }

    pub fn at_a_share(self, share: f64) -> Option<Self> {
        let wanted = self.least + (self.most - self.least) * share.clamp(0.0, 1.0);
        let next = ((wanted / self.step).round() * self.step).clamp(self.least, self.most);

        ((next - self.value).abs() > self.step / 2.0).then(|| self.settled_at(next))
    }

    pub fn share(&self) -> f32 {
        ((self.value - self.least) / (self.most - self.least)).clamp(0.0, 1.0) as f32
    }

    fn settled_at(self, value: f64) -> Self {
        self.at(if self.is_whole {
            value.trunc()
        } else {
            rounded(value)
        })
    }
}

impl Ticks {
    fn left_out(&self) -> Vec<usize> {
        (0..self.ticks.len())
            .filter(|place| !self.ticks[*place].is_on)
            .collect()
    }

    fn said(&self, left_out: &[usize]) -> Said {
        if left_out.is_empty() {
            return Said::AsMade;
        }

        Said::Several(
            left_out
                .iter()
                .map(|place| self.ticks[*place].key.to_owned())
                .collect(),
        )
    }

    pub fn turned_at(&self, place: usize) -> Option<Said> {
        let mut turned = self.clone();

        let tick = turned.ticks.get_mut(place)?;

        tick.is_on = !tick.is_on;
        Some(turned.said(&turned.left_out()))
    }
}

impl Control {
    pub const fn switch(is_on: bool) -> Self {
        Self::Switch {
            is_on,
            turned: Said::Yes(!is_on),
        }
    }

    pub fn shown(&self) -> String {
        match self {
            Self::Switch { is_on: true, .. } => words::switched_on().to_owned(),
            Self::Switch { .. } => words::switched_off().to_owned(),
            Self::Choice(options, chosen) => mid_sentence(options[*chosen].0),
            Self::Kinds(names, chosen) => mid_sentence(names[*chosen]),
            Self::Pick(pick) => pick.chosen.clone(),
            Self::Text(text, unless_said) if text.is_empty() => (*unless_said).to_owned(),
            Self::Text(text, _) => text.clone(),
            Self::Cards(_) => String::new(),
            Self::Button(name) => (*name).to_owned(),
            Self::Number(number) => number.shown(),

            Self::Ticks(Ticks { ticks, .. }) => {
                let shown = ticks.iter().filter(|tick| tick.is_on).count();

                words::ticked_of(ticks.len() as u64, shown as u64)
            }

            Self::Chords(chords) if chords.is_empty() => words::no_chords().to_owned(),
            Self::Chords(chords) => chords
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>()
                .join("  "),
        }
    }

    pub fn names(&self) -> Vec<&'static str> {
        match self {
            Self::Choice(options, _) => options.iter().map(|(name, _)| *name).collect(),
            Self::Kinds(names, _) => names.to_vec(),
            Self::Ticks(ticks) => ticks.presets.iter().map(|preset| preset.name).collect(),
            _ => Vec::new(),
        }
    }

    pub fn chosen(&self) -> Option<usize> {
        match self {
            Self::Choice(_, chosen) | Self::Kinds(_, chosen) => Some(*chosen),

            Self::Ticks(ticks) => {
                let left_out = ticks.left_out();

                ticks
                    .presets
                    .iter()
                    .position(|preset| preset.leaves_out == left_out)
            }

            _ => None,
        }
    }

    pub fn said_by(&self, option: usize) -> Option<Said> {
        if self.chosen() == Some(option) {
            return None;
        }

        match self {
            Self::Choice(options, _) => options.get(option).map(|(_, said)| said.clone()),
            Self::Ticks(ticks) => ticks
                .presets
                .get(option)
                .map(|preset| ticks.said(&preset.leaves_out)),
            _ => None,
        }
    }

    pub const fn number(&self) -> Option<Number> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn at_the_value(self, value: f64) -> Self {
        match self {
            Self::Number(number) => Self::Number(number.at(value)),
            other => other,
        }
    }
}

impl Field {
    pub fn new(
        key: &str,
        label: &'static str,
        about: &'static str,
        control: Control,
        as_made: &Control,
    ) -> Self {
        Self {
            section: 0,
            group: "",
            key: key.to_owned(),
            label,
            about,
            needs: None,
            is_said: control != *as_made,
            is_a_change: true,
            control,
        }
    }

    pub(super) fn of_kinds(cards: &Self, kinds: &Kinds, chosen: usize) -> Self {
        Self {
            key: format!("{KIND} {}", cards.key),
            label: kinds.label,
            about: kinds.about,
            control: Control::Kinds(kinds.names, chosen),
            needs: None,
            is_said: false,
            ..*cards
        }
    }

    pub(super) fn is_beside_in(&self, shown: Shown) -> bool {
        matches!(&self.control, Control::Pick(pick) if pick.is_beside) && shown != Shown::Changed
    }

    pub(super) fn answers_to(&self, words: &str, section: &str) -> bool {
        let options = match &self.control {
            Control::Choice(options, _) => options
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<&str>>()
                .join(" "),
            Control::Chords(_) => self.control.shown(),
            Control::Ticks(ticks) => ticks
                .ticks
                .iter()
                .map(|tick| tick.name)
                .collect::<Vec<&str>>()
                .join(" "),
            _ => String::new(),
        };
        let all = format!(
            "{} {} {} {section} {} {options}",
            self.label, self.about, self.key, self.group
        )
        .to_lowercase();

        words
            .to_lowercase()
            .split_whitespace()
            .all(|word| all.contains(word))
    }

    pub(super) fn is_struck_by(&self, chord: Chord) -> bool {
        matches!(&self.control, Control::Chords(chords) if chords.contains(&chord))
    }
}

fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub(super) fn sample_points() -> String {
    with_unit(&numbers().decimal(100.5, 1), "pt")
}

fn grouped(value: f64) -> String {
    numbers().shortest(value, 2)
}

fn with_unit(value: &str, unit: &str) -> String {
    match unit {
        "%" => words::percent(value),
        "pt" => words::points(value),
        "px" => words::pixels(value),
        "s" => words::seconds(value),
        "ms" => words::milliseconds(value),
        "h" => words::hours(value),
        "K" => words::kelvin(value),
        "nits" => words::nits(value),
        "/s" => words::per_second(value),
        other => format!("{value} {other}"),
    }
}

fn typed_number(typed: &str) -> Option<f64> {
    let has_a_comma_for_a_mark = typed.split_once(',').is_some_and(|(whole, part)| {
        part.len() != 3 && !part.contains([',', '.']) && !whole.contains('.')
    });

    if has_a_comma_for_a_mark {
        typed
            .replace(',', ".")
            .replace(char::is_whitespace, "")
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
    } else {
        numbers().read(typed)
    }
}

#[cfg(test)]
mod tests {
    use super::{Number, Preset, Said, Tick, Ticks};
    use crate::Icon;

    const SHARE: Number = Number {
        value: 0.5,
        least: 0.0,
        most: 1.0,
        step: 0.05,
        unit: "%",
        is_whole: false,
        is_slid: true,
        is_said_at_the_end: false,
    };
    const POINTS: Number = Number {
        value: 12.0,
        least: 4.0,
        most: 96.0,
        step: 0.5,
        unit: "pt",
        is_whole: false,
        is_slid: false,
        is_said_at_the_end: false,
    };

    #[test]
    fn a_number_is_read_as_people_write_it() {
        for (written, read) in [
            ("1,5", Some(4.0)),
            ("12,5", Some(12.5)),
            (" 13.25 pt", Some(13.25)),
            ("1 000", Some(96.0)),
            ("", None),
            ("twelve", None),
            ("inf", None),
        ] {
            assert_eq!(POINTS.read(written), read, "{written}");
        }

        assert_eq!(SHARE.read("35 %"), Some(0.35));
        assert_eq!(SHARE.written(), "50");
    }

    #[test]
    fn a_number_is_stepped_and_slid_to_whole_steps_within_its_ends() {
        assert_eq!(POINTS.stepped(1.0).value, 12.5);
        assert_eq!(POINTS.at(95.9).stepped(1.0).value, 96.0);
        assert_eq!(SHARE.at_a_share(0.333).unwrap().value, 0.35);
        assert_eq!(SHARE.at_a_share(0.51), None);
        assert_eq!(SHARE.at_a_share(9.0).unwrap().said(), Said::Fraction(1.0));
    }

    #[test]
    fn a_tick_turned_off_is_told_among_those_left_out_and_none_left_out_is_as_made() {
        let tick = |key, is_on| Tick {
            key,
            name: key,
            about: "",
            icon: Icon::Check,
            is_on,
            shown_with: None,
        };
        let ticks = Ticks {
            ticks: vec![tick("one", true), tick("two", false)],
            presets: vec![Preset {
                name: "All",
                leaves_out: Vec::new(),
            }],
            chips: &[],
            groups: vec![vec![0, 1]],
        };

        assert_eq!(
            ticks.turned_at(0),
            Some(Said::Several(vec!["one".to_owned(), "two".to_owned()]))
        );
        assert_eq!(ticks.turned_at(1), Some(Said::AsMade));
        assert_eq!(ticks.turned_at(2), None);
    }
}
