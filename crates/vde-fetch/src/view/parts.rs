use std::rc::Rc;

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Area, Button, Choice, Drawn, Element, Menus, Text, Tone, Wide,
    theme::Wear,
    widgets::{Entry, Icon, Ink, Rect, Shape, Size, Sketch},
};
use vde_words::sized;

use crate::{
    app::{Detail, FetchApp, Message},
    words,
};

pub type View = Element<Message>;

pub const BESIDE: f32 = 8.0;
pub const INSIDE: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub enum Lie {
    Together,
    InRowsOf(usize),
}

#[derive(Clone, Debug)]
pub struct QuietHead {
    pub name: &'static str,
    pub wide: Option<f32>,
    pub is_at_the_end: bool,
    pub is_falling: Option<bool>,
    pub means: Option<Message>,
}

impl QuietHead {
    pub const fn of(name: &'static str, wide: Option<f32>, is_at_the_end: bool) -> Self {
        Self {
            name,
            wide,
            is_at_the_end,
            is_falling: None,
            means: None,
        }
    }

    pub fn sorts(self, app: &FetchApp, by: Detail) -> Self {
        Self {
            is_falling: app.details_sorted.falls(by),
            means: Some(Message::SortsDetails(by)),
            ..self
        }
    }
}

pub fn text(text: impl Into<String>, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Text(Text {
        text: text.into(),
        size,
        tone,
        is_bold,
    })
}

pub fn small(words: impl Into<String>, tone: Tone) -> View {
    text(words, Size::Small, tone, false)
}

pub fn bold(words: impl Into<String>) -> View {
    text(words, Size::Plain, Tone::Plain, true)
}

pub fn fill(key: impl Into<String>, inner: View) -> View {
    Area::of(key, inner).into()
}

pub fn fixed(key: impl Into<String>, wide: f32, inner: View) -> View {
    Area {
        wide: Wide::Fixed(wide),
        ..Area::of(key, inner)
    }
    .into()
}

pub fn choices(all: Vec<(String, bool, Message)>) -> View {
    let chosen = all.iter().position(|(_, is_chosen, _)| *is_chosen);
    let all = all
        .into_iter()
        .map(|(text, _, means)| Choice {
            text,
            tone: Tone::Plain,
            means,
        })
        .collect();

    Element::Segmented(all, chosen)
}

pub fn facts(key: &str, (lie, grown): (Lie, f32), all: Vec<(&str, String)>) -> View {
    const TALL: f32 = 34.0;
    const BETWEEN_ROWS: f32 = 10.0;

    let in_a_row = match lie {
        Lie::InRowsOf(count) => count,
        Lie::Together => all.len(),
    };
    let rows = all.chunks(in_a_row.max(1)).map(|row| {
        let said = row
            .iter()
            .map(|(name, told)| format!("{name} {told}"))
            .collect::<Vec<_>>()
            .join(", ");
        let row: Vec<(String, String)> = row
            .iter()
            .map(|(name, told)| ((*name).to_owned(), told.clone()))
            .collect();

        let drawn = Element::Drawn(Drawn {
            wide: None,
            tall: TALL * grown,
            draw: Rc::new(move |rect, on| draw_the_facts(&row, lie, rect, on)),
        });

        drawn.spoken(said)
    });

    let mut shown = Vec::new();

    for row in rows {
        if !shown.is_empty() {
            shown.push(Element::gap(BETWEEN_ROWS));
        }

        shown.push(row);
    }

    fill(key, Element::stacked(shown))
}

fn draw_the_facts(all: &[(String, String)], lie: Lie, rect: Rect, on: &mut Sketch<'_>) {
    const APART: f32 = 56.0;
    const LEAST_APART: f32 = 12.0;

    let (above, below) = in_two_lines(rect);
    let quiet = Ink::of(on.wear.faint, on.wear.ground).small();
    let clear = Ink::of(on.wear.text, on.wear.ground).bold();

    let wides: Vec<f32> = all
        .iter()
        .map(|(name, told)| {
            on.measure
                .width_as(Size::Small, false, name)
                .max(on.measure.width_as(Size::Plain, true, told))
        })
        .collect();
    let gaps = all.len().saturating_sub(1).max(1) as f32;
    let left = rect.width - wides.iter().sum::<f32>();

    let apart = match lie {
        Lie::Together => on.of(APART).min(left / gaps),
        Lie::InRowsOf(_) => left / gaps,
    };
    let apart = apart.max(on.of(LEAST_APART));
    let mut from = rect.x;

    for ((name, told), wide) in all.iter().zip(wides) {
        let width = wide.min(rect.right() - from.round()).max(0.0);
        let cell = |line: Rect| Rect {
            x: from.round(),
            width,
            ..line
        };

        on.left(cell(above), name, quiet);
        on.left(cell(below), told, clear);
        from += wide + apart;
    }
}

pub fn in_two_lines(rect: Rect) -> (Rect, Rect) {
    let half = Rect {
        height: rect.height / 2.0,
        ..rect
    };

    (
        half,
        Rect {
            y: rect.y + half.height,
            ..half
        },
    )
}

pub fn quiet_heads(all: Vec<QuietHead>) -> View {
    let heads = all.into_iter().map(quiet_head).collect();

    Element::around(BESIDE, 0.0, Element::joined(heads))
}

fn quiet_head(head: QuietHead) -> View {
    const TALL: f32 = 34.0;
    const MARK: f32 = 10.0;
    const SIGN: f32 = 9.0;
    const BEFORE_THE_MARK: f32 = 5.0;

    let QuietHead {
        name,
        wide,
        is_at_the_end,
        is_falling,
        means,
    } = head;

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let colour = if is_falling.is_some() {
                on.wear.accent_ink
            } else {
                on.wear.faint
            };
            let behind = on.wear.ground;

            let ink = Ink::of(colour, behind).small().bold();

            let inside = on.of(INSIDE);
            let cell = Rect {
                x: rect.x + inside,
                width: (rect.width - 2.0 * inside).max(0.0),
                ..rect
            };
            let (mark, before) = (on.of(MARK), on.of(BEFORE_THE_MARK));

            let at = if is_at_the_end {
                cell.right() - on.right(cell, name, ink) - before - mark
            } else {
                cell.x + on.left(cell, name, ink) + before
            };

            if let Some(is_falling) = is_falling {
                let sign = if is_falling { Icon::Down } else { Icon::Up };
                let at = Rect {
                    x: at,
                    width: mark,
                    ..cell
                };

                on.icon_within(at, SIGN, sign, colour, behind);
            }
        }),
    });

    Area {
        wide: wide.map_or(Wide::Stretched, Wide::Fixed),
        means,
        ..Area::of(format!("head {name}"), drawn.spoken(name))
    }
    .into()
}

pub fn line() -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.raised;

            on.fill(rect, line, 0.0);
        }),
    })
}

pub fn main_button(text: impl Into<String>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon: None,
        is_main: true,
        means,
    })
}

pub fn entry(icon: Icon, text: impl Into<String>, means: Message) -> Entry<Message> {
    Entry {
        text: text.into(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
        icon,
        means,
    }
}

pub fn menu_of(groups: Vec<Vec<Entry<Message>>>) -> Menus<Message> {
    Rc::new(move || {
        groups
            .iter()
            .filter(|group| !group.is_empty())
            .cloned()
            .collect()
    })
}

pub fn colour_of(tone: Tone, wear: &Wear) -> Rgb {
    match tone {
        Tone::Plain => wear.text,
        Tone::Faint => wear.faint,
        Tone::Accent => wear.accent_ink,
        Tone::Danger => wear.danger,
        Tone::Warning => wear.warning,
        Tone::Success => wear.success,
    }
}

pub fn icon(sign: Icon, side: f32, tone: Tone) -> View {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = (colour_of(tone, on.wear), on.wear.raised);

            on.icon_within(rect, side, sign, ink, behind);
        }),
    })
}

pub fn pictured(picture: Option<Picture>, side: f32) -> View {
    pictured_as(picture, side, 1.0)
}

pub fn pictured_as(picture: Option<Picture>, side: f32, seen: f32) -> View {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| match &picture {
            Some(picture) => {
                on.picture_amid(rect, rect.height, picture);

                if let Some(Shape::Picture { opacity, .. }) = on.shapes.last_mut() {
                    *opacity = seen;
                }
            }

            None => no_picture_yet(rect, side, on),
        }),
    })
}

pub fn no_picture_yet(rect: Rect, side: f32, on: &mut Sketch<'_>) {
    let (ink, behind) = (on.wear.faint, on.wear.raised);

    on.icon_within(rect, side - 4.0, Icon::File, ink, behind);
}

pub fn draw_a_rail(share: f32, cell: Rect, ink: Rgb, on: &mut Sketch<'_>) {
    const TALL: f32 = 4.0;

    let (tall, ground) = (on.of(TALL), on.wear.lifted);
    let rail = Rect {
        y: (cell.y + (cell.height - tall) / 2.0).round(),
        height: tall,
        ..cell
    };
    let filled = Rect {
        width: (rail.width * share.clamp(0.0, 1.0)).round(),
        ..rail
    };

    on.fill(rail, ground, tall / 2.0);

    if filled.width > 0.0 {
        on.fill(filled, ink, (tall / 2.0).min(filled.width / 2.0));
    }
}

pub fn part_of(done: u64, whole: u64) -> String {
    let (part, all) = (sized(done), sized(whole));
    let unit_of = |told: &str| told.split_whitespace().next_back().map(str::to_owned);

    let part = match part.split_whitespace().next() {
        Some(number) if unit_of(&part) == unit_of(&all) => number.to_owned(),
        _ => part,
    };

    words::part_of(part, all)
}

pub fn percent_of(share: f32) -> String {
    words::percent(u64::from((share * 100.0) as u8))
}

#[cfg(test)]
mod tests {
    use super::part_of;

    #[test]
    fn a_unit_that_both_have_is_told_once() {
        vde_words::settle(Some(vde_words::Language::English));

        let clear = |told: String| told.replace('\u{a0}', " ");

        assert_eq!(
            clear(part_of(2_900_000_000, 4_700_000_000)),
            "2.9 of 4.7 GB"
        );
        assert_eq!(
            clear(part_of(840_000_000, 4_700_000_000)),
            "840 MB of 4.7 GB"
        );
    }
}
