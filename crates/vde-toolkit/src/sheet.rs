use std::{fmt, rc::Rc, sync::Arc};

use vde_config::{Settings, Text};
use vde_core::{Chord, Rgb};
use vde_widgets::{Entry, Icon, Number};
use vde_words::common;

use crate::element::{Area, Drops, Element, Leaf, Setting, Stepper, Text as Written, Tone, Typing};

pub const POINTS: f64 = 10.0;
pub const MARKED: &str = "marked setting";

pub trait Lens<T>:
    for<'a> Fn(&'a mut Settings) -> &'a mut T + Clone + Send + Sync + 'static
{
}

impl<T, L> Lens<T> for L where
    L: for<'a> Fn(&'a mut Settings) -> &'a mut T + Clone + Send + Sync + 'static
{
}

pub trait Kept: Clone + PartialEq + Send + Sync + 'static {}

impl<T: Clone + PartialEq + Send + Sync + 'static> Kept for T {}

#[derive(Clone)]
pub struct Change(Arc<dyn Fn(&mut Settings) + Send + Sync>);

#[derive(Clone, Copy, Debug)]
pub struct Reach<T> {
    pub least: T,
    pub most: T,
    pub step: f64,
    pub unit: &'static str,
}

pub struct Row<M> {
    pub name: String,
    pub about: String,
    pub element: Element<M>,
}

pub enum Body<M> {
    Rows(Vec<Row<M>>),
    Free(Box<Element<M>>),
}

pub struct Group<M> {
    pub name: String,
    pub body: Body<M>,
}

pub struct Sheet<M> {
    now: Settings,
    usual: Settings,
    pub groups: Vec<Group<M>>,
}

impl fmt::Debug for Change {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Change")
    }
}

impl Change {
    pub fn by(change: impl Fn(&mut Settings) + Send + Sync + 'static) -> Self {
        Self(Arc::new(change))
    }

    pub fn to<T: Kept>(lens: impl Lens<T>, value: T) -> Self {
        Self::by(move |settings| *lens(settings) = value.clone())
    }

    pub fn make(&self, settings: &mut Settings) {
        (self.0)(settings);
    }
}

impl<M> Row<M> {
    pub fn of(name: &str, about: &str, element: Element<M>) -> Self {
        Self {
            name: name.to_owned(),
            about: about.to_owned(),
            element,
        }
    }

    pub fn is_about(&self, sought: &[String]) -> bool {
        let words = format!("{} {}", self.name, self.about).to_lowercase();

        sought.iter().all(|word| words.contains(word))
    }
}

impl<M> Group<M> {
    #[must_use]
    pub fn with_one_marked(self, name: &str) -> Self {
        let mark = |row: Row<M>| {
            if row.name != name {
                return row;
            }

            Row {
                element: Element::from(Area {
                    is_chosen: true,
                    ..Area::of(MARKED, row.element)
                }),
                ..row
            }
        };

        Self {
            body: match self.body {
                Body::Rows(rows) => Body::Rows(rows.into_iter().map(mark).collect()),
                free @ Body::Free(_) => free,
            },
            ..self
        }
    }

    pub fn view(self) -> Element<M> {
        const ABOVE_A_NAME: f32 = 4.0;

        let body = match self.body {
            Body::Free(element) => *element,
            Body::Rows(rows) => Element::Rows(rows.into_iter().map(|row| row.element).collect()),
        };

        if self.name.is_empty() {
            return body;
        }

        let key = self.name.clone();

        Element::gliding(
            key,
            Element::column(vec![Element::gap(ABOVE_A_NAME), heading(self.name), body]),
        )
    }
}

impl<M: From<Change> + Clone + 'static> Sheet<M> {
    pub fn of(settings: &Settings) -> Self {
        Self {
            now: settings.clone(),
            usual: Settings::default(),
            groups: Vec::new(),
        }
    }

    pub fn group(&mut self, name: impl Into<String>, rows: Vec<Row<M>>) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Rows(rows),
        });
    }

    pub fn free(&mut self, name: impl Into<String>, element: Element<M>) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Free(Box::new(element)),
        });
    }

    pub fn now<T: Kept>(&mut self, lens: impl Lens<T>) -> T {
        lens(&mut self.now).clone()
    }

    pub fn is_usually<T: Kept>(&mut self, lens: impl Lens<T>, usual: T) {
        *lens(&mut self.usual) = usual;
    }

    fn undo<T: Kept>(&mut self, lens: impl Lens<T>) -> Option<M> {
        let usual = lens(&mut self.usual).clone();

        (*lens(&mut self.now) != usual).then(|| Change::to(lens, usual).into())
    }

    fn row<T: Kept>(
        &mut self,
        (name, about): (&str, &str),
        control: Setting<M>,
        lens: impl Lens<T>,
    ) -> Row<M> {
        let undo = self.undo(lens);

        Row::of(name, about, Element::setting(name, about, control, undo))
    }

    pub fn switch(&mut self, name: &str, about: &str, lens: impl Lens<bool>) -> Row<M> {
        let is_on = self.now(lens.clone());
        let turned = Change::to(lens.clone(), !is_on).into();

        self.row((name, about), Setting::Switch { is_on, turned }, lens)
    }

    pub fn choice<T: Kept>(
        &mut self,
        name: &str,
        about: &str,
        options: &[(&str, T)],
        lens: impl Lens<T>,
    ) -> Row<M> {
        let now = self.now(lens.clone());
        let control = Setting::Choice {
            chosen: options.iter().position(|(_, value)| *value == now),
            options: options
                .iter()
                .map(|(name, value)| {
                    let change = Change::to(lens.clone(), value.clone());

                    ((*name).to_owned(), change.into())
                })
                .collect(),
        };

        self.row((name, about), control, lens)
    }

    pub fn drops<T: Kept>(
        &mut self,
        name: &str,
        about: &str,
        options: Vec<(String, T)>,
        lens: impl Lens<T>,
    ) -> Row<M> {
        self.dotted_drops((name, about), None, options, lens)
    }

    pub fn dotted_drops<T: Kept>(
        &mut self,
        (name, about): (&str, &str),
        dot: Option<Rgb>,
        options: Vec<(String, T)>,
        lens: impl Lens<T>,
    ) -> Row<M> {
        let now = self.now(lens.clone());
        let text = options
            .iter()
            .find(|(_, value)| *value == now)
            .map(|(name, _)| name.clone())
            .unwrap_or_default();
        let changed = lens.clone();

        let menu = Rc::new(move || {
            let entries = options
                .iter()
                .map(|(name, value)| Entry {
                    means: Change::to(changed.clone(), value.clone()).into(),
                    icon: if *value == now {
                        Icon::Check
                    } else {
                        Icon::Blank
                    },
                    text: name.clone(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                })
                .collect();

            vec![entries]
        });
        let drops = match dot {
            Some(dot) => Drops::Dotted(dot, menu),
            None => Drops::Menu(menu),
        };
        let control = Setting::Drops { text, drops };

        self.row((name, about), control, lens)
    }

    pub fn leaf<T: Kept>(
        &mut self,
        name: &str,
        about: &str,
        (text, leaf): (String, &'static str),
        lens: impl Lens<T>,
    ) -> Row<M> {
        let control = Setting::Drops {
            text,
            drops: Drops::Leaf(leaf),
        };

        self.row((name, about), control, lens)
    }

    pub fn stepped<T: Kept>(
        &mut self,
        name: &str,
        stepper: Stepper<M>,
        lens: impl Lens<T>,
    ) -> Row<M> {
        self.row((name, ""), Setting::Stepped(stepper), lens)
    }

    pub fn number(
        &mut self,
        name: &str,
        about: &str,
        reach: Reach<u32>,
        lens: impl Lens<u32>,
    ) -> Row<M> {
        let value = self.now(lens.clone()).clamp(reach.least, reach.most);
        let changed = lens.clone();
        let control = Setting::Slider {
            number: Number {
                value: value.into(),
                least: reach.least.into(),
                most: reach.most.into(),
                step: reach.step,
                unit: reach.unit,
                is_whole: true,
                is_slid: true,
                is_said_at_the_end: false,
            },
            slid: Rc::new(move |value| Change::to(changed.clone(), value.round() as u32).into()),
        };

        self.row((name, about), control, lens)
    }

    pub fn percent(&mut self, name: &str, about: &str, most: u32, lens: impl Lens<u32>) -> Row<M> {
        const WHOLE: f64 = 100.0;

        let value = self.now(lens.clone()).min(most);
        let changed = lens.clone();
        let control = Setting::Slider {
            number: Number {
                value: f64::from(value) / WHOLE,
                least: 0.0,
                most: f64::from(most) / WHOLE,
                step: 1.0 / WHOLE,
                unit: "%",
                is_whole: false,
                is_slid: true,
                is_said_at_the_end: false,
            },
            slid: Rc::new(move |value| {
                Change::to(changed.clone(), (value * WHOLE).round() as u32).into()
            }),
        };

        self.row((name, about), control, lens)
    }

    pub fn share(
        &mut self,
        name: &str,
        about: &str,
        reach: Reach<f64>,
        lens: impl Lens<f64>,
    ) -> Row<M> {
        let current = self.now(lens.clone());
        let value = if current.is_finite() {
            current
        } else {
            *lens(&mut self.usual)
        }
        .clamp(reach.least, reach.most);
        let changed = lens.clone();
        let control = Setting::Slider {
            number: Number {
                value,
                least: reach.least,
                most: reach.most,
                step: reach.step,
                unit: reach.unit,
                is_whole: false,
                is_slid: true,
                is_said_at_the_end: false,
            },
            slid: Rc::new(move |value| {
                let rounded = (value * 100.0).round() / 100.0;

                Change::to(changed.clone(), rounded).into()
            }),
        };

        self.row((name, about), control, lens)
    }

    pub fn slid(
        (name, about): (&str, &str),
        (value, reach): (f64, Reach<f64>),
        undo: Option<Change>,
        change: impl Fn(f64) -> Change + 'static,
    ) -> Row<M> {
        let control = Setting::Slider {
            number: Number {
                value: value.clamp(reach.least, reach.most),
                least: reach.least,
                most: reach.most,
                step: reach.step,
                unit: reach.unit,
                is_whole: false,
                is_slid: true,
                is_said_at_the_end: false,
            },
            slid: Rc::new(move |value| change(value).into()),
        };

        Row::of(
            name,
            about,
            Element::setting(name, about, control, undo.map(M::from)),
        )
    }

    pub fn chords(
        &mut self,
        name: &str,
        chords: Vec<Chord>,
        undo: Option<M>,
        struck: impl Fn(Option<Chord>) -> M + 'static,
    ) -> Row<M> {
        let control = Setting::Chords {
            chords,
            struck: Rc::new(struck),
        };

        Row::of(name, "", Element::setting(name, "", control, undo))
    }

    pub fn in_order<T: Kept>(&mut self, all: &[(T, &str)], lens: impl Lens<Vec<T>>) -> Vec<Row<M>> {
        let shown = self.now(lens.clone());
        let name_of = |part: &T| {
            all.iter()
                .find(|(known, _)| known == part)
                .map(|(_, name)| *name)
        };

        let becomes = |parts: Vec<T>| M::from(Change::to(lens.clone(), parts));
        let goes = |from: usize, to: Option<usize>| {
            let to = to.filter(|to| *to < shown.len())?;
            let mut parts = shown.clone();

            parts.swap(from, to);
            Some(becomes(parts))
        };

        let row = |name: &str, place: Option<usize>, turned: Vec<T>| {
            let up = place.and_then(|place| goes(place, place.checked_sub(1)));
            let down = place.and_then(|place| goes(place, place.checked_add(1)));
            let switch = Setting::Switch {
                is_on: place.is_some(),
                turned: becomes(turned),
            };

            Row::of(
                name,
                "",
                Element::row(vec![
                    Element::icon(Icon::Up, up).told(common::move_up()),
                    Element::icon(Icon::Down, down).told(common::move_down()),
                    Element::setting(name, "", switch, None),
                ]),
            )
        };

        let on = shown.iter().enumerate().filter_map(|(place, part)| {
            let others = shown.iter().filter(|other| *other != part).cloned();

            Some(row(name_of(part)?, Some(place), others.collect()))
        });
        let off = all
            .iter()
            .filter(|(part, _)| !shown.contains(part))
            .map(|(part, name)| {
                let with_it = shown.iter().cloned().chain([part.clone()]);

                row(name, None, with_it.collect())
            });

        on.chain(off).collect()
    }

    pub fn some_of<T: Kept>(&mut self, all: &[(T, &str)], lens: impl Lens<Vec<T>>) -> Vec<Row<M>> {
        let shown = self.now(lens.clone());

        all.iter()
            .map(|(part, name)| {
                let parts: Vec<T> = all
                    .iter()
                    .map(|(other, _)| other)
                    .filter(|other| shown.contains(other) != (*other == part))
                    .cloned()
                    .collect();
                let turned = Change::to(lens.clone(), parts).into();

                Row::of(
                    name,
                    "",
                    Element::switch(*name, shown.contains(part), turned),
                )
            })
            .collect()
    }
}

impl Reach<f64> {
    pub const OF_LETTERS: Self = Self {
        least: Text::SMALLEST * POINTS,
        most: Text::LARGEST * POINTS,
        step: 0.5,
        unit: "pt",
    };
}

pub fn ticked<M>(text: String, is_chosen: bool, means: M) -> Element<M> {
    Element::Entry(Entry {
        means,
        icon: if is_chosen { Icon::Check } else { Icon::Blank },
        text,
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    })
}

pub fn to_choose_from<M: 'static>(
    options: Vec<(String, M)>,
    sought: &str,
    typed: Option<fn(String) -> M>,
    shown: impl Fn(String, M) -> Element<M>,
) -> Leaf<M> {
    const MOST: usize = 300;
    const WIDE: f32 = 240.0;
    const TALLEST: f32 = 420.0;

    let search = typed.map(|typed| search("sought in the leaf", sought, common::search(), typed));
    let sought = sought.trim().to_lowercase();
    let (first, then): (Vec<_>, Vec<_>) = options
        .into_iter()
        .filter(|(name, _)| name.to_lowercase().contains(&sought))
        .partition(|(name, _)| name.to_lowercase().starts_with(&sought));

    let found = first
        .into_iter()
        .chain(then)
        .take(MOST)
        .map(|(text, means)| shown(text, means))
        .collect();

    Leaf {
        view: Element::column(
            search
                .into_iter()
                .chain([Element::scrolled("options", Element::column(found))])
                .collect(),
        ),
        wide: WIDE,
        tallest: TALLEST,
    }
}

pub fn heading<M>(text: impl Into<String>) -> Element<M> {
    Element::Text(Written {
        text: text.into(),
        tone: Tone::Faint,
        is_bold: true,
        ..Written::default()
    })
}

pub fn field<M>(
    key: &str,
    text: &str,
    unless_typed: &str,
    typed: impl Fn(String) -> M + 'static,
) -> Typing<M> {
    Typing {
        key: key.to_owned(),
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(typed),
        entered: None,
    }
}

pub fn search<M>(
    key: &str,
    text: &str,
    unless_typed: &str,
    typed: impl Fn(String) -> M + 'static,
) -> Element<M> {
    Element::Typing(Typing {
        icon: Some(Icon::Search),
        takes_the_keys: true,
        ..field(key, text, unless_typed, typed)
    })
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;

    use super::{Change, Sheet};

    #[test]
    fn a_row_changes_what_it_shows_and_offers_the_usual_once_it_is_another() {
        let mut settings = Settings::default();

        let before = settings.panel.is_stacked;

        assert!(
            Sheet::<Change>::of(&settings)
                .undo(|settings| &mut settings.panel.is_stacked)
                .is_none()
        );

        Change::to(
            |settings: &mut Settings| &mut settings.panel.is_stacked,
            !before,
        )
        .make(&mut settings);

        assert_eq!(settings.panel.is_stacked, !before);
        assert!(
            Sheet::<Change>::of(&settings)
                .undo(|settings| &mut settings.panel.is_stacked)
                .is_some()
        );
    }
}
