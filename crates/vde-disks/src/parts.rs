use std::rc::Rc;

use vde_core::Rgb;
use vde_toolkit::{
    Area, Button, Drawn, Element, Text, Tone, Wide,
    theme::Wear,
    widgets::{Icon, Ink, Rect, Size},
};

use crate::app::Message;

pub type View = Element<Message>;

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

pub fn prose(text: impl Into<String>, size: Size, tone: Tone) -> View {
    Element::Prose(Text {
        text: text.into(),
        size,
        tone,
        is_bold: false,
    })
}

pub fn fill(key: impl Into<String>, inner: View) -> View {
    Area::of(key, inner).into()
}

pub fn snug(key: impl Into<String>, inner: View) -> View {
    Area {
        wide: Wide::Snug,
        ..Area::of(key, inner)
    }
    .into()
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

pub fn button(sign: Option<Icon>, text: impl Into<String>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon: sign,
        is_main: false,
        means,
    })
}

pub fn main_button(sign: Option<Icon>, text: impl Into<String>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon: sign,
        is_main: true,
        means,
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

pub fn bar(tall: f32, share: f32, tone: Tone) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let round = rect.height / 2.0;
            let (ground, ink) = (on.wear.lifted, colour_of(tone, on.wear));
            let full = Rect {
                width: (rect.width * share.clamp(0.0, 1.0)).max(rect.height),
                ..rect
            };

            on.fill(rect, ground, round);

            if share > 0.0 {
                on.fill(full, ink, round);
            }
        }),
    })
}

pub fn pair(name: &str, value: &str, (tone, is_bold): (Tone, bool)) -> View {
    const TALL: f32 = 28.0;

    let said = format!("{name}: {value}");
    let said_key = name.to_owned();
    let (name, value) = (name.to_owned(), value.to_owned());

    let hint = said.clone();
    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            const BETWEEN: f32 = 12.0;

            let (faint, ink, behind) = (on.wear.faint, colour_of(tone, on.wear), on.wear.ground);

            let taken = on.right(rect, &value, Ink::of(ink, behind).bold_if(is_bold));
            let left = Rect {
                width: (rect.width - taken - on.of(BETWEEN)).max(0.0),
                ..rect
            };

            on.left(left, &name, Ink::of(faint, behind));
        }),
    })
    .spoken(said);

    Area {
        told: Some(hint),
        ..Area::of(format!("pair:{said_key}"), drawn)
    }
    .into()
}

pub fn in_two_lines(first: View, second: View, tall: (f32, f32)) -> View {
    Element::stacked(vec![first.as_tall(tall.0), second.as_tall(tall.1)])
}

pub fn lined(key: impl Into<String>, least: f32, all: View) -> View {
    Area {
        least,
        ..Area::of(key, all)
    }
    .into()
}

pub fn both_ends(begin: impl Into<String>, end: impl Into<String>) -> View {
    const TALL: f32 = 16.0;

    let (begin, end) = (begin.into(), end.into());
    let said = format!("{begin}, {end}");

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.ground).small();
            let island = on.island_within(rect);

            on.left(rect, &begin, ink);
            on.right(rect, &end, ink);
            on.island_to(island);
        }),
    })
    .as_tall(TALL)
    .spoken(said)
}
