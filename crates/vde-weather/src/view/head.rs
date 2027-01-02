use std::rc::Rc;

use vde_sky::Forecast;
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Room as Padding, Tone,
    config::WeatherPlace,
    page_head::{PageHead, Quiet},
    widgets::{Icon, Ink, Rect, Size},
};

use super::{Room, View, drawn, sign_of, words_of, wrapping};
use crate::{
    app::{Known, Message, Weather},
    asking::Failure,
    told::{self, Telling},
    words,
};

const BANNER: f32 = 36.0;
const SKY_SIGN: f32 = 44.0;
const HEADLINE_TALL: f32 = 48.0;
const ROOM_FOR_A_BUTTON_BESIDE: f32 = 460.0;

pub fn frame_head(room: Room, head: PageHead<Message>) -> View {
    let extra = if room.is_narrow { 0.0 } else { 8.0 };

    Element::with_room(
        Padding {
            before: extra,
            after: extra,
            above: 4.0,
            below: 2.0,
        },
        head.element(),
    )
}

pub fn settings_head(room: Room) -> View {
    frame_head(room, PageHead::of(super::settings_title(), Vec::new()))
}

pub fn place_head(
    app: &Weather,
    place: &WeatherPlace,
    forecast: Option<&Forecast>,
    room: Room,
) -> View {
    if app.is_previewing() {
        let add = Element::with_room(
            Padding {
                after: 10.0,
                ..Padding::default()
            },
            Element::Button(Button {
                text: words::add_place().to_owned(),
                icon: Some(Icon::Plus),
                is_main: true,
                means: Some(Message::Adds(app.search.marked)),
            }),
        );

        let head = PageHead {
            about: if room.is_narrow {
                String::new()
            } else {
                place.region.clone()
            },
            ..PageHead::of(&place.name, vec![add])
        };

        return frame_head(room, head);
    }

    if let Some(forecast) = forecast
        && let Some((_, day)) = app.chosen_day_of(forecast)
    {
        let telling = app.telling_for(forecast);
        let back = Quiet {
            has_words: true,
            ..Quiet::of(
                "back-to-now",
                Icon::Clock,
                words::back_to_now(),
                Some(Message::BackToNow),
            )
        }
        .element();

        let head = PageHead {
            about: if room.is_narrow {
                String::new()
            } else {
                place.name.clone()
            },
            ..PageHead::of(telling.dates.day(day.date), vec![back])
        };

        return frame_head(room, head);
    }

    let mut commands = Vec::new();
    let has_air = forecast
        .and_then(|forecast| forecast.air.as_ref())
        .is_some_and(told::has_air_quality);

    if has_air {
        commands.push(
            Quiet {
                has_words: !room.is_narrow,
                ..Quiet::of(
                    "air",
                    Icon::Wind,
                    words::air_and_pollen(),
                    Some(Message::OpensAir),
                )
            }
            .element(),
        );
    }

    commands.push(
        Quiet {
            has_words: !room.is_narrow,
            ..Quiet::of(
                "refresh",
                Icon::Restart,
                words::refresh(),
                Some(Message::Refreshes(None)),
            )
        }
        .element(),
    );

    let head = PageHead {
        about: if room.is_narrow {
            String::new()
        } else {
            place.region.clone()
        },
        ..PageHead::of(&place.name, commands)
    };

    frame_head(room, head)
}

pub fn headline(app: &Weather, forecast: &Forecast, room: Room) -> View {
    let now = app.now();
    let share = room.share;
    let telling = app.telling_for(forecast);

    let (sky, temperature, sentence, subline) = if let Some((_, day)) = app.chosen_day_of(forecast)
    {
        let (hours, _) = app.shown_hours(forecast);
        let lowest_hour = hours
            .iter()
            .min_by(|left, right| left.temperature_c.total_cmp(&right.temperature_c));
        let low = telling.temperature(day.temp_min_c);

        let subline = lowest_hour.map_or_else(
            || words::day_lowest(low.clone()),
            |hour| words::day_lowest_at(low.clone(), telling.time(hour.span.end)),
        );

        (
            sign_of(day.sky, true),
            telling.temperature(day.temp_max_c),
            telling.for_day(forecast, day),
            subline,
        )
    } else {
        let moment = told::moment(forecast, now);
        let sky_name = moment.sky.name(moment.is_day);
        let felt = telling.temperature(moment.felt_c);

        let subline = if app.is_elsewhere(forecast) {
            words::now_sub_local(sky_name, felt, telling.time(now))
        } else {
            words::now_sub(sky_name, felt)
        };

        (
            sign_of(moment.sky, moment.is_day),
            telling.temperature(moment.temperature_c),
            telling.next(forecast, now),
            subline,
        )
    };

    let tall = HEADLINE_TALL * share;

    if room.is_narrow {
        let left = Element::Drawn(Drawn {
            wide: None,
            tall,
            draw: Rc::new(move |rect, on| {
                let (text, ground) = (on.wear.text, on.wear.ground);
                let side = on.of(SKY_SIGN);

                on.icon(
                    Rect::new(
                        rect.x,
                        rect.y + ((rect.height - side) / 2.0).round(),
                        side,
                        side,
                    ),
                    sky,
                    text,
                    ground,
                );

                let temp_x = rect.x + side + on.of(16.0);
                let temp_ink = Ink::of(text, ground).sized(Size::Display).bold();

                let temp_w = on.left(
                    Rect::new(
                        temp_x,
                        rect.y,
                        (rect.right() - temp_x).max(0.0),
                        rect.height,
                    ),
                    &temperature,
                    temp_ink,
                );
                let text_x = temp_x + temp_w.ceil() + on.of(20.0);
                let text_w = (rect.right() - text_x).max(0.0);
                let main_h = on.measure.letters(Size::Plain).height;
                let total = main_h * 2.0 + on.of(2.0);
                let top = rect.y + ((rect.height - total) / 2.0).round();

                on.left(
                    Rect::new(text_x, top, text_w, main_h),
                    &sentence,
                    Ink::of(text, ground).bold(),
                );
                on.left(
                    Rect::new(text_x, top + main_h + on.of(2.0), text_w, main_h),
                    &subline,
                    Ink::of(on.wear.faint, ground),
                );
            }),
        });

        return left;
    }

    drawn(tall, move |rect, on| {
        let (text, faint, ground) = (on.wear.text, on.wear.faint, on.wear.ground);
        let side = on.of(SKY_SIGN);

        on.icon(
            Rect::new(
                rect.x,
                rect.y + ((rect.height - side) / 2.0).round(),
                side,
                side,
            ),
            sky,
            text,
            ground,
        );

        let temp_x = rect.x + side + on.of(16.0);
        let temp_ink = Ink::of(text, ground).sized(Size::Display).bold();

        let temp_w = on.left(
            Rect::new(
                temp_x,
                rect.y,
                (rect.right() - temp_x).max(0.0),
                rect.height,
            ),
            &temperature,
            temp_ink,
        );
        let text_x = temp_x + temp_w.ceil() + on.of(20.0);
        let text_w = (rect.right() - text_x).max(0.0);
        let main_h = on.measure.letters(Size::Large).height;
        let sub_h = on.measure.letters(Size::Plain).height;

        let total = main_h + sub_h;
        let top = rect.y + ((rect.height - total) / 2.0).round();

        on.left(
            Rect::new(text_x, top, text_w, main_h),
            &sentence,
            Ink::of(text, ground).sized(Size::Large).bold(),
        );
        on.left(
            Rect::new(text_x, top + main_h, text_w, sub_h),
            &subline,
            Ink::of(faint, ground),
        );
    })
}

pub fn title_of(app: &Weather, failure: Failure, known: Option<&Known>) -> String {
    let now = app.now();

    match failure {
        Failure::NoNetwork => words::offline_no_forecast().to_owned(),
        Failure::Refused => words::refused().to_owned(),
        Failure::Untrusted => words::not_trusted().to_owned(),

        Failure::Patience(_) => known
            .and_then(|known| {
                let until = known.policy.held_until(now)?;
                let telling = known.forecast.as_deref().map_or_else(
                    || Telling {
                        zone: app.here.clone(),
                        ..app.telling.clone()
                    },
                    |forecast| app.telling_for(forecast),
                );

                Some(words::asked_to_wait_until(telling.time(until)))
            })
            .unwrap_or_else(|| words::asked_to_wait().to_owned()),

        Failure::Trouble => words::service_trouble().to_owned(),
        Failure::Silent => words::no_answer().to_owned(),
        Failure::Nonsense => words::not_understood().to_owned(),
    }
}

pub fn banner(app: &Weather, known: &Known, room: Room) -> Option<View> {
    let failure = known.failure?;
    let now = app.now();

    let message = match (failure, known.forecast.as_deref()) {
        (Failure::NoNetwork, Some(forecast)) => {
            let since = app.telling_for(forecast).since(forecast.fetched_at, now);

            words::offline_forecast_from(since)
        }

        (Failure::NoNetwork, None) => words::offline_no_forecast().to_owned(),

        (other, Some(forecast)) => {
            let since = app.telling_for(forecast).since(forecast.fetched_at, now);

            format!(
                "{}. {}",
                title_of(app, other, Some(known)),
                words::forecast_from(since)
            )
        }

        (other, None) => format!(
            "{}. {}",
            title_of(app, other, Some(known)),
            words::no_forecast()
        ),
    };

    let icon = Element::Drawn(Drawn {
        wide: Some(16.0),
        tall: 16.0,
        draw: Rc::new(|rect, on| {
            let (warning, ground) = (on.wear.warning, on.wear.ground);

            on.icon_within(rect, 16.0, Icon::Cut, warning, ground);
        }),
    });
    let again = Element::Button(Button {
        text: words::try_again().to_owned(),
        icon: None,
        is_main: false,
        means: app.can_try_again().then_some(Message::TriesAgain),
    });

    let is_beside = room.wide >= ROOM_FOR_A_BUTTON_BESIDE * room.share;
    let text = if is_beside {
        words_of(message, Size::Plain, Tone::Warning, false)
    } else {
        wrapping(message, Size::Plain, Tone::Warning, false)
    };

    let inner = if is_beside {
        Element::apart(10, vec![icon, text, Element::Spread, again])
    } else {
        Element::stacked(vec![
            Element::apart(10, vec![icon, text]),
            Element::row(vec![Element::Spread, again]),
        ])
    };
    let margin = (room.pad() - 12.0).max(4.0);

    Some(Element::with_room(
        Padding {
            before: margin,
            after: margin,
            above: 0.0,
            below: 12.0,
        },
        Area {
            ground: Ground::Warning,
            around: (12.0, 4.0),
            least: BANNER * room.share,
            ..Area::of("banner", inner)
        }
        .into(),
    ))
}
