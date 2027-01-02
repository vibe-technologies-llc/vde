use std::time::{Duration, Instant};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, wayland::Pointed};
use vde_vault::{Id, Item, Listed, Ring, USUAL};

use crate::{
    app::{Keyring, Message},
    keeper::Answer,
};

const A_FRAME_AT_144: Duration = Duration::from_micros(6_944);

fn listed(items: u64, apps: u64) -> Listed {
    let items = (0..items)
        .map(|id| Item {
            id: Id(id + 1),
            label: format!("Password number {id} of a made-up account"),
            by: format!("/usr/bin/app-{}", id % apps),
            content: "text/plain".to_owned(),
            attributes: [
                ("server".to_owned(), format!("server-{id}.example.org")),
                ("user".to_owned(), "somebody".to_owned()),
            ]
            .into(),
            made: 1_700_000_000,
            changed: 1_700_000_000 + id,
            read: Some(1_700_000_000 + id * 60),
            ..Item::default()
        })
        .collect();

    Listed {
        rings: vec![Ring {
            id: USUAL.to_owned(),
            items,
            ..Ring::default()
        }],
        usual: USUAL.to_owned(),
        ..Listed::default()
    }
}

fn middle_of(times: usize, mut does: impl FnMut()) -> Duration {
    let mut took: Vec<Duration> = (0..times)
        .map(|_| {
            let begun = Instant::now();

            does();
            begun.elapsed()
        })
        .collect();

    took.sort();
    took[times / 2]
}

fn measured(items: u64, apps: u64) -> [Duration; 4] {
    let renderer = Renderer::open_to_draw().unwrap();
    let settings = Settings::default();

    let opened = || {
        let measure = Offscreen::<Keyring>::measure_of(&renderer, &settings);
        let mut window = Offscreen::of(Keyring::default(), &settings, measure);

        window.is_sized(1000, 660);
        window.says(Message::Answered(Answer::Listed(listed(items, apps))));
        window
    };
    let first = middle_of(9, || {
        let _ = opened().pictured(&renderer).unwrap();
    });
    let mut window = opened();

    let _ = window.pictured(&renderer).unwrap();
    let tick = middle_of(101, || window.says(Message::Tick(Instant::now())));

    let pressed = middle_of(101, || {
        window.types(&KeyEvent::pressed(Key::Down, Modifiers::NONE));

        let _ = window.pictured(&renderer).unwrap();
    });

    window.points(Pointed::Moved { x: 420.0, y: 400.0 });

    let scrolled = middle_of(101, || {
        window.points(Pointed::Scrolled {
            across: 0.0,
            down: 40.0,
            is_smooth: true,
        });

        let _ = window.pictured(&renderer).unwrap();
    });

    [first, pressed, scrolled, tick]
}

#[test]
#[ignore = "needs a GPU and takes the time of a computer that does nothing else"]
fn a_keyring_of_hundreds_is_walked_and_scrolled_within_a_frame() {
    for (items, apps) in [(12, 4), (600, 12), (600, 1)] {
        let [first, pressed, scrolled, tick] = measured(items, apps);

        println!(
            "{items} items of {apps} apps: first {first:?}, key {pressed:?}, scroll {scrolled:?}, tick {tick:?}"
        );

        assert!(pressed < A_FRAME_AT_144 && scrolled < A_FRAME_AT_144);
    }
}
