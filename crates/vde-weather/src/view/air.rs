use std::rc::Rc;

use vde_sky::{AirQuality, Forecast, PollenLevel};
use vde_toolkit::{
    Area, Drawn, Element, Room as Padding, Way, Wide,
    config::WeatherPlace,
    page_head::{PageHead, Quiet},
    widgets::{Icon, Ink, Rect, Size},
};

use super::{Room, View, drawn, head::frame_head, section_heading};
use crate::{app::Message, told, words};

const ROW: f32 = 34.0;
const SIGN: f32 = 28.0;
const VALUE_WIDE: f32 = 72.0;
const BAR_WIDE: f32 = 120.0;
const BAR_NARROW: f32 = 90.0;
const PM25_SCALE: f32 = 25.0;
const PM10_SCALE: f32 = 50.0;
const OZONE_SCALE: f32 = 120.0;
const NO2_SCALE: f32 = 100.0;

struct MeasureRow {
    name: String,
    value: String,
    share: Option<f32>,
    is_faint: bool,
}

pub fn view(place: &WeatherPlace, forecast: Option<&Forecast>, room: Room) -> View {
    let back = Quiet {
        has_words: false,
        ..Quiet::of("back", Icon::Back, words::back(), Some(Message::LeavesAir))
    }
    .element();
    let refresh = Quiet {
        has_words: !room.is_narrow,
        ..Quiet::of(
            "refresh",
            Icon::Restart,
            words::refresh(),
            Some(Message::Refreshes(None)),
        )
    }
    .element();

    let head = PageHead {
        before: vec![back],
        about: if room.is_narrow {
            String::new()
        } else {
            place.name.clone()
        },
        ..PageHead::of(words::air_and_pollen(), vec![refresh])
    };

    let pad = room.pad();
    let body = forecast
        .and_then(|forecast| forecast.air.as_ref())
        .map(|air| content(air, room))
        .unwrap_or(Element::Spread);

    Element::stacked(vec![
        frame_head(room, head),
        Element::scrolled(
            "air",
            Element::with_room(
                Padding {
                    before: pad,
                    after: pad,
                    above: 0.0,
                    below: 16.0,
                },
                body,
            ),
        ),
    ])
}

fn content(air: &AirQuality, room: Room) -> View {
    let share = room.share;
    let mut parts = Vec::new();

    if let Some(rating) = air.rating() {
        let title = words::air_quality_is(rating.name().to_lowercase());
        let subtitle = air
            .european_aqi
            .map(|aqi| words::european_index(u64::from(aqi)));

        parts.push(Element::with_room(
            Padding {
                above: 2.0,
                below: 4.0,
                ..Padding::default()
            },
            summary_row(title, subtitle, share),
        ));
    }

    let pollutants = pollutant_rows(air);
    let pollen = pollen_rows(air);

    let mut columns = Vec::new();

    if !pollutants.is_empty() {
        columns.push(column(words::in_the_air_now(), pollutants, room));
    }

    if !pollen.is_empty() {
        columns.push(column(words::pollen_now(), pollen, room));
    }

    if room.is_narrow || columns.len() < 2 {
        parts.extend(columns);
    } else {
        let mut iter = columns.into_iter();

        let left = iter.next().unwrap();
        let right = iter.next().unwrap();

        parts.push(Element::Several(
            Way::Beside,
            vec![
                Area {
                    wide: Wide::Stretched,
                    around: (0.0, 0.0),
                    ..Area::of("air-col:0", left)
                }
                .into(),
                Element::blank(28.0, 1.0),
                Area {
                    wide: Wide::Stretched,
                    around: (0.0, 0.0),
                    ..Area::of("air-col:1", right)
                }
                .into(),
            ],
        ));
    }

    Element::Several(Way::Flush, parts)
}

fn summary_row(title: String, subtitle: Option<String>, share: f32) -> View {
    drawn(44.0 * share, move |rect, on| {
        let (text, faint, ground) = (on.wear.text, on.wear.faint, on.wear.ground);
        let side = on.of(SIGN);

        on.icon(
            Rect::new(
                rect.x,
                rect.y + ((rect.height - side) / 2.0).round(),
                side,
                side,
            ),
            Icon::Wind,
            faint,
            ground,
        );

        let left = rect.x + side + on.of(14.0);
        let wide = (rect.right() - left).max(0.0);
        let title_h = on.measure.letters(Size::Large).height;
        let sub_h = on.measure.letters(Size::Plain).height;

        let total = title_h + if subtitle.is_some() { sub_h } else { 0.0 };
        let top = rect.y + ((rect.height - total) / 2.0).round();

        on.left(
            Rect::new(left, top, wide, title_h),
            &title,
            Ink::of(text, ground).sized(Size::Large).bold(),
        );

        if let Some(subtitle) = &subtitle {
            on.left(
                Rect::new(left, top + title_h, wide, sub_h),
                subtitle,
                Ink::of(faint, ground),
            );
        }
    })
}

fn pollutant_rows(air: &AirQuality) -> Vec<MeasureRow> {
    let entries = [
        (words::pm25(), air.pm2_5, PM25_SCALE),
        (words::pm10(), air.pm10, PM10_SCALE),
        (words::ozone(), air.ozone, OZONE_SCALE),
        (words::nitrogen_dioxide(), air.nitrogen_dioxide, NO2_SCALE),
    ];

    entries
        .into_iter()
        .filter_map(|(name, value, scale)| {
            let value = value?;
            let formatted = vde_words::numbers().whole(value.round().max(0.0) as u64);

            Some(MeasureRow {
                name: name.to_owned(),
                value: words::ug_per_m3(formatted),
                share: Some((value / scale).clamp(0.0, 1.0)),
                is_faint: false,
            })
        })
        .collect()
}

fn pollen_rows(air: &AirQuality) -> Vec<MeasureRow> {
    air.pollen
        .iter()
        .map(|reading| {
            let share = match reading.level {
                PollenLevel::None => None,
                PollenLevel::Low => Some(0.25),
                PollenLevel::Moderate => Some(0.50),
                PollenLevel::High => Some(0.75),
                PollenLevel::VeryHigh => Some(1.0),
            };

            MeasureRow {
                name: reading.kind.name().to_owned(),
                value: told::pollen_level_name(reading.level).to_owned(),
                share,
                is_faint: reading.level == PollenLevel::None,
            }
        })
        .collect()
}

fn column(heading: &str, rows: Vec<MeasureRow>, room: Room) -> View {
    let mut parts = vec![section_heading(heading, false)];

    for row in rows {
        parts.push(measure_row(row, room));
    }

    Element::Several(Way::Flush, parts)
}

fn measure_row(row: MeasureRow, room: Room) -> View {
    let share = room.share;
    let is_narrow = room.is_narrow;
    let said = words::fact(&row.name, row.value.clone());

    Element::Drawn(Drawn {
        wide: None,
        tall: ROW * share,
        draw: Rc::new(move |rect, on| {
            let (text, faint, lifted, accent, ground) = (
                on.wear.text,
                on.wear.faint,
                on.wear.lifted,
                on.wear.accent,
                on.wear.ground,
            );
            let gap = on.of(12.0);
            let val_w = on.of(VALUE_WIDE * share);
            let bar_w = on.of(if is_narrow { BAR_NARROW } else { BAR_WIDE });

            let val_x = rect.right() - val_w;
            let val_ink = if row.is_faint { faint } else { text };

            on.right(
                Rect::new(val_x, rect.y, val_w, rect.height),
                &row.value,
                Ink::of(val_ink, ground),
            );

            let bar_x = val_x - gap - bar_w;

            if let Some(fill_share) = row.share {
                let thick = on.of(4.0);
                let y = rect.y + ((rect.height - thick) / 2.0).round();

                on.fill(Rect::new(bar_x, y, bar_w, thick), lifted, thick / 2.0);
                on.fill(
                    Rect::new(bar_x, y, (bar_w * fill_share).max(thick).round(), thick),
                    accent,
                    thick / 2.0,
                );
            }

            let name_w = (bar_x - gap - rect.x).max(0.0);

            on.left(
                Rect::new(rect.x, rect.y, name_w, rect.height),
                &row.name,
                Ink::of(text, ground),
            );
        }),
    })
    .spoken(said)
}
