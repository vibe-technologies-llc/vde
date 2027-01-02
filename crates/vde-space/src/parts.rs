use std::{
    f32::consts::TAU,
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::Rgb;
use vde_toolkit::{
    Area, Button, Drawn, Element, Text, Tone, Wide,
    widgets::{Icon, Moving, Size, Sketch, Tint, mixed},
};

use crate::app::Message;

pub type View = Element<Message>;

pub fn plain(text: impl Into<String>) -> View {
    Element::text(text)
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

pub fn button(text: impl Into<String>, icon: Option<Icon>, means: Option<Message>) -> View {
    Element::Button(Button {
        text: text.into(),
        icon,
        is_main: false,
        means,
    })
}

fn colour_of(tone: Tone, wear: &vde_toolkit::theme::Wear) -> Rgb {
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

pub fn tinted(sign: Icon, side: f32, place: usize) -> View {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = (on.wear.sign_of_a_ring(place), on.wear.bar);

            on.icon_within(rect, side, sign, ink, behind);
        }),
    })
}

fn circle(draw: impl Fn((f32, f32), &mut Sketch<'_>) + 'static) -> View {
    const SIDE: f32 = 24.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);

            draw(center, on);
        }),
    })
}

pub fn small_rings(parts: Vec<u64>) -> View {
    const INNER: f32 = 7.25;
    const OUTER: f32 = 11.75;
    const BESIDE: f32 = 0.5;

    circle(move |center, on| {
        let scale = on.measure.scale;
        let radii = (INNER * scale, OUTER * scale);
        let whole = parts.iter().sum::<u64>();

        if whole == 0 {
            let empty = mixed(on.wear.raised, on.wear.text, 0.15);

            on.wedge(center, radii, (0.0, TAU), empty);
            return;
        }

        let mut start = 0.0;

        for (place, part) in parts.iter().enumerate() {
            let sweep = (*part as f64 / whole as f64) as f32 * TAU;
            let aside = (BESIDE * scale).min(sweep * radii.0 * 0.3);
            let colour = on.wear.of_a_ring(place);

            on.part_of_a_ring(center, radii, (start, sweep), (0.0, aside), colour);
            start += sweep;
        }
    })
}

pub fn filled_ring(share: f32, is_nearly_full: bool) -> View {
    const INNER: f32 = 7.5;
    const OUTER: f32 = 11.5;
    const ROUND: f32 = 1.8;
    const LEAST: f32 = 0.05;

    circle(move |center, on| {
        let scale = on.measure.scale;
        let radii = (INNER * scale, OUTER * scale);
        let track = mixed(on.wear.raised, on.wear.text, 0.15);
        let used = if is_nearly_full {
            on.wear.warning
        } else {
            mixed(on.wear.raised, on.wear.text, 0.55)
        };

        on.wedge(center, radii, (0.0, TAU), track);
        on.part_of_a_ring(
            center,
            radii,
            (0.0, share.clamp(LEAST, 1.0) * TAU),
            (ROUND * scale, 0.0),
            used,
        );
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
