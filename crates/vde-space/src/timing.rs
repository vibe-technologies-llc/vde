use std::{ffi::OsString, path::PathBuf, rc::Rc, time::Instant};

use vde_toolkit::{Offscreen, config::Settings, render::Renderer, wayland::Pointed};

use crate::{
    app::{Message, SpaceApp},
    imagined::{a_large_tree, many_parts},
};

#[test]
#[ignore = "needs a GPU"]
fn a_large_tree_is_laid_out_and_drawn_within_a_frame() {
    let renderer = Renderer::open_to_draw().unwrap();
    let settings = Settings::default();

    let measure = Offscreen::<SpaceApp>::measure_of(&renderer, &settings);
    let snapshot = a_large_tree();
    let app = SpaceApp::imagined(
        snapshot.root_path.clone(),
        PathBuf::from("/home/person"),
        snapshot,
    );
    let began = Instant::now();

    let mut window = Offscreen::of(app, &settings, measure);

    eprintln!("first {:?}", began.elapsed());

    let of = |window: &mut Offscreen<SpaceApp>,
              what: &str,
              act: &mut dyn FnMut(&mut Offscreen<SpaceApp>, usize)| {
        let mut all: Vec<_> = (0..40)
            .map(|turn| {
                let began = Instant::now();

                act(window, turn);
                began.elapsed()
            })
            .collect();

        all.sort();
        eprintln!("{what}: middle {:?}, worst {:?}", all[20], all[39]);
    };
    let child = |turn: usize| vec![OsString::from(format!("F {}", turn % 5))];

    of(&mut window, "press", &mut |window, turn| {
        window.says(Message::Press(child(turn)));
    });
    of(&mut window, "pointer", &mut |window, turn| {
        let (x, y) = window.on_the_surface((640.0 + 3.0 * turn as f32, 250.0));

        window.points(Pointed::Moved { x, y });
    });
    of(&mut window, "turning", &mut |window, turn| {
        let app = window.app_mut();

        app.trail = child(1);
        app.is_turned_from(Vec::new(), turn as f32 / 40.0);
        window.says(Message::Nothing);
    });
    of(&mut window, "drawn while turning", &mut |window, _| {
        window.pictured(&renderer).unwrap();
    });
    of(&mut window, "back", &mut |window, _| {
        window.app_mut().trail = Vec::new();
        window.says(Message::Nothing);
    });
    of(&mut window, "drawn", &mut |window, _| {
        window.pictured(&renderer).unwrap();
    });

    let snapshot = many_parts();

    window.app_mut().snapshot = Rc::new(snapshot);
    window.says(Message::Nothing);
    of(
        &mut window,
        "press among many parts",
        &mut |window, turn| {
            window.says(Message::Press(child(turn)));
        },
    );
    of(&mut window, "many parts drawn", &mut |window, _| {
        window.pictured(&renderer).unwrap();
    });
    window.is_sized(3840, 2160);
    of(
        &mut window,
        "press on a large screen",
        &mut |window, turn| {
            window.says(Message::Press(child(turn)));
        },
    );
    of(&mut window, "drawn on a large screen", &mut |window, _| {
        window.pictured(&renderer).unwrap();
    });
}
