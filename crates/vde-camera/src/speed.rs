use std::{
    env, process,
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Size, Written};
use vde_eye::Sight;
use vde_stream::knobs;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer};

use crate::{
    app::{Camera, Message},
    kept::Kept,
    pictures::lensed,
    takes::Folders,
    tests::{Pretended, frame_of},
};

const WINDOW: (u32, u32) = (1052, 628);
const SEEN: Size = Size {
    width: 1920,
    height: 1080,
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

fn seen(shade: u8) -> Picture {
    Picture::written_in(
        Pixels {
            size: SEEN,
            bytes: vec![shade; (SEEN.width * SEEN.height * 4) as usize].into(),
        },
        Written::default(),
    )
}

fn window_of(renderer: &Renderer) -> (Offscreen<Camera>, Pretended) {
    let settings = Settings::default();
    let folder = env::temp_dir().join(format!("vde-camera-speed-{}", process::id()));
    let folders = Folders {
        photos: folder.join("Pictures"),
        films: folder.join("Videos"),
    };
    let world = Pretended::default();

    let camera = Camera::new(Rc::new(world.clone()), folders, Kept::default(), None);
    let measure = Offscreen::<Camera>::measure_of(renderer, &settings);

    let mut window = Offscreen::of(camera, &settings, measure);

    window.is_sized(WINDOW.0, WINDOW.1);
    window.says(Message::Sight(Sight::Cameras(vec![lensed()])));
    (window, world)
}

#[test]
#[ignore = "needs a GPU and measures: run with --release and --nocapture"]
fn how_long_the_first_picture_the_next_and_a_step_of_a_slider_take() {
    const OPENED: usize = 20;
    const SEEN_AFTER_IT: u8 = 120;

    let renderer = Renderer::open_to_draw().unwrap();
    let shown = |window: &mut Offscreen<Camera>, world: &Pretended, picture: Picture| {
        *world.newest.borrow_mut() = Some(frame_of(picture));
        window.says(Message::Sight(Sight::Frame));
    };

    window_of(&renderer).0.pictured(&renderer).unwrap();

    told(
        "first picture",
        (0..OPENED)
            .map(|_| {
                let picture = seen(90);
                let begun = Instant::now();
                let (mut window, world) = window_of(&renderer);

                shown(&mut window, &world, picture);
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect(),
    );

    let (mut window, world) = window_of(&renderer);

    told(
        "laid out anew for the next picture of the camera",
        (0..SEEN_AFTER_IT)
            .map(|shade| {
                let picture = seen(shade);
                let begun = Instant::now();

                shown(&mut window, &world, picture);
                begun.elapsed()
            })
            .collect(),
    );
    told(
        "next picture of the camera, drawn",
        (0..SEEN_AFTER_IT)
            .map(|shade| {
                let picture = seen(shade);
                let begun = Instant::now();

                shown(&mut window, &world, picture);
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect(),
    );
    told(
        "a step of a slider, until it is ordered and drawn",
        (0..i32::from(SEEN_AFTER_IT))
            .map(|value| {
                let begun = Instant::now();

                window.says(Message::Turns(knobs::BRIGHTNESS, value));
                window.pictured(&renderer).unwrap();
                begun.elapsed()
            })
            .collect(),
    );
}
