use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::Rgb;
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Text, Tone, Wide,
    widgets::{Icon, Moving, Size, Tint},
};

use crate::{app::Message, rings::ToneSlot};

pub type View = Element<Message>;

pub fn plain(text: impl Into<String>) -> View {
    Element::text(text)
}

pub fn bold(text: impl Into<String>) -> View {
    Element::Text(Text {
        text: text.into(),
        size: Size::Plain,
        tone: Tone::Plain,
        is_bold: true,
    })
}

pub fn bold_toned(text: impl Into<String>, tone: Tone) -> View {
    Element::Text(Text {
        text: text.into(),
        size: Size::Plain,
        tone,
        is_bold: true,
    })
}

pub fn small(text: impl Into<String>, tone: Tone) -> View {
    Element::Text(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

pub fn small_bold(text: impl Into<String>, tone: Tone) -> View {
    Element::Text(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: true,
    })
}

pub fn faint(text: impl Into<String>) -> View {
    small(text, Tone::Faint)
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

pub fn snug(key: impl Into<String>, inner: View) -> View {
    Area {
        wide: Wide::Snug,
        ..Area::of(key, inner)
    }
    .into()
}

pub fn stacked(all: Vec<View>) -> View {
    Element::stacked(all)
}

pub fn rule() -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.line;

            on.fill(rect, line, 0.0);
        }),
    })
}

pub fn vertical_rule() -> View {
    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(1.0),
        ..Area::of("split-line", Element::Spread)
    }
    .into()
}

pub fn spacer(wide: f32) -> View {
    Element::Drawn(Drawn {
        wide: Some(wide),
        tall: 1.0,
        draw: Rc::new(|_, _| {}),
    })
}

pub fn button(text: impl Into<String>, icon: Option<Icon>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon,
        is_main: false,
        means,
    })
}

pub fn sign_button(sign: Icon, told: impl Into<String>, means: Option<Message>) -> View {
    Element::icon(sign, means).told(told)
}

pub fn action_button(
    key: impl Into<String>,
    sign: Icon,
    text: &str,
    means: Option<Message>,
) -> View {
    let tone = if means.is_some() {
        Tone::Plain
    } else {
        Tone::Faint
    };
    let words = Element::row(vec![icon(sign, 14.0, tone), Element::toned(text, tone)]);
    let area = Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (9.0, 4.0),
        least: 28.0,
        means,
        ..Area::of(key, words)
    };

    if area.means.is_some() {
        area.into()
    } else {
        Element::Dimmed(Box::new(area.into()))
    }
}

pub fn dangerous(
    key: impl Into<String>,
    sign: Icon,
    text: &str,
    means: Option<Message>,
    told: Option<String>,
) -> View {
    let tone = if means.is_some() {
        Tone::Danger
    } else {
        Tone::Faint
    };
    let words = Element::row(vec![icon(sign, 14.0, tone), Element::toned(text, tone)]);
    let area = Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (9.0, 4.0),
        least: 28.0,
        means,
        told,
        ..Area::of(key, words)
    };

    if area.means.is_some() {
        area.into()
    } else {
        Element::Dimmed(Box::new(area.into()))
    }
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
            let (ink, behind) = (colour_of(tone, on.wear), on.wear.bar);

            on.icon_within(rect, side, sign, ink, behind);
        }),
    })
}

pub fn orbit(side: f32) -> View {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| {
            let side = on.of(side);

            on.moving(Moving::Orbit {
                rect: rect.centered(side, side),
                tint: Tint::solid(on.wear.faint),
            });
        }),
    })
}

pub fn swatch(tone: ToneSlot, is_folded: bool) -> View {
    Element::Drawn(Drawn {
        wide: Some(10.0),
        tall: 10.0,
        draw: Rc::new(move |rect, on| {
            let side = on.of(10.0);
            let colour = if is_folded {
                on.wear.lifted
            } else {
                tone.ring1_colour(on.wear)
            };

            on.fill(rect.centered(side, side), colour, on.of(3.0));
        }),
    })
}

pub fn scan_rail(is_counting: bool) -> View {
    if !is_counting {
        return Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(|_, _| {}),
        });
    }

    Element::Drawn(Drawn {
        wide: None,
        tall: 2.0,
        draw: Rc::new(|rect, on| {
            let wear = *on.wear;

            on.fill(rect, wear.bar, 0.0);
            on.fill(
                vde_toolkit::widgets::Rect {
                    width: (rect.width * 0.56).round(),
                    ..rect
                },
                wear.accent,
                0.0,
            );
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
