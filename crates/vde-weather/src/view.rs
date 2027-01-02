mod air;
mod head;
mod hours;
mod side;
mod warnings;
mod week;

use std::rc::Rc;

pub use hours::{LineCache, in_words as hours_in_words};
use side::{FOLDED, SIDE};
use vde_sky::{Forecast, Sky};
use vde_toolkit::{
    Area, Drawn, Element, Room as Padding, Text, Tone, Way, Wide,
    widgets::{Icon, Size, Sketch},
};
use vde_words::common;
pub use week::MoonCache;

use crate::{
    app::{Message, Weather, key_of_a_place},
    words,
};

pub type View = Element<Message>;

const PAD_WIDE: f32 = 24.0;
const PAD_NARROW: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub wide: f32,
    pub share: f32,
    pub is_narrow: bool,
}

impl Room {
    pub const fn pad(self) -> f32 {
        if self.is_narrow { PAD_NARROW } else { PAD_WIDE }
    }
}

pub fn window(app: &Weather) -> View {
    let is_narrow = app.is_narrow();

    if is_narrow && app.is_unfolded {
        return side::full(app, None);
    }

    let side = if is_narrow {
        side::rail(app)
    } else {
        side::full(app, Some(app.grown(SIDE)))
    };
    let beside = if is_narrow { FOLDED } else { app.grown(SIDE) };
    let room = Room {
        wide: (app.width - beside).max(0.0),
        share: app.text_share,
        is_narrow,
    };

    let page = if app.own.is_in_front() {
        settings(app, room)
    } else if let Some(place) = app.shown_place() {
        let place_index = if app.is_previewing() {
            app.places.len()
        } else {
            app.opened
        };
        let place_key = key_of_a_place(&place);
        let main = place_page(app, &place, room);
        let shown = if app.is_air {
            air_page(app, &place, room)
        } else {
            main
        };
        let layered = Element::tab_of(
            "air",
            (
                usize::from(app.is_air),
                format!("{place_key}:{}", app.is_air),
            ),
            shown,
        );

        Element::entry_of("places", (place_index, place_key), layered)
    } else {
        nothing_yet()
    };

    Element::Several(
        Way::Joined,
        vec![side, Area::of("page-ground", page).into()],
    )
}

fn place_page(app: &Weather, place: &vde_toolkit::config::WeatherPlace, room: Room) -> View {
    let pad = room.pad();
    let known = app.known_of(place);
    let forecast = known.and_then(|known| known.forecast.clone());
    let within = Room {
        wide: (room.wide - 2.0 * pad).max(0.0),
        ..room
    };

    let mut page_parts = vec![head::place_head(app, place, forecast.as_deref(), room)];

    if let Some(banner) = known.and_then(|known| head::banner(app, known, room)) {
        page_parts.push(banner);
    }

    let mut body = Vec::new();

    if let Some(forecast) = forecast.as_deref() {
        let day_key = app.chosen_day.unwrap_or(0);
        let line = Element::tab_of(
            "day-line",
            (day_key, format!("{}:{day_key}", key_of_a_place(place))),
            hours::view(app, forecast, within),
        );

        let mut top_parts = vec![head::headline(app, forecast, within)];

        if app.chosen_day_of(forecast).is_none()
            && let Some(panel) =
                known.and_then(|known| warnings::view(app, place, forecast, known, within))
        {
            top_parts.extend([Element::gap(12.0), panel]);
        }

        top_parts.extend([Element::gap(14.0), line, Element::gap(4.0)]);

        body.push(Element::with_room(
            Padding {
                before: pad,
                after: pad,
                ..Padding::default()
            },
            Element::Several(Way::Flush, top_parts),
        ));
        body.push(Element::with_room(
            Padding {
                before: (pad - week::OVERHANG).max(0.0),
                after: pad,
                ..Padding::default()
            },
            week::view(app, forecast, within),
        ));
    }

    let content = Element::with_room(
        Padding {
            below: 16.0,
            ..Padding::default()
        },
        Element::Several(Way::Flush, body),
    );

    page_parts.push(Element::scrolled("page", content));

    if !room.is_narrow
        && let Some(forecast) = forecast.as_deref()
    {
        page_parts.push(foot(app, forecast, pad));
    }

    Element::stacked(page_parts)
}

fn air_page(app: &Weather, place: &vde_toolkit::config::WeatherPlace, room: Room) -> View {
    let forecast = app
        .known_of(place)
        .and_then(|known| known.forecast.as_deref());

    air::view(place, forecast, room)
}

fn foot(app: &Weather, forecast: &Forecast, pad: f32) -> View {
    let since = app
        .telling_for(forecast)
        .since(forecast.fetched_at, app.now());
    let text = words::updated_foot(since);

    let link = Area {
        wide: Wide::Snug,
        around: (4.0, 2.0),
        means: Some(Message::Visits),
        ..Area::of(
            "foot-source",
            words_of(text, Size::Small, Tone::Faint, false),
        )
    };

    Element::with_room(
        Padding {
            before: pad,
            after: (pad - 4.0).max(0.0),
            above: 2.0,
            below: 10.0,
        },
        Element::row(vec![Element::Spread, link.into()]),
    )
}

fn nothing_yet() -> View {
    const SIGN: f32 = 32.0;

    let sign = drawn(SIGN, |rect, on| {
        let (ink, behind) = (on.wear.faint, on.wear.ground);

        on.icon_within(rect, SIGN, Icon::Place, ink, behind);
    });

    Element::stacked(vec![
        Element::Spread,
        Element::with_room(
            Padding {
                before: 24.0,
                after: 24.0,
                above: 0.0,
                below: 60.0,
            },
            Element::Several(
                Way::Flush,
                vec![
                    sign,
                    Element::gap(8.0),
                    centred(words::no_places_yet(), Size::Plain, Tone::Plain, true),
                    Element::gap(4.0),
                    centred(
                        words::first_start_line_one(),
                        Size::Plain,
                        Tone::Faint,
                        false,
                    ),
                    centred(
                        words::first_start_line_two(),
                        Size::Plain,
                        Tone::Faint,
                        false,
                    ),
                ],
            ),
        ),
        Element::Spread,
    ])
}

fn settings(app: &Weather, room: Room) -> View {
    let pad = room.pad();
    let mut rows = app.own.rows();

    let units = week::units(&mut rows.sheet);
    let text = vec![rows.font(), rows.text_size()];

    rows.sheet.card(words::weather_units(), None, units);
    rows.sheet.card(words::text(), None, text);

    let mut groups: Vec<View> = rows
        .sheet
        .groups
        .into_iter()
        .map(|group| group.view())
        .collect();

    groups.push(Element::with_room(
        Padding {
            before: 12.0,
            after: 0.0,
            above: 16.0,
            below: 0.0,
        },
        wrapping(words::settings_note(), Size::Small, Tone::Faint, false),
    ));

    Element::stacked(vec![
        head::settings_head(room),
        Element::scrolled(
            "own settings",
            Element::with_room(
                Padding {
                    before: pad,
                    after: pad,
                    above: 0.0,
                    below: 16.0,
                },
                Element::Several(Way::Flush, groups),
            ),
        ),
    ])
}

fn centred(text: &str, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Centred(Text {
        text: text.to_owned(),
        size,
        tone,
        is_bold,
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

pub fn is_bright_sky(sky: Sky, is_day: bool) -> bool {
    is_day && matches!(sky, Sky::Clear | Sky::MainlyClear | Sky::PartlyCloudy)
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

pub fn section_heading(text: &str, is_first: bool) -> View {
    Element::with_room(
        Padding {
            before: 0.0,
            after: 0.0,
            above: if is_first { 0.0 } else { 18.0 },
            below: 6.0,
        },
        Element::label(text),
    )
}

pub fn settings_title() -> &'static str {
    common::settings()
}
