use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Text, Tone, Wide,
    widgets::{Icon, Ink, Moving, Rect, Size, Tint},
};

use crate::app::Message;

pub type View = Element<Message>;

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

pub fn large(text: impl Into<String>) -> View {
    Element::Text(Text {
        text: text.into(),
        size: Size::Large,
        tone: Tone::Plain,
        is_bold: true,
    })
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

pub fn card(key: impl Into<String>, rows: Vec<View>) -> View {
    let mut parted = Vec::with_capacity(rows.len() * 2);

    for (place, row) in rows.into_iter().enumerate() {
        if place > 0 {
            parted.push(line());
        }

        parted.push(row);
    }

    Area {
        ground: Ground::Card,
        ..Area::of(key, stacked(parted))
    }
    .into()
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

pub fn signed_button(sign: Icon, text: impl Into<String>, means: Message, is_main: bool) -> View {
    Element::Button(Button {
        text: text.into(),
        icon: Some(sign),
        is_main,
        means: Some(means),
    })
}

pub fn sign_button(sign: Icon, told: impl Into<String>, means: Message) -> View {
    Element::icon(sign, Some(means)).told(told)
}

pub fn dangerous(key: impl Into<String>, sign: Icon, text: &str, means: Message) -> View {
    let words = Element::row(vec![
        icon(sign, 14.0, Tone::Danger),
        Element::toned(text, Tone::Danger),
    ]);

    Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (11.0, 4.0),
        least: 28.0,
        means: Some(means),
        ..Area::of(key, words)
    }
    .into()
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
    is_chosen: bool,
) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: 18.0,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let behind = if is_chosen {
                vde_toolkit::widgets::mixed(wear.ground, wear.accent, 0.2)
            } else {
                wear.raised
            };

            let ink = Ink::of(wear.text, behind);
            let whole = on.measure.width_as(Size::Plain, false, &text);
            let Some(marked) = marked.clone().filter(|_| whole <= rect.width) else {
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

pub fn running_bar(until: Instant, whole: Duration) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: 2.0,
        draw: Rc::new(move |rect, on| {
            let tint = Tint::solid(on.wear.accent);
            let from = until.checked_sub(whole).unwrap_or(until);

            on.moving(Moving::Drain {
                rect,
                tint,
                from,
                until,
            });
        }),
    })
}
