use std::rc::Rc;

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Menus, Text, Tone, Wide,
    theme::Wear,
    widgets::{Entry, Icon, Size, Sketch, mixed},
};

use crate::app::Message;

pub type View = Element<Message>;

pub struct Segment {
    pub sign: Option<View>,
    pub name: String,
    pub is_chosen: bool,
    pub means: Message,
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

pub fn segments(key: &str, all: Vec<Segment>, is_wide: bool) -> View {
    const AROUND: f32 = 1.0;
    const TALL: f32 = 26.0;

    let (wide, beside) = if is_wide {
        (Wide::Stretched, 8.0)
    } else {
        (Wide::Snug, 12.0)
    };

    let all = all
        .into_iter()
        .map(|segment| {
            let tone = if segment.is_chosen {
                Tone::Accent
            } else {
                Tone::Faint
            };
            let name = text(&segment.name, Size::Plain, tone, segment.is_chosen);

            let inner = match segment.sign {
                Some(sign) => Element::row(vec![sign, name]),
                None if is_wide => Element::middle(name),
                None => name,
            };

            Area {
                wide,
                around: (beside, 0.0),
                least: TALL,
                is_chosen: segment.is_chosen,
                means: Some(segment.means),
                ..Area::of(format!("{key} {}", segment.name), inner)
            }
            .into()
        })
        .collect();

    Area {
        ground: Ground::Card,
        wide,
        around: (AROUND, AROUND),
        ..Area::of(key, Element::joined(all))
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

pub fn main_button(text: impl Into<String>, icon: Option<Icon>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon,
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
    Rc::new(move || groups.clone())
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

pub fn rail_of(wear: &Wear) -> Rgb {
    const SEEN_BY: f32 = 0.24;

    mixed(wear.ground, wear.text, SEEN_BY)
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
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| match &picture {
            Some(picture) => on.picture_amid(rect, rect.height, picture),
            None => no_picture_yet(rect, side, on),
        }),
    })
}

pub fn no_picture_yet(rect: vde_toolkit::widgets::Rect, side: f32, on: &mut Sketch<'_>) {
    let (ink, behind) = (on.wear.faint, on.wear.raised);

    on.icon_within(rect, side - 4.0, Icon::File, ink, behind);
}
