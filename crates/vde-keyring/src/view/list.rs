use std::rc::Rc;

use vde_toolkit::{Area, Element, Many, Room, Tone, Wide, widgets::Icon};
use vde_vault::{Listed, Outcome, Place, Read};

use super::Seen;
use crate::{
    app::{GROUP, Keyring, Message, row_key},
    looking::Faces,
    menus::MenusOfItems,
    model::{self, At, Group, Held, Holds},
    parts::{
        View, faint, fill, fixed, icon, in_two_lines, name_with_a_mark, pictured, small, stacked,
    },
    times::Times,
    words,
};

const PICTURE: f32 = 24.0;
const READER: f32 = 16.0;
const BETWEEN: u16 = 12;
const AROUND: f32 = 8.0;

struct Rows {
    faces: Rc<Faces>,
    times: Times,
    menus: MenusOfItems,
    in_hand: Option<Place>,
    query: String,
    text_share: f32,
    tall: f32,
}

struct Asked {
    listed: Rc<Listed>,
    faces: Rc<Faces>,
    times: Times,
    gone: Vec<Place>,
    reads: Vec<Read>,
    text_share: f32,
    tall: f32,
    wide_of_a_time: f32,
}

pub fn of_items(app: &Keyring, seen: &Seen) -> View {
    let rows = Rc::new(Rows {
        faces: Rc::clone(&app.faces),
        times: app.times.clone(),
        menus: app.menus_of_items(),
        in_hand: seen.in_hand.clone(),
        query: app.query.clone(),
        text_share: app.text_share,
        tall: tall_of_a_row(app.text_share),
    });
    let mut all = Vec::new();

    for group in &seen.groups {
        let is_folded = app.is_folded(&group.key);

        all.push(heading(&group.key, &called(app, group), is_folded));

        if !is_folded {
            all.extend(Rows::laid(&rows, &group.rows));
        }
    }

    scrolled(format!("items of {:?}", app.page), all)
}

pub fn of_what_was_asked(app: &Keyring) -> Option<View> {
    let is_wanted = |read: &&Read| {
        (!app.shows_only_the_refused || read.came_of_it != Outcome::Read)
            && app
                .lately_of
                .as_ref()
                .is_none_or(|program| model::is_about(&app.listed, &app.gone, read, program))
    };
    let reads: Vec<Read> = app
        .listed
        .lately
        .iter()
        .filter(is_wanted)
        .cloned()
        .collect();

    if reads.is_empty() {
        return None;
    }

    let asked = Rc::new(Asked {
        listed: Rc::clone(&app.listed),
        faces: Rc::clone(&app.faces),
        times: app.times.clone(),
        gone: app.gone.clone(),
        reads,
        text_share: app.text_share,
        tall: tall_of_a_row(app.text_share),
        wide_of_a_time: app.times.widest_clock() * app.text_share.max(1.0),
    });
    let mut all = Vec::new();
    let mut from = 0;

    while let Some(first) = asked.reads.get(from) {
        let day = asked.times.date(first.at);
        let many = asked.reads[from..]
            .iter()
            .take_while(|read| asked.times.date(read.at) == day)
            .count();
        let key = format!("day:{day}");
        let is_folded = app.is_folded(&key);

        all.push(heading(&key, &app.times.heading(day), is_folded));

        if !is_folded {
            let of_the_day = Rc::clone(&asked);

            all.push(many_rows(many, asked.tall, move |at| {
                of_the_day.view(from + at)
            }));
        }

        from += many;
    }

    Some(scrolled("what was asked".to_owned(), all))
}

fn tall_of_a_row(text_share: f32) -> f32 {
    const TALL: f32 = 48.0;
    const GROWS_BY: f32 = 30.0;

    (TALL + (text_share - 1.0).max(0.0) * GROWS_BY).round()
}

fn scrolled(key: String, all: Vec<View>) -> View {
    let room = Room {
        before: AROUND,
        after: AROUND,
        above: 4.0,
        below: 8.0,
    };

    Element::scrolled(key, Element::with_room(room, stacked(all)))
}

fn many_rows(count: usize, tall: f32, made: impl Fn(usize) -> View + 'static) -> View {
    Element::Many(Many {
        count,
        wide: None,
        tall,
        is_a_table: true,
        made: Rc::new(made),
        picks: None,
        naming: None,
        named: None,
    })
}

fn called(app: &Keyring, group: &Group) -> String {
    match &group.holds {
        Holds::WhatItSaved => words::what_it_keeps().to_owned(),
        Holds::WhatItMayRead => words::allowed_for_good().to_owned(),
        Holds::OfTheProgram(program) => app.faces.called(program),
    }
}

fn heading(key: &str, name: &str, is_folded: bool) -> View {
    const TALL: f32 = 32.0;
    const CARET: f32 = 12.0;

    let caret = if is_folded { Icon::Right } else { Icon::Down };

    Area {
        around: (AROUND, 0.0),
        least: TALL,
        means: Some(Message::FoldsAGroup(key.to_owned())),
        ..Area::of(
            format!("{GROUP}{key}"),
            Element::apart(
                8,
                vec![
                    icon(caret, CARET, Tone::Faint),
                    fill(format!("{GROUP}{key}:name"), Element::label(name)),
                ],
            ),
        )
    }
    .into()
}

impl Rows {
    fn laid(rows: &Rc<Self>, places: &[At]) -> Vec<View> {
        let in_hand = places.iter().position(|at| {
            rows.in_hand
                .as_ref()
                .zip(at.held(&rows.menus.listed))
                .is_some_and(|(place, held)| held.is_at(place))
        });
        let some = |places: &[At]| {
            let (rows, places) = (Rc::clone(rows), places.to_vec());

            (!places.is_empty())
                .then(|| many_rows(places.len(), rows.tall, move |at| rows.view(places[at])))
        };

        let Some(at) = in_hand else {
            return some(places).into_iter().collect();
        };

        some(&places[..at])
            .into_iter()
            .chain([rows.view(places[at])])
            .chain(some(&places[at + 1..]))
            .collect()
    }

    fn view(&self, at: At) -> View {
        at.held(&self.menus.listed)
            .map_or(Element::Spread, |held| self.row(held))
    }

    fn is_chosen(&self, place: &Place) -> bool {
        if self.menus.chosen.is_empty() {
            self.in_hand.as_ref() == Some(place)
        } else {
            self.menus.chosen.contains(place)
        }
    }

    fn row(&self, held: Held<'_>) -> View {
        let place = held.place();
        let key = row_key(&place);
        let is_chosen = self.is_chosen(&place);
        let item = held.item;
        let marked = if self.query.is_empty() {
            None
        } else {
            model::part_found(&item.label, &self.query)
        };
        let tone = if is_chosen { Tone::Accent } else { Tone::Faint };

        let name = if marked.is_some() {
            const A_LINE: f32 = 18.0;

            name_with_a_mark(
                item.label.clone(),
                marked,
                (A_LINE * self.tall / tall_of_a_row(1.0), is_chosen),
            )
        } else if is_chosen {
            Element::toned(item.label.clone(), Tone::Accent)
        } else {
            Element::text(item.label.clone())
        };

        let words = in_two_lines(
            name,
            small(self.times.read_line(item.read), tone),
            self.text_share,
        );
        let menus = self.menus.clone();
        let of_it = place.clone();

        Element::from(Area {
            around: (AROUND, 0.0),
            least: self.tall,
            is_chosen,
            means: Some(Message::Pressed(place.clone())),
            menu: Some(Rc::new(move || menus.of(&of_it))),
            told: Some(item.label.clone()),
            ..Area::of(
                key.clone(),
                Element::apart(
                    BETWEEN,
                    [
                        pictured(self.faces.small(&item.by), Icon::Window, PICTURE),
                        fill(format!("{key}:words"), words),
                    ]
                    .into_iter()
                    .chain(self.who_else_reads(held))
                    .collect(),
                ),
            )
        })
        .chosen_by_its_menu(Message::IsAskedAbout(place))
    }

    fn who_else_reads(&self, held: Held<'_>) -> Option<View> {
        const MOST: usize = 4;
        const BESIDE: u16 = 4;

        let signs: Vec<View> = model::others_that_read(held.item)
            .into_iter()
            .take(MOST)
            .map(|(reader, _)| pictured(self.faces.small(reader), Icon::Window, READER))
            .collect();

        (!signs.is_empty()).then(|| {
            Area {
                wide: Wide::Snug,
                ..Area::of(
                    "readers",
                    Element::with_room(
                        Room {
                            after: f32::from(BESIDE),
                            ..Room::default()
                        },
                        Element::apart(BESIDE, signs),
                    ),
                )
            }
            .into()
        })
    }
}

impl Asked {
    fn view(&self, at: usize) -> View {
        let read = &self.reads[at];
        let who = self.faces.called(&read.program);

        let told = if read.came_of_it == Outcome::Read {
            words::read_by(who)
        } else {
            words::program_asked(who)
        };
        let words = in_two_lines(
            Element::text(read.label.clone()),
            faint(told),
            self.text_share,
        );
        let means = model::lately_held(&self.listed, &self.gone, read.item)
            .map(|held| Message::Finds(held.place()));

        Area {
            around: (AROUND, 0.0),
            least: self.tall,
            means,
            told: Some(read.label.clone()),
            ..Area::of(
                format!("asked:{at}"),
                Element::apart(
                    BETWEEN,
                    [
                        fixed(
                            format!("asked-time:{at}"),
                            self.wide_of_a_time,
                            Element::toned(self.times.clock(read.at), Tone::Faint),
                        ),
                        pictured(self.faces.small(&read.program), Icon::Window, PICTURE),
                        fill(format!("asked-words:{at}"), words),
                    ]
                    .into_iter()
                    .chain(refusal(format!("refusal:{at}"), read.came_of_it))
                    .collect(),
                ),
            )
        }
        .into()
    }
}

fn refusal(key: String, came_of_it: Outcome) -> Option<View> {
    let text = match came_of_it {
        Outcome::Read => return None,
        Outcome::PersonSaidNo => words::you_said_no(),
        Outcome::IsSetToNever => words::set_to_never(),
    };
    let words = Element::apart(
        6,
        vec![
            icon(Icon::Prohibited, 14.0, Tone::Warning),
            Element::toned(text, Tone::Warning),
        ],
    );

    Some(
        Area {
            wide: Wide::Snug,
            ..Area::of(key, words)
        }
        .into(),
    )
}
