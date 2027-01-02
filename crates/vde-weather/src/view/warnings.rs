use std::rc::Rc;

use vde_sky::{Forecast, Warning, WarningSeverity, sanitize_https_url, warning_source_for_country};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Tone, Way,
    config::WeatherPlace,
    widgets::{Icon, Size},
};

use super::{Room, View, words_of, wrapping};
use crate::{
    app::{Known, Message, Weather},
    words,
};

const ROW: f32 = 38.0;
const WIDE_FOR_INLINE_TIME: f32 = 460.0;

pub fn view(
    app: &Weather,
    place: &WeatherPlace,
    forecast: &Forecast,
    known: &Known,
    room: Room,
) -> Option<View> {
    let active = app.active_warnings_of(forecast);

    if active.is_empty() {
        let supported = !place.country_code.is_empty()
            && warning_source_for_country(&place.country_code).is_some();

        return if !supported {
            Some(wrapping(
                words::warnings_not_available(),
                Size::Small,
                Tone::Faint,
                false,
            ))
        } else if forecast.warnings_incomplete || forecast.warnings_fetched_at.is_none() {
            Some(wrapping(
                words::warnings_not_checked(),
                Size::Small,
                Tone::Faint,
                false,
            ))
        } else {
            None
        };
    }

    let mut cards = Vec::with_capacity(active.len() * 2 + 2);

    for (index, warning) in active.iter().enumerate() {
        if index > 0 {
            cards.push(Element::gap(6.0));
        }

        cards.push(card(app, forecast, warning, room));
    }

    if forecast.warnings_incomplete {
        cards.push(Element::gap(4.0));
        cards.push(wrapping(
            words::warnings_incomplete(),
            Size::Small,
            Tone::Faint,
            false,
        ));
    } else if (known.failure.is_some() || app.is_old(known))
        && let Some(fetched_at) = forecast.warnings_fetched_at
    {
        let since = app.telling_for(forecast).since(fetched_at, app.now());

        cards.push(Element::gap(4.0));
        cards.push(wrapping(
            words::warnings_from(since),
            Size::Small,
            Tone::Faint,
            false,
        ));
    }

    Some(Element::Several(Way::Flush, cards))
}

fn card(app: &Weather, forecast: &Forecast, warning: &Warning, room: Room) -> View {
    let now = app.now();
    let telling = app.telling_for(forecast);
    let is_unfolded = app.unfolded_warnings.contains(&warning.id);
    let is_high = warning.severity.is_high();
    let tone = if is_high { Tone::Warning } else { Tone::Plain };
    let ground = if is_high {
        Ground::Warning
    } else {
        Ground::Card
    };
    let sign_icon = icon_for(warning.severity);

    let until = telling.since(warning.expires, now);
    let title = words::warning_summary(warning.event.clone(), warning.severity.name());
    let until_label = words::warning_until(until.clone());
    let chevron = if is_unfolded {
        Icon::Above
    } else {
        Icon::Below
    };

    let sign = Element::Drawn(Drawn {
        wide: Some(18.0),
        tall: 18.0,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = if is_high {
                (on.wear.warning, on.wear.ground)
            } else {
                (on.wear.text, on.wear.raised)
            };

            on.icon_within(rect, 18.0, sign_icon, ink, behind);
        }),
    });

    let fold_sign = Element::Drawn(Drawn {
        wide: Some(16.0),
        tall: 16.0,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = if is_high {
                (on.wear.warning, on.wear.ground)
            } else {
                (on.wear.faint, on.wear.raised)
            };

            on.icon_within(rect, 16.0, chevron, ink, behind);
        }),
    });

    let header_inner = if room.wide >= WIDE_FOR_INLINE_TIME * room.share {
        Element::Several(
            Way::Across,
            vec![
                sign,
                wrapping(title, Size::Plain, tone, true),
                Element::Spread,
                words_of(until_label, Size::Small, Tone::Faint, false),
                fold_sign,
            ],
        )
    } else {
        Element::Several(
            Way::Across,
            vec![
                sign,
                Element::Several(
                    Way::Flush,
                    vec![
                        wrapping(title, Size::Plain, tone, true),
                        wrapping(until_label, Size::Small, Tone::Faint, false),
                    ],
                ),
                Element::Spread,
                fold_sign,
            ],
        )
    };

    let accessible = if is_unfolded {
        words::warning_row_unfolded(warning.event.clone(), warning.severity.name(), until)
    } else {
        words::warning_row_folded(warning.event.clone(), warning.severity.name(), until)
    };

    let header: View = Area {
        ground,
        around: (12.0, 6.0),
        least: ROW * room.share,
        means: Some(Message::TogglesWarning(warning.id.clone())),
        ..Area::of(format!("warning:{}", warning.id), header_inner)
    }
    .into();

    let header = header.called(accessible);

    if !is_unfolded {
        return header;
    }

    let mut details = Vec::new();
    let from = telling.since(warning.onset.unwrap_or(warning.sent), now);
    let to = telling.since(warning.expires, now);

    details.push(wrapping(
        words::warning_from_to(from, to),
        Size::Small,
        Tone::Faint,
        false,
    ));

    if !warning.area.is_empty() {
        details.push(wrapping(&warning.area, Size::Small, Tone::Faint, false));
    }

    if let Some(headline) = &warning.headline
        && headline != &warning.event
    {
        details.push(Element::gap(4.0));
        details.push(wrapping(headline, Size::Plain, Tone::Plain, true));
    }

    if !warning.description.is_empty() {
        details.push(Element::gap(4.0));
        details.push(wrapping(
            &warning.description,
            Size::Plain,
            Tone::Plain,
            false,
        ));
    }

    if let Some(instruction) = &warning.instruction {
        details.push(Element::gap(6.0));
        details.push(wrapping(
            words::warning_what_to_do(),
            Size::Small,
            Tone::Plain,
            true,
        ));
        details.push(wrapping(instruction, Size::Plain, Tone::Plain, false));
    }

    let issued = words::warning_issued_by(warning.sender.clone());
    let attribution = if warning.sender.eq_ignore_ascii_case(warning.source.name()) {
        issued
    } else {
        format!(
            "{issued} \u{b7} {}",
            words::warning_source(warning.source.name())
        )
    };
    let mut foot_parts = vec![wrapping(attribution, Size::Small, Tone::Faint, false)];

    if let Some(url) = warning.link.as_deref().and_then(sanitize_https_url) {
        foot_parts.push(Element::Quiet {
            text: words::warning_more_details().to_owned(),
            means: Some(Message::VisitsUrl(url)),
            is_small: true,
        });
    }

    details.push(Element::gap(6.0));
    details.push(Element::Several(Way::Across, foot_parts));

    let body: View = Area {
        ground: Ground::Card,
        around: (12.0, 8.0),
        ..Area::of(
            format!("warning-body:{}", warning.id),
            Element::Several(Way::Flush, details),
        )
    }
    .into();

    Element::Several(Way::Flush, vec![header, Element::gap(2.0), body])
}

pub const fn icon_for(severity: WarningSeverity) -> Icon {
    match severity {
        WarningSeverity::Extreme | WarningSeverity::Severe => Icon::Warning,
        WarningSeverity::Moderate | WarningSeverity::Minor | WarningSeverity::Unknown => Icon::Info,
    }
}
