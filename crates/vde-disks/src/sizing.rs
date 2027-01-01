use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Tone, Typing, Wide,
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

    pub fn view(
        &self,
        name: &str,
        changed: impl Fn(Self) -> Message + Clone + 'static,
    ) -> [View; 3] {
        const WIDE: f32 = 116.0;

        let (kept, says) = (self.clone(), changed.clone());

        let field = Element::Typing(Typing {
            key: "size".to_owned(),
            text: self.typed.clone(),
            unless_typed: String::new(),
            icon: None,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| says(kept.typed(text))),
            takes_the_keys: false,
            entered: None,
        });

        let kept = self.clone();
        let slider = Element::Track(
            Number {
                value: told(self.size).clamp(told(self.least), told(self.most)),
                least: told(self.least),
                most: told(self.most),
                step: if self.most > 100_000_000_000 {
                    1.0
                } else {
                    0.1
                },
                unit: words::gigabytes(),
                is_whole: false,
                is_slid: true,
                is_said_at_the_end: false,
            },
            Rc::new(move |gigabytes| changed(kept.slid_to(gigabytes))),
        );

        let tone = if self.size().is_some() {
            Tone::Faint
        } else {
            Tone::Danger
        };

        [
            Element::row(vec![
                text(name, Size::Plain, Tone::Plain, false),
                Element::Spread,
                Area {
                    wide: Wide::Fixed(WIDE),
                    ..Area::of("size-field", field)
                }
                .into(),
                Element::toned(words::gigabytes(), Tone::Faint),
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
