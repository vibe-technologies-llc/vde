use std::rc::Rc;

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Area, BarButton, Button, Drawn, Element, Ground, Leads, Menus, Text, Tone, Wide,
    theme::Wear,
    widgets::{Entry, Icon, Ink, Rect, Size},
};

use crate::{
    app::Message,
    roster::{Key, Task},
};

pub const AS_TALL_AS_A_CELL: f32 = 20.0;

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

pub fn title(name: impl Into<String>) -> View {
    text(name, Size::Large, Tone::Plain, true)
}

pub fn wrapping(words: impl Into<String>, tone: Tone) -> View {
    Element::Prose(Text {
        text: words.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

pub fn at_the_end(all: Vec<View>) -> View {
    let mut row = vec![Element::Spread];

    row.extend(all);
    Element::row(row)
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
        ..Area::of(key, Element::stacked(parted))
    }
    .into()
}

pub fn button(sign: Option<Icon>, text: impl Into<String>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon: sign,
        is_main: false,
        means,
    })
}

pub fn dangerous(key: impl Into<String>, words: &str, means: Option<Message>) -> View {
    let tone = if means.is_some() {
        Tone::Danger
    } else {
        Tone::Faint
    };

    Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (12.0, 4.0),
        least: 28.0,
        means,
        ..Area::of(key, text(words, Size::Plain, tone, false))
    }
    .into()
}

pub fn dangerous_with_the_password(
    key: impl Into<String>,
    words: &str,
    means: Option<Message>,
) -> View {
    let tone = if means.is_some() {
        Tone::Danger
    } else {
        Tone::Faint
    };
    let inner = Element::row(vec![
        icon(Icon::Lock, 14.0, tone),
        text(words, Size::Plain, tone, false),
    ]);

    Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (12.0, 4.0),
        least: 28.0,
        means,
        ..Area::of(key, inner)
    }
    .into()
}

pub fn drops(text: impl Into<String>, menu: Vec<Vec<Entry<Message>>>) -> View {
    let menu: Menus<Message> = Rc::new(move || menu.clone());

    Element::BarButton(BarButton {
        icon: None,
        swatch: None,
        text: text.into(),
        is_chosen: false,
        is_main: false,
        is_small: true,
        leads: Leads::ToAList,
        means: None,
        menu: Some(menu),
    })
}

pub fn more(told: &str, menu: Vec<Vec<Entry<Message>>>) -> View {
    sign_drops(Icon::More, menu).told(told)
}

pub fn sign_drops(sign: Icon, menu: Vec<Vec<Entry<Message>>>) -> View {
    let menu: Menus<Message> = Rc::new(move || menu.clone());

    Element::BarButton(BarButton {
        icon: Some(sign),
        swatch: None,
        text: String::new(),
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means: None,
        menu: Some(menu),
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

pub fn picture_of(task: &Task, side: f32) -> View {
    pictured(task.picture.clone(), sign_of(&task.key), side)
}

pub const fn sign_of(key: &Key) -> Icon {
    match key {
        Key::Program(_) => Icon::Window,
        Key::Desktop => Icon::Together,
        Key::System => Icon::Settings,
    }
}

fn pictured(picture: Option<Picture>, sign: Icon, side: f32) -> View {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| match &picture {
            Some(picture) => on.picture_amid(rect, rect.height, picture),

            None => {
                let (ink, behind) = (on.wear.faint, on.wear.raised);

                on.icon_within(rect, side - 2.0, sign, ink, behind);
            }
        }),
    })
}

pub fn rail(share: f32) -> View {
    const TALL: f32 = 4.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let round = rect.height / 2.0;
            let (ground, ink) = (on.wear.line, on.wear.accent);
            let full = (rect.width * share.clamp(0.0, 1.0)).max(rect.height);

            on.fill(rect, ground, round);

            if share <= 0.0 {
                return;
            }

            on.fill(
                Rect {
                    width: full,
                    ..rect
                },
                ink,
                round,
            );
        }),
    })
}

pub fn cell(told: String, wide: f32, tone: Tone, is_bold: bool) -> View {
    cell_with_a_sign(told, wide, tone, is_bold, None)
}

pub fn cell_with_a_sign(
    told: String,
    wide: f32,
    tone: Tone,
    is_bold: bool,
    sign: Option<Icon>,
) -> View {
    const SIGN: f32 = 12.0;
    const BETWEEN: f32 = 4.0;

    let said = told.clone();

    Element::Drawn(Drawn {
        wide: Some(wide),
        tall: AS_TALL_AS_A_CELL,
        draw: Rc::new(move |rect, on| {
            let (colour, behind) = (colour_of(tone, on.wear), on.wear.raised);

            let ink = Ink::of(colour, behind).small().bold_if(is_bold);

            let taken = on.right(rect, &told, ink);

            if let Some(sign) = sign {
                let side = on.of(SIGN);
                let beside = Rect::new(
                    rect.right() - taken - on.of(BETWEEN) - side,
                    rect.y,
                    side,
                    rect.height,
                );

                on.icon_within(beside, SIGN, sign, colour, behind);
            }
        }),
    })
    .spoken(said)
}
