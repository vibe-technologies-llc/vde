mod head;
mod hours;
mod side;
mod week;

use std::rc::Rc;

pub use hours::in_words as hours_in_words;
pub use side::SIDE;
use vde_sky::Sky;
use vde_toolkit::{
    Area, Drawn, Element, Text, Tone, Way,
    widgets::{Icon, Size, Sketch},
};

use crate::{
    app::{Message, Weather},
    words,
};

pub type View = Element<Message>;

pub const FOLDED: f32 = 64.0;
const ACROSS: f32 = 16.0;
const DOWN: f32 = 14.0;
const BETWEEN: f32 = 10.0;
const TITLE_BAR: f32 = 34.0;

#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub wide: f32,
    pub tall: f32,
    pub share: f32,
}

pub fn window(app: &Weather) -> View {
    if app.own.is_in_front() {
        return settings(app);
    }

    let is_narrow = app.is_narrow();

    if is_narrow && (app.is_unfolded || app.places.is_empty()) {
        return side::full(app, None);
    }

    let side = if is_narrow {
        side::rail(app)
    } else {
        side::full(app, Some(app.grown(SIDE)))
    };
    let beside = if is_narrow { FOLDED } else { app.grown(SIDE) };
    let room = Room {
        wide: app.width - beside,
        tall: app.height - TITLE_BAR,
        share: app.text_share,
    };

    Element::Several(
        Way::Joined,
        vec![side, Area::of("page-ground", page(app, room)).into()],
    )
}

fn page(app: &Weather, room: Room) -> View {
    let Some(place) = app.opened_place() else {
        return nothing_yet(room);
    };

    let within = Room {
        wide: room.wide - 2.0 * ACROSS,
        tall: room.tall - 2.0 * DOWN,
        ..room
    };
    let known = app.known_of(place);
    let forecast = known.and_then(|known| known.forecast.clone());

    let mut parts = vec![head::view(app, place, forecast.as_deref(), within)];
    let mut taken = head::TALL * within.share;

    if let Some(banner) = known.and_then(|known| head::banner(app, known, within)) {
        parts.extend([Element::gap(BETWEEN), banner]);
        taken += head::BANNER * within.share + BETWEEN;
    }

    if let Some(forecast) = forecast {
        parts.extend([Element::gap(BETWEEN), hours::view(app, &forecast, within)]);
        taken += hours::TALL * within.share + BETWEEN;

        let left = Room {
            tall: within.tall - taken - BETWEEN,
            ..within
        };

        parts.extend([Element::gap(BETWEEN), week::view(app, &forecast, left)]);
    }

    Element::scrolled(
        "page",
        Element::around(ACROSS, DOWN, Element::Several(Way::Flush, parts)),
    )
}

fn nothing_yet(room: Room) -> View {
    const SIGN: f32 = 32.0;
    const WIDE: f32 = 330.0;

    let sign = drawn(SIGN, |rect, on| {
        let (ink, behind) = (on.wear.faint, on.wear.ground);

        on.icon_within(rect, SIGN, Icon::SunThroughCloud, ink, behind);
    });
    Element::page_as_wide_as(
        WIDE * room.share,
        Element::stacked(vec![
            sign,
            centred(words::no_places_yet(), Size::Plain, Tone::Plain, true),
            centred(words::first_start(), Size::Small, Tone::Faint, false),
        ]),
    )
}

fn centred(text: &str, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Centred(Text {
        text: text.to_owned(),
        size,
        tone,
        is_bold,
    })
}

fn settings(app: &Weather) -> View {
    app.own.view(words::weather(), |rows| {
        let units = week::units(rows);
        let text = vec![rows.font(), rows.text_size()];

        rows.sheet.group(words::weather_units(), units);
        rows.sheet.group(words::text(), text);
    })
}

pub fn sign_of(sky: Sky, is_day: bool) -> Icon {
    match sky {
        Sky::Clear if is_day => Icon::Sun,
        Sky::Clear => Icon::Moon,

        Sky::MainlyClear | Sky::PartlyCloudy if is_day => Icon::SunThroughCloud,
        Sky::MainlyClear | Sky::PartlyCloudy => Icon::MoonThroughCloud,

        sky if sky.is_fog() => Icon::Fog,
        sky if sky.is_storm() => Icon::Lightning,
        sky if sky.is_snow() => Icon::Snowfall,
        sky if sky.is_rain() => Icon::Rain,
        _ => Icon::Cloud,
    }
}

pub fn drawn(
    tall: f32,
    draw: impl Fn(vde_toolkit::widgets::Rect, &mut Sketch<'_>) + 'static,
) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(draw),
    })
}

pub fn words_of(text: impl Into<String>, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Text(Text {
        text: text.into(),
        size,
        tone,
        is_bold,
    })
}

pub fn wrapping(text: impl Into<String>, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Prose(Text {
        text: text.into(),
        size,
        tone,
        is_bold,
    })
}
