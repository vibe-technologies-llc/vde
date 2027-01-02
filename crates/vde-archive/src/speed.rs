use std::time::{Duration, Instant};

use vde_toolkit::{
    Offscreen,
    config::Settings,
    render::Renderer,
    wayland::{Pointed, PointerButton},
};

use crate::{
    app::{Archive, ArchiveApp},
    tests,
};

fn told(what: &str, mut took: Vec<Duration>) {
    took.sort();

    let at = |share: usize| took[(took.len() - 1) * share / 100];

    println!(
        "{what}: {:?} in the middle, {:?} or less in 95 of 100",
        at(50),
        at(95)
    );
}

fn window_of(archive: Archive, renderer: &Renderer) -> Offscreen<ArchiveApp> {
    let settings = Settings::default();
    let measure = Offscreen::<ArchiveApp>::measure_of(renderer, &settings);

    let mut window = Offscreen::of(tests::with(archive), &settings, measure);

    window.is_sized(980, 620);
    window
}

#[test]
#[ignore = "needs a GPU and measures: run with --release and --nocapture"]
fn how_long_a_picture_a_scroll_and_a_press_take() {
    const TIMES: usize = 120;
    const MANY: usize = 20_000;

    let renderer = Renderer::open_to_draw().unwrap();

    window_of(tests::full_of(MANY), &renderer)
        .pictured(&renderer)
        .unwrap();

    for (name, files) in [("a small archive", 12), ("20 000 files", MANY)] {
        let first = (0..20)
            .map(|_| {
                let archive = tests::full_of(files);
                let begun = Instant::now();
                let mut window = window_of(archive, &renderer);

                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect();

        told(&format!("{name}, first picture"), first);

        let mut window = window_of(tests::full_of(files), &renderer);

        let (x, y) = window.on_the_surface((420.0, 320.0));

        window.pictured(&renderer).unwrap();
        window.points(Pointed::Moved { x, y });

        let scrolled = (0..TIMES)
            .map(|_| {
                let begun = Instant::now();

                window.points(Pointed::Scrolled {
                    across: 0.0,
                    down: 45.0,
                    is_smooth: true,
                });
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect();

        told(&format!("{name}, scrolled"), scrolled);

        let pressed = (0..TIMES)
            .map(|nth| {
                let (x, y) = window.on_the_surface((420.0, 240.0 + (nth % 6) as f32 * 34.0));
                let begun = Instant::now();

                window.points(Pointed::Moved { x, y });
                window.points(Pointed::Pressed {
                    button: PointerButton::Left,
                    at: nth as u32 * 1_000,
                });
                window.points(Pointed::Released {
                    button: PointerButton::Left,
                });
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect();

        told(&format!("{name}, pressed"), pressed);
    }
}
