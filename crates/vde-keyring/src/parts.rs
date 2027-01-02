use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Area, BarButton, Button, Drawn, Element, Ground, Leads, Menus, Room, Text, Tone, Wide,
    widgets::{Icon, Ink, Moving, Rect, Size, Tint},
};

use crate::app::Message;

pub type View = Element<Message>;

pub const AROUND_QUIET: f32 = 10.0;
const BAR: f32 = 3.0;

pub fn plain(text: impl Into<String>) -> View {
    Element::text(text)
}

pub fn bold(text: impl Into<String>) -> View {
    Element::heading(text)
}

pub fn small(text: impl Into<String>, tone: Tone) -> View {
    Element::Text(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

pub fn faint(text: impl Into<String>) -> View {
    small(text, Tone::Faint)
}

pub fn prose(text: impl Into<String>, size: Size, tone: Tone) -> View {
    Element::Prose(Text {
        text: text.into(),
        size,
        tone,
        is_bold: false,
    })
}

pub fn centred(text: impl Into<String>, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Centred(Text {
        text: text.into(),
        size,
        tone,
        is_bold,
    })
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

pub fn padded(key: impl Into<String>, around: (f32, f32), least: f32, inner: View) -> View {
    Area {
        around,
        least,
        ..Area::of(key, inner)
    }
    .into()
}

pub fn gap(tall: f32) -> View {
    Element::gap(tall)
}

pub fn line() -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.line;

            on.fill(rect, line, 0.0);
        }),
    })
}

pub fn needs_heed(key: &str, why: impl Into<String>, settles: Option<View>) -> View {
    let told = [
        icon(Icon::Warning, 16.0, Tone::Warning),
        fill(
            format!("{key}-words"),
            prose(why, Size::Plain, Tone::Warning),
        ),
    ];

    Area {
        ground: Ground::Warning,
        around: (12.0, 8.0),
        least: 44.0,
        ..Area::of(key, Element::row(told.into_iter().chain(settles).collect()))
    }
    .into()
}

pub fn stacked(all: Vec<View>) -> View {
    Element::stacked(all)
}

pub fn in_two_lines(first: View, second: View, text_share: f32) -> View {
    const FIRST: f32 = 18.0;
    const SECOND: f32 = 16.0;

    let grown = text_share.max(1.0);

    stacked(vec![
        first.as_tall(FIRST * grown),
        second.as_tall(SECOND * grown),
    ])
}

pub fn button(text: impl Into<String>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon: None,
        is_main: false,
        means,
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

pub fn quiet(
    key: impl Into<String>,
    (sign, tone): (Icon, Tone),
    text: &str,
    means: Message,
) -> View {
    let of_the_words = if tone == Tone::Danger {
        tone
    } else {
        Tone::Plain
    };

    quiet_with(
        key,
        vec![icon(sign, 16.0, tone), Element::toned(text, of_the_words)],
        means,
    )
}

pub fn quiet_words(key: impl Into<String>, text: &str, tone: Tone, means: Message) -> View {
    quiet_with(key, vec![Element::toned(text, tone)], means)
}

fn quiet_with(key: impl Into<String>, parts: Vec<View>, means: Message) -> View {
    const BETWEEN: u16 = 8;

    Area {
        wide: Wide::Snug,
        around: (AROUND_QUIET, 0.0),
        least: 28.0,
        means: Some(means),
        ..Area::of(key, Element::apart(BETWEEN, parts))
    }
    .into()
}

pub fn opens_a_menu(sign: Icon, told: &str, menu: Menus<Message>) -> View {
    Element::BarButton(BarButton {
        icon: Some(sign),
        swatch: None,
        text: String::new(),
        is_chosen: false,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means: None,
        menu: Some(menu),
    })
    .told(told)
}

pub fn small_sign(key: &str, sign: Icon, told: &str, means: Message) -> View {
    const SIDE: f32 = 14.0;
    const AROUND: f32 = 7.0;

    Area {
        wide: Wide::Snug,
        around: (AROUND, 0.0),
        least: SIDE + 2.0 * AROUND,
        means: Some(means),
        told: Some(told.to_owned()),
        ..Area::of(key, icon(sign, SIDE, Tone::Faint))
    }
    .into()
}

pub fn spring() -> View {
    Element::Filling(Rc::new(|_, _| ()))
}

pub fn sign_button(sign: Icon, told: impl Into<String>, means: Message) -> View {
    Element::icon(sign, Some(means)).told(told)
}

pub fn beyond_the_edge(inner: View) -> View {
    let room = Room {
        before: -AROUND_QUIET,
        after: -AROUND_QUIET,
        ..Room::default()
    };

    Element::with_room(room, inner)
}

pub fn colour_of(tone: Tone, wear: &vde_toolkit::theme::Wear) -> Rgb {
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

pub fn pictured(picture: Option<&Picture>, instead: Icon, side: f32) -> View {
    match picture {
        Some(picture) => {
            let picture = picture.clone();

            Element::Drawn(Drawn {
                wide: Some(side),
                tall: side,
                draw: Rc::new(move |rect, on| {
                    let side = on.of(side);

                    on.picture_amid(rect, side, &picture);
                }),
            })
        }

        None => icon(instead, side, Tone::Faint),
    }
}

pub fn name_with_a_mark(
    text: String,
    marked: Option<std::ops::Range<usize>>,
    (tall, is_chosen): (f32, bool),
) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let (behind, colour) = if is_chosen {
                (
                    vde_toolkit::widgets::mixed(wear.ground, wear.accent, 0.2),
                    wear.accent_ink,
                )
            } else {
                (wear.ground, wear.text)
            };

            let ink = Ink::of(colour, behind);
            let Some(marked) = marked.clone() else {
                on.left(rect, &text, ink);
                return;
            };
            let parts = [
                (&text[..marked.start], false),
                (&text[marked.clone()], true),
                (&text[marked.end..], false),
            ];
            let wide: f32 = parts
                .iter()
                .map(|(part, is_bold)| on.measure.width_as(Size::Plain, *is_bold, part))
                .sum();

            if wide > rect.width {
                on.left(rect, &text, ink);
                return;
            }

            let mut left = rect.x;

            for (part, is_bold) in parts {
                let taken = on.measure.width_as(Size::Plain, is_bold, part);
                let at = Rect {
                    x: left,
                    width: taken.ceil() + 1.0,
                    ..rect
                };

                on.left(at, part, ink.bold_if(is_bold));
                left += taken;
            }
        }),
    })
}

pub fn filled_bar(share: f32, tone: Tone) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: BAR,
        draw: Rc::new(move |rect, on| {
            let (rest, ink) = (on.wear.lifted, colour_of(tone, on.wear));
            let round = rect.height / 2.0;
            let filled = Rect {
                width: (rect.width * share).max(rect.height).min(rect.width),
                ..rect
            };

            on.fill(rect, rest, round);

            if share > 0.0 {
                on.fill(filled, ink, round);
            }
        }),
    })
}

pub fn running_bar(until: Instant, whole: Duration) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: BAR,
        draw: Rc::new(move |rect, on| {
            let rest = on.wear.lifted;
            let tint = Tint::solid(on.wear.accent);
            let from = until.checked_sub(whole).unwrap_or(until);

            on.fill(rect, rest, rect.height / 2.0);
            on.moving(Moving::Drain {
                rect,
                tint,
                from,
                until,
            });
        }),
    })
}
