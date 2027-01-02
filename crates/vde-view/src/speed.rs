use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use vde_programs::Mimes;
use vde_toolkit::{Look, Offscreen, config::Settings, render::Renderer};

use crate::{
    scratch::Scratch,
    viewer::{Message, Viewer},
};

const WINDOW: (u32, u32) = (960, 732);
const PHOTO: (i32, i32) = (4240, 2832);

fn told(what: &str, mut took: Vec<Duration>) {
    took.sort();

    let at = |share: usize| took[(took.len() - 1) * share / 100];

    println!(
        "{what}: {:?} in the middle, {:?} or less in 95 of 100",
        at(50),
        at(95)
    );
}

fn window_of(path: PathBuf, renderer: &Renderer) -> Offscreen<Viewer> {
    let settings = Settings::default();
    let measure = Offscreen::<Viewer>::measure_of(renderer, &settings);
    let viewer = Viewer::of(path, settings.clone(), Mimes::load());

    let mut window = Offscreen::of(viewer, &settings, measure);

    window.is_sized(WINDOW.0, WINDOW.1);
    window
}

fn waits_until(window: &mut Offscreen<Viewer>, is_so: impl Fn(&Viewer) -> bool) {
    const PATIENCE: Duration = Duration::from_secs(30);

    let begun = Instant::now();

    while !is_so(window.app()) {
        assert!(begun.elapsed() < PATIENCE);

        thread::sleep(Duration::from_micros(200));
        window.hears_what_is_posted();
    }
}

fn memory_held() -> u64 {
    const PAGE: u64 = 4;

    fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|told| told.split(' ').nth(1)?.parse::<u64>().ok())
        .map_or(0, |pages| pages * PAGE / 1024)
}

#[test]
#[ignore = "needs a GPU and measures: run with --release and --nocapture"]
fn how_long_the_first_picture_the_next_and_a_step_of_the_zoom_take() {
    const PHOTOS: usize = 24;
    const OPENED: usize = 12;
    const ZOOMED: usize = 60;

    let scratch = Scratch::new("speed");
    let first = scratch.picture("00.jpg", PHOTO);

    for at in 1..PHOTOS {
        fs::copy(&first, scratch.at(&format!("{at:02}.jpg"))).unwrap();
    }

    let before = memory_held();
    let renderer = Renderer::open_to_draw().unwrap();

    window_of(first.clone(), &renderer)
        .pictured(&renderer)
        .unwrap();

    told(
        "first picture",
        (0..OPENED)
            .map(|_| {
                let begun = Instant::now();
                let mut window = window_of(first.clone(), &renderer);

                waits_until(&mut window, Viewer::shows_a_picture);
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect(),
    );

    let mut window = window_of(first, &renderer);

    waits_until(&mut window, Viewer::is_ready_for_the_next);
    println!(
        "held with {PHOTOS} photos: {} MB more",
        memory_held() - before
    );

    told(
        "next picture",
        (1..PHOTOS - 2)
            .map(|_| {
                let begun = Instant::now();

                window.says(Message::Step(1));
                window.pictured(&renderer).unwrap();

                let took = begun.elapsed();

                assert!(window.app().shows_a_picture());

                waits_until(&mut window, Viewer::is_ready_for_the_next);
                took
            })
            .collect(),
    );

    told(
        "a step of the zoom",
        (0..ZOOMED)
            .map(|nth| {
                let begun = Instant::now();
                let by = if nth % 20 < 10 { 1.0 } else { -1.0 };

                window.says(Message::Look(Look::Closer(by)));
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect(),
    );
}
