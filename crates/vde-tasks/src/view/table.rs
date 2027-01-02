use std::rc::Rc;

use vde_core::Picture;
use vde_toolkit::{
    Branch, Chosen, Drawn, Element, Head, Many, Picks, Room, Tone, Way,
    widgets::{Coming, Entrance, Icon, Ink, Rect, Sketch, named},
};

use crate::{
    app::{Message, Tasks},
    heat::{Heat, draw_a_number},
    menus,
    parts::{View, colour_of, pictured},
    rows::Sort,
};

pub const TALL: f32 = 32.0;
const BESIDE: f32 = 8.0;

#[derive(Clone, Debug)]
pub enum Cell {
    Amount(String, Heat),
    Number(String),
    Word(String, Tone),
}

pub struct Column {
    pub name: &'static str,
    pub sort: Sort,
    pub wide: f32,
    pub is_at_the_end: bool,
    pub total: Option<String>,
}

pub struct Named {
    pub picture: Option<Picture>,
    pub sign: Icon,
    pub name: String,
    pub beside: String,
    pub mark: Option<(Icon, Option<&'static str>, Tone)>,
    pub is_a_heading: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Comes {
    pub who: u64,
    pub is_there: bool,
}

pub fn heads(app: &Tasks, (name, sort): (&'static str, Sort), columns: &[Column]) -> View {
    let head = |name: &str, sort, wide, is_at_the_end, total| Head {
        total_tone: Tone::Plain,
        inset: 0.0,
        text: name.to_owned(),
        wide,
        is_at_the_end,
        is_falling: (app.sort == sort).then_some(sort.begins_with_the_most() != app.is_reversed),
        total,
        means: Message::SortsBy(sort),
        resized: None,
        menu: None,
    };
    let all = std::iter::once(head(name, sort, None, false, None))
        .chain(columns.iter().map(|column| {
            head(
                column.name,
                column.sort,
                Some(column.wide),
                column.is_at_the_end,
                column.total.clone(),
            )
        }))
        .collect();

    let above = if columns.iter().any(|column| column.total.is_some()) {
        0.0
    } else {
        4.0
    };
    let room = Room {
        before: BESIDE,
        after: BESIDE,
        above,
        below: 0.0,
    };

    Element::with_room(room, Element::Heads(all).framed_by_what_holds_it())
}

pub fn list(app: &Tasks, key: &str, count: usize, made: impl Fn(usize) -> View + 'static) -> View {
    Element::scrolled(
        key,
        Element::around(BESIDE, 4.0, unscrolled(app, count, made)),
    )
}

pub fn unscrolled(app: &Tasks, count: usize, made: impl Fn(usize) -> View + 'static) -> View {
    let chosen = app
        .place_of_the_chosen()
        .map_or_else(Chosen::default, Chosen::only);
    let (rows, listing) = (Rc::clone(&app.rows), app.page.listing());

    Element::Many(Many {
        count,
        wide: None,
        tall: TALL,
        is_a_table: true,
        made: Rc::new(made),
        picks: Some(Picks {
            chosen: Rc::new(chosen),
            has_the_keys: true,
            said: Rc::new(Message::Picks),
            menu: Some(menus::offered(menus::of_the_chosen(app))),
            gives: None,
        }),
        naming: None,
        named: Some(Rc::new(move |at| named((listing, rows.subject(at))))),
    })
}

pub fn row(
    branch: Branch<Message>,
    named: Named,
    cells: Vec<(f32, Cell)>,
    (is_chosen, before): (bool, Option<f32>),
    comes: Option<Comes>,
) -> View {
    let side = if branch.depth == 0 && before.is_none() {
        20.0
    } else {
        16.0
    };
    let face = (!named.is_a_heading).then(|| pictured(named.picture.clone(), named.sign, side));
    let parts = face
        .into_iter()
        .chain([name(named, is_chosen), amounts(cells, is_chosen)])
        .enumerate()
        .map(|(at, part)| match comes {
            Some(comes) => coming(part, at, comes),
            None => part,
        })
        .collect();

    let Some(before) = before else {
        return Element::branch(branch, parts);
    };
    let room = Room {
        before,
        after: BESIDE,
        above: 4.0,
        below: 4.0,
    };

    let row = Element::with_room(room, Element::Several(Way::Fitted, parts));

    Element::Branch(Box::new(branch), Box::new(row))
}

fn coming(part: View, at: usize, comes: Comes) -> View {
    match part {
        Element::Drawn(drawn) => Element::Drawn(Drawn {
            draw: Rc::new(move |rect, on| {
                on.come(Coming {
                    is_there: comes.is_there,
                    ..Coming::from(Entrance::Of(named((comes.who, at))), (0.0, 0.0))
                });
                (drawn.draw)(rect, on);
                on.entered();
            }),
            ..drawn
        }),

        Element::Spoken(words, part) => coming(*part, at, comes).spoken(words),
        other => other,
    }
}

fn name(named: Named, is_chosen: bool) -> View {
    const INK_WIDE: f32 = 7.5;
    const BETWEEN: f32 = 8.0;
    const SIGN: f32 = 14.0;

    let said = [&*named.name, &*named.beside]
        .into_iter()
        .filter(|told| !told.is_empty())
        .chain(named.mark.and_then(|(_, told, _)| told))
        .collect::<Vec<_>>()
        .join(" ");

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL - 8.0,
        draw: Rc::new(move |rect, on| {
            let behind = on.wear.raised;
            let faint = if is_chosen {
                on.wear.accent_ink
            } else {
                on.wear.faint
            };
            let between = on.of(BETWEEN);
            let mut room = rect;

            if let Some((sign, told, tone)) = named.mark {
                let (ink, side) = (colour_of(tone, on.wear), on.of(SIGN));
                let taken = told.map_or(0.0, |told| {
                    on.right(room, told, Ink::of(ink, behind).small()) + on.of(5.0)
                });

                let at = Rect {
                    x: room.right() - taken - side,
                    width: side,
                    ..room
                };

                on.icon_within(at, SIGN, sign, ink, behind);
                room.width = (at.x - between - room.x).max(0.0);
            }

            let beside = named.beside.chars().count() as f32 * on.of(INK_WIDE);
            let given = Rect {
                width: (room.width - beside - between).max(0.0),
                ..room
            };
            let ink = match (named.is_a_heading, is_chosen) {
                (true, _) => Ink::of(faint, behind).small().bold(),
                (false, true) => Ink::of(on.wear.accent_ink, behind),
                (false, false) => Ink::of(on.wear.text, behind),
            };

            let taken = on.left(given, &named.name, ink);

            if !named.beside.is_empty() {
                let left = taken + between;
                let after = Rect {
                    x: room.x + left,
                    width: (room.width - left).max(0.0),
                    ..room
                };

                on.left(after, &named.beside, Ink::of(faint, behind).small());
            }
        }),
    })
    .spoken(said)
}

fn amounts(cells: Vec<(f32, Cell)>, is_chosen: bool) -> View {
    let wide = cells.iter().map(|(wide, _)| wide).sum();
    let said = cells
        .iter()
        .map(|(_, cell)| match cell {
            Cell::Amount(told, _) | Cell::Number(told) | Cell::Word(told, _) => told.as_str(),
        })
        .collect::<Vec<_>>()
        .join(", ");

    Element::Drawn(Drawn {
        wide: Some(wide),
        tall: TALL - 8.0,
        draw: Rc::new(move |rect, on| {
            let mut left = rect.x;

            for (wide, cell) in &cells {
                let wide = on.of(*wide);

                draw_a_cell(
                    cell,
                    Rect {
                        x: left,
                        width: wide,
                        ..rect
                    },
                    is_chosen,
                    on,
                );
                left += wide;
            }
        }),
    })
    .spoken(said)
}

fn draw_a_cell(cell: &Cell, rect: Rect, is_chosen: bool, on: &mut Sketch<'_>) {
    const BEFORE: f32 = 19.0;
    const AFTER: f32 = 3.0;

    let behind = on.wear.raised;
    let (before, after) = (on.of(BEFORE), on.of(AFTER));
    let quiet = |tone, on: &Sketch<'_>| {
        if is_chosen && tone == Tone::Faint {
            on.wear.accent_ink
        } else {
            colour_of(tone, on.wear)
        }
    };

    match cell {
        Cell::Amount(told, heat) => draw_a_number(told, *heat, rect, behind, on),

        Cell::Number(told) => {
            let ink = quiet(Tone::Faint, on);

            let within = Rect {
                width: rect.width - after,
                ..rect
            };

            on.right(within, told, Ink::of(ink, behind));
        }

        Cell::Word(told, tone) => {
            let ink = quiet(*tone, on);

            let within = Rect {
                x: rect.x + before,
                width: (rect.width - before).max(0.0),
                ..rect
            };

            on.left(within, told, Ink::of(ink, behind));
        }
    }
}
