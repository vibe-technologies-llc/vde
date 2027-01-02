use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::HashMap,
    fmt,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use vde_config::{Settings, Text};
use vde_core::{Chord, Rgb, is_found_in};
use vde_widgets::{Entry, Icon, Number};
use vde_words::common;

use crate::{
    element::{
        Area, Drops, Element, Ground, Leaf, Menus, Room, Setting, Shuffle, Stepper, Tone, Typing,
    },
    in_a_card::{self, BESIDE, CardRow},
};

pub const POINTS: f64 = 10.0;
pub const MARKED: &str = "marked setting";

thread_local! {
    static SEEN: RefCell<HashMap<TypeId, Box<dyn Any>>> = RefCell::default();
}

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
    pub opens: Option<Box<Opens<M>>>,
}

#[derive(Clone)]
pub struct Fold<M> {
    pub key: String,
    pub is_open: bool,
    pub turned: M,
}

pub struct Head<M> {
    pub lead: Option<Element<M>>,
    pub name: String,
    pub about: String,
    pub end: Vec<Element<M>>,
}

pub struct Opens<M> {
    pub is_only_to_open: bool,
    pub fold: Fold<M>,
    pub head: Head<M>,
    pub rows: Vec<Row<M>>,
}

pub enum Body<M> {
    Rows(Vec<Row<M>>),
    Free(Box<Element<M>>),
}

pub enum Lies<M> {
    Ruled,
    InACard(Option<Box<Element<M>>>),
    AsAPicture { below: f32 },
    AsANote,
    OnlyFound,
}

pub struct Group<M> {
    pub name: String,
    pub body: Body<M>,
    pub lies: Lies<M>,
}

pub struct Carried<M> {
    pub key: String,
    pub name: String,
    pub lead: Option<Element<M>>,
    pub end: Vec<Element<M>>,
    pub means: Option<M>,
    pub place: usize,
    pub last: usize,
    pub others: Vec<Entry<M>>,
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

impl<M> Head<M> {
    pub fn of(name: impl Into<String>, about: impl Into<String>, end: Vec<Element<M>>) -> Self {
        Self {
            lead: None,
            name: name.into(),
            about: about.into(),
            end,
        }
    }

    #[must_use]
    pub fn with_a_sign(self, icon: Icon) -> Self {
        Self {
            lead: Some(in_a_card::sign(icon, Tone::Faint)),
            ..self
        }
    }

    fn is_told_in_two_lines(&self) -> bool {
        !self.about.is_empty()
    }

    fn parts(self) -> Vec<Element<M>> {
        self.lead
            .into_iter()
            .chain([in_a_card::words(self.name, self.about)])
            .chain(self.end)
            .collect()
    }
}

impl<M: Clone> Opens<M> {
    fn drawn(self, group: &str) -> Element<M> {
        const BELOW: f32 = 8.0;
        const BESIDE_THE_SIGN: f32 = 30.0;
        const ROW: f32 = 36.0;

        let Self {
            fold, head, rows, ..
        } = self;
        let (name, beside) = (
            head.name.clone(),
            head.lead.as_ref().map_or(0.0, |_| BESIDE_THE_SIGN),
        );
        let caret = if fold.is_open { Icon::Up } else { Icon::Down };
        let least = if head.is_told_in_two_lines() {
            CardRow::<M>::TWO_LINES
        } else {
            CardRow::<M>::ONE_LINE
        };
        let mut parts = head.parts();

        parts.push(in_a_card::small_sign(caret, Tone::Faint));

        let row = CardRow {
            least,
            named: Some(name),
            means: Some(fold.turned),
            ..CardRow::of(format!("fold {}", fold.key), parts)
        }
        .view();

        let ground = if fold.is_open {
            Ground::Unfolded
        } else {
            Ground::Folded
        };
        let below = rows.into_iter().enumerate().map(|(place, row)| {
            let (element, is_chosen) = match row.element {
                Element::Area(area) if area.key == MARKED => (area.inner, true),
                element => (element, false),
            };
            let room = Room {
                before: BESIDE + beside,
                after: BESIDE,
                ..Room::default()
            };

            Area {
                least: ROW,
                is_chosen,
                ..Area::of(
                    format!("row {place} of {}", fold.key),
                    Element::with_room(room, element.told_apart_by(group)),
                )
            }
            .into()
        });

        let below = fold.is_open.then(|| {
            Element::gliding(
                format!("opened {}", fold.key),
                Element::stacked(below.chain([Element::gap(BELOW)]).collect()),
            )
        });

        Area {
            ground,
            ..Area::of(
                format!("folds {}", fold.key),
                Element::stacked([row].into_iter().chain(below).collect()),
            )
        }
        .into()
    }
}

impl<M> Row<M> {
    pub fn of(name: &str, about: &str, element: Element<M>) -> Self {
        Self {
            name: name.to_owned(),
            about: about.to_owned(),
            element,
            opens: None,
        }
    }

    pub fn opening(head: Head<M>, fold: Fold<M>, rows: Vec<Self>) -> Self
    where
        M: Clone,
    {
        const BETWEEN: u16 = 12;

        let (name, about) = (head.name.clone(), head.about.clone());

        let element = Element::apart(
            BETWEEN,
            Head {
                lead: head.lead.clone(),
                name: name.clone(),
                about: about.clone(),
                end: head.end.clone(),
            }
            .parts(),
        );

        Self {
            name,
            about,
            element,
            opens: Some(Box::new(Opens {
                is_only_to_open: head.end.is_empty(),
                fold,
                head,
                rows,
            })),
        }
    }

    #[must_use]
    pub fn only_to_open(mut self) -> Self {
        if let Some(opens) = &mut self.opens {
            opens.is_only_to_open = true;
        }

        self
    }

    #[must_use]
    pub fn with_a_sign(self, icon: Icon) -> Self {
        self.after(in_a_card::sign(icon, Tone::Faint))
    }

    #[must_use]
    pub fn after(self, lead: Element<M>) -> Self {
        const BETWEEN: u16 = 12;

        Self {
            element: Element::apart(BETWEEN, vec![lead, self.element]),
            ..self
        }
    }

    #[must_use]
    pub fn briefly(self) -> Self {
        Self {
            element: self.element.with_its_setting(|_, about, _| about.clear()),
            ..self
        }
    }

    #[must_use]
    pub fn shown_as(self, shown: &str) -> Self {
        Self {
            element: self
                .element
                .with_its_setting(|name, _, _| shown.clone_into(name)),
            ..self
        }
    }

    pub fn can_be_found(&self) -> bool {
        let only_opens = self
            .opens
            .as_ref()
            .is_some_and(|opens| opens.is_only_to_open);

        !self.name.is_empty() && !only_opens
    }

    fn drawn(self, group: &str) -> Element<M>
    where
        M: Clone,
    {
        match self.opens {
            Some(opens) => opens.drawn(group),
            None => self.element.told_apart_by(group),
        }
    }

    pub fn is_about(&self, sought: &[String]) -> bool {
        let words = format!("{} {}", self.name, self.about).to_lowercase();

        sought.iter().all(|word| is_found_in(&words, word))
    }
}

impl<M: Clone> Group<M> {
    #[must_use]
    pub fn with_one_marked(self, name: &str) -> Self {
        fn marked<M>(row: Row<M>) -> Row<M> {
            Row {
                element: Element::from(Area {
                    is_chosen: true,
                    ..Area::of(MARKED, row.element)
                }),
                ..row
            }
        }

        let mark = |row: Row<M>| {
            if row.name == name {
                return marked(row);
            }

            let opens = row.opens.map(|opens| {
                let rows = opens
                    .rows
                    .into_iter()
                    .map(|row| if row.name == name { marked(row) } else { row });

                Box::new(Opens {
                    rows: rows.collect(),
                    ..*opens
                })
            });

            Row { opens, ..row }
        };

        Self {
            body: match self.body {
                Body::Rows(rows) => Body::Rows(rows.into_iter().map(mark).collect()),
                free @ Body::Free(_) => free,
            },
            ..self
        }
    }

    pub fn every_row(self) -> Vec<Row<M>> {
        let Body::Rows(rows) = self.body else {
            return Vec::new();
        };

        rows.into_iter()
            .flat_map(|mut row| {
                let below = row
                    .opens
                    .as_mut()
                    .map(|opens| std::mem::take(&mut opens.rows));

                std::iter::once(row).chain(below.into_iter().flatten())
            })
            .filter(Row::can_be_found)
            .collect()
    }

    pub fn fold_over(&self, name: &str) -> Option<&Fold<M>> {
        let Body::Rows(rows) = &self.body else {
            return None;
        };

        rows.iter()
            .filter_map(|row| row.opens.as_ref())
            .find(|opens| opens.rows.iter().any(|row| row.name == name))
            .map(|opens| &opens.fold)
    }

    pub fn has_a_row(&self, name: &str) -> bool {
        let Body::Rows(rows) = &self.body else {
            return false;
        };

        rows.iter().any(|row| row.name == name) || self.fold_over(name).is_some()
    }

    pub fn view(self) -> Element<M> {
        const ABOVE_A_NAME: f32 = 8.0;

        if self.name.is_empty() {
            self.laid()
        } else {
            Element::stacked(vec![Element::gap(ABOVE_A_NAME), self.laid()])
        }
    }

    fn laid(self) -> Element<M> {
        let end = match self.lies {
            Lies::InACard(end) => end,
            _ => None,
        };
        let body = match self.body {
            Body::Free(element) => *element,

            Body::Rows(rows) => {
                let rows = rows.into_iter().map(|row| {
                    let is_marked = row.opens.is_some()
                        && matches!(&row.element, Element::Area(area) if area.key == MARKED);
                    let drawn = row.drawn(&self.name);

                    if is_marked {
                        Element::from(Area {
                            is_chosen: true,
                            ..Area::of(MARKED, drawn)
                        })
                    } else {
                        drawn
                    }
                });

                Element::Rows(rows.collect())
            }
        };

        headed(self.name, body, end)
    }

    fn room_above(&self, before: &Lies<M>) -> f32 {
        const ABOVE_A_NAME: f32 = 18.0;
        const ABOVE_A_NOTE: f32 = 12.0;
        const BETWEEN: f32 = 8.0;

        match (&self.lies, before) {
            (Lies::AsANote, _) => ABOVE_A_NOTE,
            _ if !self.name.is_empty() => ABOVE_A_NAME,
            (_, Lies::AsAPicture { below }) => *below,
            (_, Lies::AsANote) => ABOVE_A_NOTE,
            _ => BETWEEN,
        }
    }
}

pub fn laid<M: Clone>(groups: Vec<Group<M>>) -> Element<M> {
    Element::stacked(apart(groups).into_iter().flat_map(both).collect())
}

pub fn laid_with_a_part<M: Clone>(
    groups: Vec<Group<M>>,
    part: Range<usize>,
    wrapped: impl FnOnce(Element<M>) -> Element<M>,
) -> Element<M> {
    let mut above = apart(groups);

    let below = above.split_off(part.end.min(above.len()));
    let mut within = above.split_off(part.start.min(above.len()));

    let room = within.first_mut().and_then(|(room, _)| room.take());
    let within = wrapped(Element::stacked(
        within.into_iter().flat_map(both).collect(),
    ));

    Element::stacked(
        above
            .into_iter()
            .chain([(room, within)])
            .chain(below)
            .flat_map(both)
            .collect(),
    )
}

fn apart<M: Clone>(groups: Vec<Group<M>>) -> Vec<(Option<f32>, Element<M>)> {
    let mut before: Option<Lies<M>> = None;

    groups
        .into_iter()
        .filter(|group| !matches!(group.lies, Lies::OnlyFound))
        .map(|group| {
            let room = before.as_ref().map(|before| group.room_above(before));

            before = Some(match &group.lies {
                Lies::AsAPicture { below } => Lies::AsAPicture { below: *below },
                Lies::AsANote => Lies::AsANote,
                _ => Lies::Ruled,
            });
            (room, group.laid())
        })
        .collect()
}

fn both<M>((room, element): (Option<f32>, Element<M>)) -> impl Iterator<Item = Element<M>> {
    room.map(Element::gap).into_iter().chain([element])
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

    pub fn picture(&mut self, name: impl Into<String>, below: f32, element: Element<M>) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Free(Box::new(element)),
            lies: Lies::AsAPicture { below },
        });
    }

    pub fn found(&mut self, name: impl Into<String>, rows: Vec<Row<M>>) {
        self.groups.push(Group {
            name: name.into(),
            body: Body::Rows(rows),
            lies: Lies::OnlyFound,
        });
    }

    pub fn some_with_signs<T: Kept>(
        &mut self,
        all: &[(T, &str, Icon)],
        lens: impl Lens<Vec<T>>,
    ) -> Vec<Row<M>> {
        let names: Vec<(T, &str)> = all
            .iter()
            .map(|(part, name, _)| (part.clone(), *name))
            .collect();

        self.some_of(&names, lens)
            .into_iter()
            .zip(all)
            .map(|(row, (.., sign))| row.with_a_sign(*sign))
            .collect()
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.groups.push(Group {
            name: String::new(),
            body: Body::Free(Box::new(Element::prose(text, Tone::Faint))),
            lies: Lies::AsANote,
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
        self.in_order_with_signs(all, |_| None, lens)
    }

    pub fn in_order_with_signs<T: Kept>(
        &mut self,
        all: &[(T, &str)],
        sign_of: impl Fn(&T) -> Option<Icon>,
        lens: impl Lens<Vec<T>>,
    ) -> Vec<Row<M>> {
        self.in_order_with_controls(all, sign_of, |_| None, lens)
    }

    pub fn in_order_with_controls<T: Kept>(
        &mut self,
        all: &[(T, &str)],
        sign_of: impl Fn(&T) -> Option<Icon>,
        control_of: impl Fn(&T) -> Option<Element<M>>,
        lens: impl Lens<Vec<T>>,
    ) -> Vec<Row<M>> {
        let shown = self.now(lens.clone());
        let every: Vec<T> = all.iter().map(|(part, _)| part.clone()).collect();

        let order = as_last_seen(&lens, &shown, &every);

        let last = order.len().saturating_sub(1);

        order
            .iter()
            .enumerate()
            .filter_map(|(place, part)| {
                let (_, name) = all.iter().find(|(known, _)| known == part)?;
                let is_on = shown.contains(part);
                let turned = M::from(turned(&lens, part, !is_on, &order));
                let (lens, order, part) = (lens.clone(), order.clone(), part.clone());

                let (sign, control) = (sign_of(&part), control_of(&part).filter(|_| is_on));

                let to = Rc::new(move |to: usize| {
                    M::from(carried(&lens, order.clone(), part.clone(), to))
                });

                let switch = Setting::Switch {
                    is_on,
                    turned: turned.clone(),
                };
                let row = Carried {
                    key: format!("{} {name}", std::any::type_name::<T>()),
                    name: (*name).to_owned(),
                    lead: sign.map(|sign| in_a_card::sign(sign, Tone::Faint)),
                    end: control
                        .into_iter()
                        .chain([Element::setting("", "", switch, None).called(*name)])
                        .collect(),
                    means: Some(turned),
                    place,
                    last,
                    others: Vec::new(),
                };

                Some(Row::of(name, "", row.element(to)))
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

impl<M: Clone + 'static> Carried<M> {
    pub fn element(self, to: Rc<dyn Fn(usize) -> M>) -> Element<M> {
        let Self {
            key,
            name,
            lead,
            end,
            means,
            place,
            last,
            others,
        } = self;
        let entry = |icon, text: &str, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        let up = (place > 0).then(|| entry(Icon::Up, common::move_up(), to(place - 1)));
        let down = (place < last).then(|| entry(Icon::Down, common::move_down(), to(place + 1)));

        let moves: Vec<Entry<M>> = up.into_iter().chain(down).collect();
        let entries: Vec<Vec<Entry<M>>> = [moves, others]
            .into_iter()
            .filter(|entries| !entries.is_empty())
            .collect();

        let parts = [in_a_card::sign(Icon::Grip, Tone::Faint)]
            .into_iter()
            .chain(lead)
            .chain([in_a_card::words(name.clone(), "")])
            .chain(end)
            .collect();
        let row = CardRow {
            named: Some(name),
            means,
            menu: (!entries.is_empty()).then(|| -> Menus<M> { Rc::new(move || entries.clone()) }),
            ..CardRow::of(key.clone(), parts)
        };

        row.view().shuffled(key, move |shuffle| match shuffle {
            Shuffle::To(place) => to(place),
            Shuffle::Away | Shuffle::LetGo => to(usize::MAX),
        })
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

pub fn value_of<M: Clone + 'static>(
    options: Vec<(String, M)>,
    chosen: Option<usize>,
) -> Setting<M> {
    let text = chosen
        .and_then(|chosen| options.get(chosen))
        .map_or_else(String::new, |(text, _)| text.clone());
    let entries: Vec<Entry<M>> = options
        .into_iter()
        .enumerate()
        .map(|(place, (text, means))| Entry {
            means,
            icon: if chosen == Some(place) {
                Icon::Check
            } else {
                Icon::Blank
            },
            text,
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    Setting::Drops {
        text,
        drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
    }
}

fn headed<M>(name: String, body: Element<M>, end: Option<Box<Element<M>>>) -> Element<M> {
    const BELOW_A_NAME: f32 = 6.0;
    const LINE: f32 = 20.0;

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
        Element::stacked(vec![head, Element::gap(BELOW_A_NAME), body]),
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

fn carried<T: Kept, L: Lens<Vec<T>>>(lens: &L, order: Vec<T>, part: T, to: usize) -> Change {
    let lens = lens.clone();

    Change::by(move |settings| {
        if to >= order.len() {
            return;
        }

        let mut order = order.clone();
        let shown = lens(settings);

        order.retain(|one| *one != part);
        order.insert(to.min(order.len()), part.clone());
        *shown = order
            .iter()
            .filter(|one| shown.contains(one))
            .cloned()
            .collect();
        SEEN.with_borrow_mut(|seen| seen.insert(TypeId::of::<L>(), Box::new(order)));
    })
}

fn as_last_seen<T: Kept, L: Lens<Vec<T>>>(_: &L, shown: &[T], every: &[T]) -> Vec<T> {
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

    use super::{Body, Change, Fold, Group, Head, Lies, Row, Sheet, carried, laid};
    use crate::element::{Element, Setting};

    const EVERY: [(StartPlace, &str); 4] = [
        (StartPlace::Home, "Home"),
        (StartPlace::Music, "Music"),
        (StartPlace::Videos, "Videos"),
        (StartPlace::Settings, "Settings"),
    ];

    fn places(settings: &Settings) -> Vec<(String, bool, Change)> {
        fn switch_in(element: Element<Change>) -> Option<(bool, Change)> {
            match element {
                Element::Setting {
                    control: Setting::Switch { is_on, turned },
                    ..
                } => Some((is_on, turned)),
                Element::Shuffled(_, _, inner)
                | Element::Called(_, inner)
                | Element::Around(_, inner) => switch_in(*inner),
                Element::Area(area) => switch_in(area.inner),
                Element::Several(_, parts) => parts.into_iter().find_map(switch_in),
                _ => None,
            }
        }

        let switched = |row: Row<Change>| {
            let (is_on, turned) = switch_in(row.element)?;

            Some((row.name, is_on, turned))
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
    fn a_row_that_is_carried_lies_where_it_was_let_go_also_among_those_that_are_off() {
        let mut settings = Settings::default();

        settings.start.places = vec![StartPlace::Home, StartPlace::Settings];

        let names_now = names(&settings);

        assert_eq!(names_now, ["Home", "Music", "Videos", "Settings"]);

        let order: Vec<StartPlace> = vec![
            StartPlace::Home,
            StartPlace::Music,
            StartPlace::Videos,
            StartPlace::Settings,
        ];
        let carries = |settings: &mut Settings, to: usize| {
            carried(
                &(|settings: &mut Settings| &mut settings.start.places),
                order.clone(),
                StartPlace::Settings,
                to,
            )
            .make(settings);
        };

        carries(&mut settings, 1);

        assert_eq!(
            settings.start.places,
            [StartPlace::Home, StartPlace::Settings]
        );

        carries(&mut settings, 0);

        assert_eq!(
            settings.start.places,
            [StartPlace::Settings, StartPlace::Home]
        );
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

    fn one_that_opens(is_open: bool) -> Group<u8> {
        let row = |name: &str| Row::of(name, "", Element::switch(name, true, 1));
        let fold = Fold {
            key: "more".to_owned(),
            is_open,
            turned: 2,
        };

        let opening = Row::opening(
            Head::of("More", "", Vec::new()),
            fold,
            vec![row("Inner"), row("Other")],
        );

        Group {
            name: "All".to_owned(),
            body: Body::Rows(vec![row("Outer"), opening]),
            lies: Lies::Ruled,
        }
    }

    #[test]
    fn what_lies_in_a_row_that_opens_is_found_while_it_is_shut_and_tells_which_row_to_open() {
        let group = one_that_opens(false);

        assert!(group.has_a_row("Inner"));
        assert_eq!(group.fold_over("Outer").map(|fold| &*fold.key), None);
        assert_eq!(
            group.fold_over("Inner").map(|fold| &*fold.key),
            Some("more")
        );

        let names: Vec<String> = group.every_row().into_iter().map(|row| row.name).collect();

        assert_eq!(names, ["Outer", "Inner", "Other"]);
    }

    #[test]
    fn groups_that_are_only_found_are_not_laid_on_the_page() {
        let Element::Several(_, without) = laid(vec![one_that_opens(true)]) else {
            panic!("no parts");
        };
        let hidden = Group {
            lies: Lies::OnlyFound,
            ..one_that_opens(true)
        };
        let Element::Several(_, with) = laid(vec![one_that_opens(true), hidden]) else {
            panic!("no parts");
        };

        assert_eq!(without.len(), with.len());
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
