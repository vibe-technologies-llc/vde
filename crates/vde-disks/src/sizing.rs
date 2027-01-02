use std::rc::Rc;

use vde_toolkit::{
    Area, Element, FieldEnd, Tone, Typing, Wide,
    widgets::{Number, Size},
};
use vde_words::sized;

use crate::{
    app::Message,
    parts::{View, small, text},
    words,
};

pub const MEBIBYTE: u64 = 1 << 20;
const GIGABYTE: f64 = 1e9;
const WIDE: f32 = 140.0;

#[derive(Clone, Debug)]
pub struct Sizing {
    pub least: u64,
    pub most: u64,
    size: u64,
    typed: String,
}

impl Sizing {
    pub fn of(size: u64, least: u64, most: u64) -> Self {
        Self {
            typed: written(size),
            size,
            least,
            most,
        }
    }

    pub fn size(&self) -> Option<u64> {
        (self.least..=self.most)
            .contains(&self.size)
            .then_some(self.size)
    }

    pub const fn now(&self) -> u64 {
        self.size
    }

    fn slid_to(&self, gigabytes: f64) -> Self {
        let size = self.whole(gigabytes).clamp(self.least, self.most);

        Self::of(size, self.least, self.most)
    }

    pub fn typed(&self, typed: String) -> Self {
        let size = vde_words::numbers()
            .read(&typed)
            .map_or(0, |gigabytes| self.whole(gigabytes));

        Self {
            size,
            typed,
            ..*self
        }
    }

    fn whole(&self, gigabytes: f64) -> u64 {
        for bound in [self.most, self.least] {
            if (gigabytes - told(bound)).abs() < 0.005 {
                return bound;
            }
        }

        (gigabytes * GIGABYTE) as u64 / MEBIBYTE * MEBIBYTE
    }

    pub fn stepped_to(&self, bytes: f64) -> Self {
        let step = self.step();

        self.slid_to((bytes / GIGABYTE / step).round() * step)
    }

    pub fn stepped_by(&self, steps: f64) -> Self {
        self.stepped_to(self.size as f64 + steps * self.step() * GIGABYTE)
    }

    const fn step(&self) -> f64 {
        const LARGE: u64 = 100_000_000_000;

        if self.most > LARGE { 1.0 } else { 0.1 }
    }

    fn field(&self, wide: f32, changed: impl Fn(Self) -> Message + 'static) -> View {
        let kept = self.clone();

        let field = Element::Typing(Typing {
            key: "size".to_owned(),
            text: self.typed.clone(),
            unless_typed: String::new(),
            icon: None,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| changed(kept.typed(text))),
            takes_the_keys: false,
            entered: None,
        })
        .ended(FieldEnd::Told(words::gigabytes().to_owned()));

        Area {
            wide: Wide::Fixed(wide),
            ..Area::of("size-field", field)
        }
        .into()
    }

    const fn tone(&self) -> Tone {
        if self.size >= self.least && self.size <= self.most {
            Tone::Faint
        } else {
            Tone::Danger
        }
    }

    pub fn in_a_row(
        &self,
        name: &str,
        wide: f32,
        changed: impl Fn(Self) -> Message + 'static,
    ) -> Vec<View> {
        let bounds = format!(
            "{} \u{b7} {}",
            words::at_least(sized(self.least)),
            words::at_most(sized(self.most))
        );

        vec![
            text(name, Size::Plain, Tone::Plain, false),
            self.field(wide, changed),
            Element::toned(bounds, self.tone()),
        ]
    }

    pub fn view(
        &self,
        name: &str,
        changed: impl Fn(Self) -> Message + Clone + 'static,
    ) -> [View; 3] {
        let field = self.field(WIDE, changed.clone());
        let kept = self.clone();
        let slider = Element::Track(
            Number {
                value: told(self.size).clamp(told(self.least), told(self.most)),
                least: told(self.least),
                most: told(self.most),
                step: self.step(),
                unit: words::gigabytes(),
                is_whole: false,
                is_slid: true,
                is_said_at_the_end: false,
            },
            Rc::new(move |gigabytes| changed(kept.slid_to(gigabytes))),
        );

        let tone = self.tone();

        [
            Element::row(vec![
                text(name, Size::Plain, Tone::Plain, false),
                Element::Spread,
                field,
            ]),
            slider,
            Element::row(vec![
                small(words::at_least(sized(self.least)), tone),
                Element::Spread,
                small(words::at_most(sized(self.most)), tone),
            ]),
        ]
    }
}

fn told(bytes: u64) -> f64 {
    (bytes as f64 / GIGABYTE * 100.0).round() / 100.0
}

fn written(bytes: u64) -> String {
    vde_words::numbers().shortest(told(bytes), 2)
}
