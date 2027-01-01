use vde_core::{Key, KeyEvent, Modifiers};
use vde_words::common;

use super::{
    Around, Asked, Doing, Panel, Shown, changed,
    fields::{Control, Field, Number, Pick, Section},
    matching, options_of,
    page::{Item, Page, Rows},
};
use crate::{Rect, words};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Reach {
    Seek,
    Section(usize),
    Changed,
    Row(usize),
    Card(usize, usize),
    SeekBeside,
    Listed(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    List,
    Heading,
    Words,
    Entry(String),
    Switch { is_on: bool },
    Tick { is_on: bool },
    Button,
    Choice,
    Number(Number),
    Item,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub key: String,
    pub reach: Option<Reach>,
    pub form: Form,
    pub name: String,
    pub about: String,
    pub rect: Rect,
    pub place: Option<(usize, usize)>,
    pub is_chosen: bool,
    pub has_the_keys: bool,
    pub is_seen: bool,
    pub parts: Vec<Self>,
}

impl Told {
    fn of(key: impl Into<String>, form: Form, name: impl Into<String>, rect: Rect) -> Self {
        Self {
            key: key.into(),
            reach: None,
            form,
            name: name.into(),
            about: String::new(),
            rect,
            place: None,
            is_chosen: false,
            has_the_keys: false,
            is_seen: true,
            parts: Vec::new(),
        }
    }

    fn reached(self, reach: Reach) -> Self {
        Self {
            reach: Some(reach),
            ..self
        }
    }

    fn about(self, about: impl Into<String>) -> Self {
        Self {
            about: about.into(),
            ..self
        }
    }

    fn holding(self, parts: Vec<Self>) -> Self {
        Self { parts, ..self }
    }

    fn placed(self, place: usize, of: usize) -> Self {
        Self {
            place: Some((place + 1, of)),
            ..self
        }
    }

    fn chosen(self, is_chosen: bool) -> Self {
        Self { is_chosen, ..self }
    }

    fn seen_within(self, view: Rect) -> Self {
        let shared = self.rect.shared_with(&view);

        Self {
            is_seen: shared.width > 0.0 && shared.height > 0.0,
            ..self
        }
    }

    fn gives_the_keys_to(&mut self, reach: Reach) {
        self.has_the_keys = self.reach == Some(reach);

        for part in &mut self.parts {
            part.gives_the_keys_to(reach);
        }
    }
}

impl Panel {
    pub fn told(&self, around: &Around<'_>) -> Vec<Told> {
        let fields = self.fields(around);
        let page = self.page(&fields, around);
        let sections = around.book.sections();
        let shown = self.shown();

        let about = match shown {
            Shown::Found => words::settings_found(fields.len() as u64),
            shown => shown.name(&sections).to_owned(),
        };
        let seek = Told::of(
            "seek",
            Form::Entry(self.seek.text.clone()),
            words::find_a_setting(),
            page.nav.seek,
        )
        .reached(Reach::Seek)
        .about(about);
        let title = Told::of("title", Form::Heading, shown.name(&sections), page.title);

        let mut all = vec![seek, self.told_sections(&sections, &page), title];
        let mut headings = page.headings.iter().peekable();
        let heading = |heading: &super::page::Heading| {
            Told::of(
                format!("heading {}", heading.text),
                Form::Heading,
                &heading.text,
                heading.rect,
            )
            .seen_within(page.view)
        };

        for (place, (field, item)) in fields.iter().zip(&page.items).enumerate() {
            if page.beside.is_some_and(|beside| beside.place == place) {
                continue;
            }

            while let Some(above) = headings.next_if(|above| above.rect.y <= item.row.y) {
                all.push(heading(above));
            }

            all.push(self.told_field(place, field, item).seen_within(page.view));
        }

        all.extend(headings.map(heading));

        if let Some(beside) = &page.beside
            && let Some(field) = fields.get(beside.place)
            && let Control::Pick(pick) = &field.control
        {
            all.extend(self.told_beside(beside, field, pick, page.search));
        }

        all.extend(self.told_listed(&fields, &page, around));

        let keys = self.keys_are_at(&fields);

        for told in &mut all {
            told.gives_the_keys_to(keys);
        }

        all
    }

    pub fn reaches(&mut self, reach: Reach, is_pressed: bool, around: &Around<'_>) -> Vec<Asked> {
        let fields = self.fields(around);
        let is_writing = matches!(self.doing, Some(Doing::Text { .. } | Doing::Number { .. }));

        self.is_led_by_keys = true;
        self.is_scrolled_by_hand = false;
        self.hover = None;

        if is_writing && self.keys_are_at(&fields) == reach {
            return Vec::new();
        }

        if let Reach::Listed(row) = reach {
            let Some(Doing::List { key, typed, .. }) = &self.doing else {
                return Vec::new();
            };

            let picked = matching(options_of(&fields, key), &typed.text)
                .get(row)
                .map(|option| changed(key, super::Said::Text((*option).clone())));

            if is_pressed {
                self.doing = None;
                return picked.into_iter().collect();
            }

            if let Some(Doing::List { at, .. }) = &mut self.doing {
                *at = row;
            }

            self.show_the_listed(around);
            return Vec::new();
        }

        let mut asked = if is_writing {
            self.typed(&KeyEvent::pressed(Key::Enter, Modifiers::NONE), around)
        } else {
            self.doing = None;
            Vec::new()
        };

        match reach {
            Reach::Seek => {
                self.focused = None;
                self.is_among_the_cards = false;
            }

            Reach::Section(section) if is_pressed => self.go_to(section),
            Reach::Changed if is_pressed => self.go_to_the_changed(),

            Reach::SeekBeside => {
                let beside = self
                    .fields(around)
                    .into_iter()
                    .enumerate()
                    .find(|(_, field)| field.is_beside_in(self.shown()));

                if let Some((place, field)) = beside {
                    self.focused = Some(place);
                    self.is_among_the_cards = false;
                    self.doing = Some(Doing::Beside { key: field.key });
                }
            }

            Reach::Row(place) | Reach::Card(place, _) => {
                let fields = self.fields(around);
                let Some(field) = fields.get(place) else {
                    return asked;
                };

                self.focused = Some(place);
                self.is_among_the_cards = matches!(reach, Reach::Card(..));
                self.card = match reach {
                    Reach::Card(_, card) => card,
                    _ => 0,
                };

                if is_pressed {
                    asked.extend(self.press(field));
                }
            }

            Reach::Section(_) | Reach::Changed | Reach::Listed(_) => return asked,
        }

        self.show_the_focused(around);
        asked
    }

    fn keys_are_at(&self, fields: &[Field]) -> Reach {
        let place_of = |wanted: &str| fields.iter().position(|field| field.key == wanted);

        match &self.doing {
            Some(Doing::Text { key, .. } | Doing::Number { key, .. } | Doing::Chord { key }) => {
                return place_of(key).map_or(Reach::Seek, Reach::Row);
            }

            Some(Doing::List { at, .. }) => return Reach::Listed(*at),
            Some(Doing::Beside { .. }) if !self.is_among_the_cards => return Reach::SeekBeside,
            Some(Doing::Beside { .. }) | None => {}
        }

        let Some((place, field)) = self
            .focused
            .and_then(|place| Some((place, fields.get(place)?)))
        else {
            return Reach::Seek;
        };
        let has_cards = matches!(field.control, Control::Cards(_) | Control::Ticks(_));

        if field.is_beside_in(self.shown()) || has_cards && self.is_among_the_cards {
            Reach::Card(place, self.card)
        } else {
            Reach::Row(place)
        }
    }

    fn told_sections(&self, sections: &[Section], page: &Page) -> Told {
        let shown = self.shown();
        let of = sections.len() + 1;

        let changes = Told::of("changed", Form::Item, words::changed(), page.nav.changed)
            .reached(Reach::Changed)
            .placed(sections.len(), of)
            .chosen(shown == Shown::Changed);

        let entries = sections
            .iter()
            .zip(&page.nav.sections)
            .enumerate()
            .map(|(place, (section, rect))| {
                Told::of(section.name, Form::Item, section.name, *rect)
                    .reached(Reach::Section(place))
                    .placed(place, of)
                    .chosen(shown == Shown::Section(place))
            })
            .chain([changes])
            .collect();

        Told::of("sections", Form::List, common::settings(), page.nav.whole).holding(entries)
    }

    fn told_field(&self, place: usize, field: &Field, item: &Item) -> Told {
        let about = field.needs.unwrap_or(field.about);
        let line = |form: Form, name: &str| {
            Told::of(field.key.as_str(), form, name, item.row)
                .reached(Reach::Row(place))
                .about(about)
        };
        let shown = || words::named_and_shown(field.label, field.control.shown());

        match &self.doing {
            Some(Doing::Text { key, field: typed } | Doing::Number { key, typed, .. })
                if *key == field.key =>
            {
                return line(Form::Entry(typed.text.clone()), field.label);
            }

            Some(Doing::Chord { key }) if *key == field.key => {
                return line(Form::Button, field.label).about(words::press_the_new_keys());
            }

            _ => {}
        }

        let part = |card: usize, of: usize, form: Form, name: &str| {
            Told::of(
                format!("{} {name}", field.key),
                form,
                name,
                item.cards.rect(card),
            )
            .reached(Reach::Card(place, card))
            .placed(card, of)
        };

        match &field.control {
            Control::Switch { is_on, .. } => line(Form::Switch { is_on: *is_on }, field.label),
            Control::Button(name) => line(Form::Button, name).about(
                [field.label, about]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .reduce(words::listed)
                    .unwrap_or_default(),
            ),
            Control::Number(number) => line(Form::Number(*number), field.label),

            Control::Cards(cards) => line(Form::List, field.label).holding(
                cards
                    .cards
                    .iter()
                    .enumerate()
                    .map(|(card, shown)| {
                        part(card, cards.cards.len(), Form::Item, &shown.name)
                            .chosen(shown.name == cards.chosen)
                    })
                    .collect(),
            ),

            Control::Ticks(ticks) => line(Form::Choice, &shown()).holding(
                ticks
                    .ticks
                    .iter()
                    .enumerate()
                    .map(|(card, tick)| {
                        let form = Form::Tick { is_on: tick.is_on };

                        part(card, ticks.ticks.len(), form, tick.name).about(tick.about)
                    })
                    .collect(),
            ),

            Control::Choice(..) | Control::Kinds(..) | Control::Pick(_) => {
                line(Form::Choice, &shown())
            }

            Control::Text(..) | Control::Chords(_) => line(Form::Button, &shown()),
        }
    }

    fn told_beside(
        &self,
        beside: &Rows,
        field: &Field,
        pick: &Pick,
        search: Option<Rect>,
    ) -> Vec<Told> {
        let search = search.map(|rect| {
            Told::of(
                format!("{} seek", field.key),
                Form::Entry(self.sought_beside.text.clone()),
                pick.sought,
                rect,
            )
            .reached(Reach::SeekBeside)
        });
        let of = pick.options.len();

        let options = if pick.options.is_empty() {
            vec![Told::of(
                format!("{} nothing", field.key),
                Form::Words,
                pick.nothing,
                beside.within,
            )]
        } else {
            pick.options
                .iter()
                .enumerate()
                .map(|(row, option)| {
                    Told::of(
                        format!("{} {option}", field.key),
                        Form::Item,
                        option,
                        beside.rows.rect(row),
                    )
                    .reached(Reach::Card(beside.place, row))
                    .placed(row, of)
                    .chosen(*option == pick.chosen)
                    .seen_within(beside.within)
                })
                .collect()
        };
        let list = Told::of(field.key.as_str(), Form::List, field.label, beside.within)
            .about(field.needs.unwrap_or(field.about))
            .holding(options);

        search.into_iter().chain([list]).collect()
    }

    fn told_listed(&self, fields: &[Field], page: &Page, around: &Around<'_>) -> Option<Told> {
        let listed = self.listed(fields, page, around)?;
        let Some(Doing::List { key, typed, at, .. }) = &self.doing else {
            return None;
        };
        let field = fields.iter().find(|field| field.key == *key)?;

        let options = matching(options_of(fields, key), &typed.text);
        let of = options.len();

        let mut parts: Vec<Told> = options
            .into_iter()
            .enumerate()
            .map(|(row, option)| {
                Told::of(
                    format!("{key} listed {option}"),
                    Form::Item,
                    option,
                    listed.rows.rows.rect(row),
                )
                .reached(Reach::Listed(row))
                .placed(row, of)
                .chosen(row == *at)
                .seen_within(listed.rows.within)
            })
            .collect();

        if parts.is_empty() {
            let nothing = Told::of(
                format!("{key} listed nothing"),
                Form::Words,
                words::nothing_found(),
                listed.rows.within,
            );

            parts.push(nothing.reached(Reach::Listed(*at)));
        }

        Some(
            Told::of(
                format!("{key} listed"),
                Form::List,
                field.label,
                listed.whole,
            )
            .holding(parts),
        )
    }
}
