use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::HashMap,
    fmt,
    rc::Rc,
    sync::Arc,
};

use vde_config::{Settings, Text};
use vde_core::{Chord, Rgb, is_found_in};
use vde_widgets::{Entry, Icon, Number};
use vde_words::common;

use crate::{
    element::{Area, Drops, Element, Leaf, Setting, Stepper, Typing},
    in_a_card,
};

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

pub enum Lies<M> {
    Ruled,
    InACard(Option<Box<Element<M>>>),
}

pub struct Group<M> {
    pub name: String,
    pub body: Body<M>,
    pub lies: Lies<M>,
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

        sought.iter().all(|word| is_found_in(&words, word))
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
            Body::Rows(rows) => Body::Rows(
                rows.into_iter()
                    .map(|row| Row {
                        element: row.element.told_apart_by(&self.name),
                        ..row
                    })
                    .collect(),
            ),
            free @ Body::Free(_) => free,
        };

        if let Lies::InACard(end) = self.lies {
            return view_in_a_card(self.name, body, end);
        }

        let body = match body {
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
            lies: Lies::Ruled,
        });
    }

    pub fn card(&mut self, name: impl Into<String>, end: Option<Element<M>>, rows: Vec<Row<M>>) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Rows(rows),
            lies: Lies::InACard(end.map(Box::new)),
        });
    }

    pub fn headed(
        &mut self,
        name: impl Into<String>,
        end: Option<Element<M>>,
        element: Element<M>,
    ) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Free(Box::new(element)),
            lies: Lies::InACard(end.map(Box::new)),
        });
    }

    pub fn free(&mut self, name: impl Into<String>, element: Element<M>) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Free(Box::new(element)),
            lies: Lies::Ruled,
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

    pub fn switch_between<T: Kept>(
        &mut self,
        name: &str,
        about: &str,
        (off, on): (T, T),
        lens: impl Lens<T>,
    ) -> Row<M> {
        let is_on = self.now(lens.clone()) == on;
        let turned = Change::to(lens.clone(), if is_on { off } else { on }).into();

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
            of: String::new(),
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
            of: String::new(),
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
            of: String::new(),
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
            of: String::new(),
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
        let every: Vec<T> = all.iter().map(|(part, _)| part.clone()).collect();

        let order = as_last_seen(&lens, &shown, &every);

        let swapped = |from: usize, to: Option<usize>| {
            let to = to.filter(|to| *to < shown.len())?;
            let mut parts = shown.clone();

            parts.swap(from, to);
            Some(M::from(Change::to(lens.clone(), parts)))
        };

        order
            .iter()
            .filter_map(|part| {
                let (_, name) = all.iter().find(|(known, _)| known == part)?;
                let place = shown.iter().position(|one| one == part);
                let up = place.and_then(|place| swapped(place, place.checked_sub(1)));
                let down = place.and_then(|place| swapped(place, place.checked_add(1)));
                let switch = Setting::Switch {
                    is_on: place.is_some(),
                    turned: turned(&lens, part, place.is_none(), &order).into(),
                };

                Some(Row::of(
                    name,
                    "",
                    Element::row(vec![
                        Element::icon(Icon::Up, up).told(common::move_up()),
                        Element::icon(Icon::Down, down).told(common::move_down()),
                        Element::setting(*name, "", switch, None),
                    ]),
                ))
            })
            .collect()
    }

    pub fn some_of<T: Kept>(&mut self, all: &[(T, &str)], lens: impl Lens<Vec<T>>) -> Vec<Row<M>> {
        let shown = self.now(lens.clone());
        let every: Vec<T> = all.iter().map(|(part, _)| part.clone()).collect();

        all.iter()
            .map(|(part, name)| {
                let is_on = shown.contains(part);
                let turned = turned(&lens, part, !is_on, &every).into();

                Row::of(name, "", Element::switch(*name, is_on, turned))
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

fn view_in_a_card<M>(name: String, body: Body<M>, end: Option<Box<Element<M>>>) -> Element<M> {
    const ABOVE_A_NAME: f32 = 8.0;
    const BELOW_A_NAME: f32 = 6.0;
    const LINE: f32 = 20.0;

    let body = match body {
        Body::Free(element) => *element,
        Body::Rows(rows) => in_a_card::card(
            format!("card of {name}"),
            rows.into_iter().map(|row| row.element).collect(),
        ),
    };

    if name.is_empty() {
        return body;
    }

    let head = [Element::label(name.clone()), Element::Spread]
        .into_iter()
        .chain(end.map(|end| Element::as_tall_as(LINE, *end)))
        .collect();
    let head = Element::from(Area {
        least: LINE,
        ..Area::of(format!("head of {name}"), Element::row(head))
    });

    Element::gliding(
        name,
        Element::stacked(vec![
            Element::gap(ABOVE_A_NAME),
            head,
            Element::gap(BELOW_A_NAME),
            body,
        ]),
    )
}

pub fn heading<M>(text: impl Into<String>) -> Element<M> {
    Element::label(text)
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

fn turned<T: Kept>(lens: &impl Lens<Vec<T>>, part: &T, is_on: bool, order: &[T]) -> Change {
    let (lens, part, order) = (lens.clone(), part.clone(), order.to_vec());

    Change::by(move |settings| {
        let shown = lens(settings);

        shown.retain(|one| *one != part);

        if is_on {
            let before = order.iter().take_while(|one| **one != part);
            let place = before
                .filter_map(|one| shown.iter().position(|other| other == one))
                .max()
                .map_or(0, |last| last + 1);

            shown.insert(place, part.clone());
        }
    })
}

fn as_last_seen<T: Kept, L: Lens<Vec<T>>>(_: &L, shown: &[T], every: &[T]) -> Vec<T> {
    thread_local! {
        static SEEN: RefCell<HashMap<TypeId, Box<dyn Any>>> = RefCell::default();
    }

    SEEN.with_borrow_mut(|seen| {
        let list = TypeId::of::<L>();
        let before = seen
            .get(&list)
            .and_then(|order| order.downcast_ref::<Vec<T>>());
        let order = match before {
            Some(before) => in_the_same_places(before, shown),
            None => among_their_neighbors(shown, every),
        };

        seen.insert(list, Box::new(order.clone()));
        order
    })
}

fn in_the_same_places<T: Kept>(before: &[T], shown: &[T]) -> Vec<T> {
    let mut next = shown.iter();

    let mut order: Vec<T> = before
        .iter()
        .filter_map(|part| {
            if shown.contains(part) {
                next.next().cloned()
            } else {
                Some(part.clone())
            }
        })
        .collect();

    order.extend(next.cloned());
    order
}

fn among_their_neighbors<T: Kept>(shown: &[T], every: &[T]) -> Vec<T> {
    let mut order = shown.to_vec();

    for (at, part) in every.iter().enumerate() {
        if order.contains(part) {
            continue;
        }

        let place = at
            .checked_sub(1)
            .and_then(|before| order.iter().position(|one| *one == every[before]))
            .map_or(0, |before| before + 1);

        order.insert(place, part.clone());
    }

    order
}

#[cfg(test)]
mod tests {
    use vde_config::{Settings, StartPlace};

    use super::{Change, Row, Sheet};
    use crate::element::{Element, Setting};

    const EVERY: [(StartPlace, &str); 4] = [
        (StartPlace::Home, "Home"),
        (StartPlace::Music, "Music"),
        (StartPlace::Videos, "Videos"),
        (StartPlace::Settings, "Settings"),
    ];

    fn places(settings: &Settings) -> Vec<(String, bool, Change)> {
        let switched = |row: Row<Change>| {
            let Element::Several(_, parts) = row.element else {
                return None;
            };

            parts.into_iter().find_map(|part| match part {
                Element::Setting {
                    control: Setting::Switch { is_on, turned },
                    ..
                } => Some((row.name.clone(), is_on, turned)),
                _ => None,
            })
        };

        Sheet::of(settings)
            .in_order(&EVERY, |settings: &mut Settings| &mut settings.start.places)
            .into_iter()
            .filter_map(switched)
            .collect()
    }

    fn names(settings: &Settings) -> Vec<String> {
        places(settings)
            .into_iter()
            .map(|(name, ..)| name)
            .collect()
    }

    #[test]
    fn a_row_stays_where_it_is_while_it_is_turned_off_and_on() {
        let mut settings = Settings::default();

        settings.start.places = vec![StartPlace::Settings, StartPlace::Home, StartPlace::Music];

        let order = ["Settings", "Home", "Music", "Videos"];

        assert_eq!(names(&settings), order);

        for at in [0, 1, 0, 3, 2, 1, 3, 2, 0] {
            let (_, was_on, turned) = places(&settings).swap_remove(at);

            turned.make(&mut settings);

            assert_eq!(names(&settings), order);
            assert_eq!(places(&settings)[at].1, !was_on);
        }
    }

    #[test]
    fn a_row_that_is_moved_passes_those_that_are_off() {
        let mut settings = Settings::default();

        settings.start.places = vec![StartPlace::Home, StartPlace::Settings];

        assert_eq!(names(&settings), ["Home", "Music", "Videos", "Settings"]);

        settings.start.places.swap(0, 1);

        assert_eq!(names(&settings), ["Settings", "Music", "Videos", "Home"]);
    }

    #[test]
    fn two_switches_turned_before_the_page_is_made_anew_both_hold() {
        let mut settings = Settings::default();

        settings.start.places = vec![StartPlace::Home];

        let page = places(&settings);

        page[1].2.make(&mut settings);
        page[3].2.make(&mut settings);

        assert_eq!(
            settings.start.places,
            [StartPlace::Home, StartPlace::Music, StartPlace::Settings]
        );
    }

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
