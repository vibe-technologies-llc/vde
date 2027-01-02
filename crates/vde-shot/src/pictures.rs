use std::{
    fs::{self, File},
    path::Path,
    sync::{Arc, mpsc::channel},
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::{Modifiers, Pixels, Point, Rect, Size};
use vde_picture::write_a_png;
use vde_toolkit::{
    App, Desk, Input, Offscreen, Stroke,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    widgets::{self, Measure},
};

use crate::{
    alone::Alone,
    part::{Lit, Share},
    screens::{Screens, Seen},
    taker::{Captured, Message, Others, Selection, Taker},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/shot");
const SCREEN: Size = Size {
    width: 1600,
    height: 900,
};
const COVERED: Rect = Rect::new(180, 160, 760, 520);
const OVER: Rect = Rect::new(620, 300, 1100, 460);

fn window(size: Size, [blue, green, red]: [u8; 3]) -> Pixels {
    const ROUND: i32 = 12;
    const BAR: i32 = 36;

    let mut pixels = Pixels::clear(size);

    for y in 0..size.height {
        for x in 0..size.width {
            let aside = (ROUND - x).max(x + 1 + ROUND - size.width).max(0);
            let above = (ROUND - y).max(y + 1 + ROUND - size.height).max(0);
            let at = ((y * size.width + x) * 4) as usize;

            if aside * aside + above * above > ROUND * ROUND {
                continue;
            }

            let is_line = y > BAR && y % 28 < 4 && x % 300 > 30 && x < size.width - 40;
            let shade = if y < BAR || is_line { 2 } else { 1 };

            pixels.bytes[at..at + 4].copy_from_slice(&[
                blue.saturating_mul(shade),
                green.saturating_mul(shade),
                red.saturating_mul(shade),
                u8::MAX,
            ]);
        }
    }

    pixels
}

fn captured() -> Captured {
    let mut screen = Pixels {
        size: SCREEN,
        bytes: [150, 110, 80, 255].repeat((SCREEN.width * SCREEN.height) as usize),
    };
    let windows = [
        (OVER, [90, 60, 40], "over"),
        (COVERED, [40, 70, 50], "covered"),
    ]
    .map(|(area, colour, name)| {
        (
            Alone::of(window(area.size, colour), area.origin, None),
            name,
        )
    });

    for (alone, _) in windows.iter().rev() {
        let origin = alone.at.origin;

        screen = crate::pointer::laid_over(&screen, &alone.taken(false, None), origin);
    }

    let share = |at: i32, length: i32| (at as f32 / length as f32).clamp(0.0, 1.0);
    let lit = windows.map(|(alone, name)| Lit {
        share: Share {
            left: share(alone.at.origin.x, SCREEN.width),
            top: share(alone.at.origin.y, SCREEN.height),
            right: share(alone.at.right(), SCREEN.width),
            bottom: share(alone.at.bottom(), SCREEN.height),
        },
        program: name.to_owned(),
        identifier: name.to_owned(),
        is_active: false,
        alone: Some(alone),
        panel: None,
    });
    let screens = Screens::laid_out(&[Seen {
        name: "DP-1".to_owned(),
        at: Rect {
            origin: Point::default(),
            size: SCREEN,
        },
        pixels: SCREEN,
    }]);

    Captured::of(screens, vec![screen.into()], &[lit.to_vec()])
}

#[test]
#[ignore = "needs a GPU"]
fn what_is_lit_and_marked_over_a_covered_window_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let captured = Arc::new(captured());

    fs::create_dir_all(INTO).unwrap();

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let settings = Settings {
            appearance,
            ..Settings::default()
        };
        let (says, _said) = channel();

        let taker = Taker::over(
            (0, Arc::clone(&captured)),
            Arc::new(Mutex::new(Selection::new(&settings.pictures))),
            &settings.pictures,
            says,
            Others::default(),
        );
        let measure = Offscreen::<Taker>::measure_of(&renderer, &settings);

        let mut cover = Offscreen::of(taker, &settings, measure);

        cover.is_sized(SCREEN.width as u32, SCREEN.height as u32);

        let mut takes = |name: &str, messages: Vec<Message>| {
            for message in messages {
                cover.says(message);
            }

            cover.waits(Duration::from_secs(1));
            cover.hears_what_is_posted();

            let path = Path::new(INTO).join(format!("{look}-{name}.png"));

            write_a_png(
                &cover.pictured(&renderer).unwrap(),
                File::create(path).unwrap(),
            )
            .unwrap();

            let _ = cover.app_mut().hears(
                Input::Held(Modifiers::SHIFT),
                widgets::Rect::default(),
                &Measure::like(1.0, 8.0, 17.0),
                &mut Desk::default(),
            );
        };
        let over = |x: f32, y: f32| {
            Message::Stroke(Stroke::Over {
                across: x / SCREEN.width as f32,
                down: y / SCREEN.height as f32,
            })
        };
        let (across, down) = (300.0 / SCREEN.width as f32, 400.0 / SCREEN.height as f32);

        takes("desktop", vec![over(60.0, 800.0)]);
        takes("window-above", vec![over(1000.0, 500.0)]);
        takes("window-covered", vec![over(300.0, 400.0)]);
        takes(
            "marked-with-shift",
            vec![
                Message::Stroke(Stroke::Begins { across, down }),
                Message::Stroke(Stroke::Ends),
            ],
        );
    }
}
