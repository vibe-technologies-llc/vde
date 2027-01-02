use std::{f32::consts::TAU, sync::LazyLock};

use vde_config::{Painted, Settings};
use vde_core::{Drawing, Picture, Pixels, Rgb, Size};
use vde_theme::Accent;
use vde_toolkit::{
    Element, Setting, Swatch,
    widgets::{Icon, mixed},
};

use crate::{
    SettingsApp,
    sheet::{Change, Row, Sheet},
    words,
};

pub const OWN: &str = "own colour";

const DRAWN_AT: i32 = 20;

static OF_A_WALLPAPER: LazyLock<Option<Picture>> = LazyLock::new(|| dot(slanted));
static OF_ALL_HUES: LazyLock<Option<Picture>> = LazyLock::new(|| dot(all_around));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offers {
    OnesOwn,
    OfTheWallpaper,
}

pub fn row(sheet: &mut Sheet, app: &SettingsApp, offers: Offers) -> Row {
    let name = words::accent_colour();

    let accent = sheet.now(|settings| &mut settings.accent);
    let appearance = app.settings.appearance;
    let options = Accent::READY
        .iter()
        .map(|(_, ready)| (ready.seen_in(appearance, None), to(*ready).into()))
        .collect();
    let chosen = Accent::READY.iter().position(|(_, ready)| *ready == accent);

    let undo = (accent != Accent::default()).then(|| to(Accent::default()).into());
    let from_the_wallpaper = OF_A_WALLPAPER
        .clone()
        .filter(|_| offers == Offers::OfTheWallpaper)
        .map(|picture| Swatch {
            name: words::accent_from_wallpaper().to_owned(),
            picture,
            sign: Some(Icon::Image),
            is_chosen: accent == Accent::Wallpaper,
            means: Some(taken(app, accent).into()),
            raises: None,
        });
    let ones_own = OF_ALL_HUES
        .clone()
        .filter(|_| offers == Offers::OnesOwn)
        .map(|picture| Swatch {
            name: words::accent_ones_own().to_owned(),
            picture,
            sign: None,
            is_chosen: matches!(accent, Accent::Own(_)),
            means: None,
            raises: Some(OWN),
        });

    let more = from_the_wallpaper.into_iter().chain(ones_own).collect();
    let sought = [
        words::accent_colour_search(),
        words::accent_from_wallpaper(),
        words::accent_ones_own(),
    ]
    .join(", ");

    Row::of(
        name,
        &sought,
        Element::setting(
            name,
            "",
            Setting::Colours {
                options,
                chosen,
                more,
            },
            undo,
        ),
    )
}

pub fn of_the_wallpaper(sheet: &mut Sheet, app: &SettingsApp) -> Row {
    let accent = sheet.now(|settings| &mut settings.accent);

    Row::of(
        words::accent_from_wallpaper(),
        words::accent_from_wallpaper_about(),
        Element::setting(
            words::accent_from_wallpaper(),
            words::accent_from_wallpaper_about(),
            Setting::Switch {
                is_on: accent == Accent::Wallpaper,
                turned: taken(app, accent).into(),
            },
            None,
        ),
    )
}

fn taken(app: &SettingsApp, accent: Accent) -> Change {
    let of_the_wallpaper = app.walls.accent(&app.settings.wallpaper);

    if accent == Accent::Wallpaper {
        return to(Accent::default());
    }

    Change::by(move |settings| {
        settings.accent = Accent::Wallpaper;
        settings.wallpaper.accent = of_the_wallpaper;
    })
}

fn to(accent: Accent) -> Change {
    Change::to(|settings: &mut Settings| &mut settings.accent, accent)
}

pub fn hung(painted: Painted, accent: Option<Rgb>) -> Change {
    Change::by(move |settings| {
        settings.wallpaper.picture = None;
        settings.wallpaper.painted = painted;
        settings.wallpaper.accent = accent;
    })
}

fn dot(paint: fn(f32, f32) -> Rgb) -> Option<Picture> {
    Picture::of_a_drawing(
        DRAWN_AT,
        Drawing {
            fitted: &[],
            draw: Box::new(move |side| Some(disc(side, paint))),
        },
    )
}

fn disc(side: i32, paint: fn(f32, f32) -> Rgb) -> Pixels {
    const RIM: f32 = 0.18;

    let across = side as f32;
    let radius = across / 2.0;
    let rim = across / DRAWN_AT as f32;

    let mut bytes = Vec::with_capacity((side * side).max(0) as usize * Pixels::BYTES_OF_ONE);

    for row in 0..side {
        for column in 0..side {
            let right = column as f32 + 0.5 - radius;
            let down = row as f32 + 0.5 - radius;

            let away = right.hypot(down);
            let covered = (radius - away + 0.5).clamp(0.0, 1.0);
            let on_the_rim = (away - (radius - rim) + 0.5).clamp(0.0, 1.0);

            let colour = mixed(
                paint(right / across, down / across),
                Rgb::new(0xff, 0xff, 0xff),
                RIM * on_the_rim,
            );
            let part = |part: u8| (f32::from(part) * covered).round() as u8;

            bytes.extend([
                part(colour.blue),
                part(colour.green),
                part(colour.red),
                part(u8::MAX),
            ]);
        }
    }

    Pixels {
        size: Size {
            width: side,
            height: side,
        },
        bytes,
    }
}

fn slanted(right: f32, down: f32) -> Rgb {
    const DEGREES: f32 = 160.0;
    const STOPS: [(f32, Rgb); 3] = [
        (0.0, Rgb::new(0x1d, 0x2b, 0x4a)),
        (0.6, Rgb::new(0x7b, 0x5e, 0xa7)),
        (1.0, Rgb::new(0xe8, 0xa0, 0xb0)),
    ];

    let (sine, cosine) = DEGREES.to_radians().sin_cos();

    let along = (right * sine - down * cosine) / (sine.abs() + cosine.abs()) + 0.5;

    let [first, middle, last] = STOPS;

    let ((from, near), (to, far)) = if along < middle.0 {
        (first, middle)
    } else {
        (middle, last)
    };

    mixed(near, far, ((along - from) / (to - from)).clamp(0.0, 1.0))
}

fn all_around(right: f32, down: f32) -> Rgb {
    const HUES: [Rgb; 7] = [
        Rgb::new(0xf2, 0x93, 0x93),
        Rgb::new(0xe9, 0xd4, 0x7c),
        Rgb::new(0x9c, 0xd3, 0x8e),
        Rgb::new(0x7c, 0xd0, 0xca),
        Rgb::new(0x8f, 0xb8, 0xf5),
        Rgb::new(0xc4, 0xa7, 0xe7),
        Rgb::new(0xf2, 0xa6, 0xcd),
    ];

    let turned = (right.atan2(-down) / TAU).rem_euclid(1.0) * HUES.len() as f32;
    let place = turned as usize % HUES.len();

    mixed(HUES[place], HUES[(place + 1) % HUES.len()], turned.fract())
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::{all_around, disc, slanted};

    #[test]
    fn a_dot_is_round_and_clear_beyond_its_edge() {
        let drawn = disc(20, slanted);
        let alpha = |column: usize, row: usize| drawn.bytes[(row * 20 + column) * 4 + 3];

        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(19, 19), 0);
        assert_eq!(alpha(10, 10), u8::MAX);
        assert!(alpha(10, 0) > 0);
    }

    #[test]
    fn all_hues_begin_at_the_top_and_go_round_as_a_clock_does() {
        assert_eq!(all_around(0.0, -0.4), Rgb::new(0xf2, 0x93, 0x93));
        assert!(all_around(0.4, 0.0).green > all_around(-0.4, 0.0).green);
    }
}
