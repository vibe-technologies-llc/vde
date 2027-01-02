use std::{
    env, fs,
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, Instant},
};

use vde_toolkit::{
    Offscreen,
    config::{Arranged, Settings},
    wayland::{Pointed, PointerButton},
    widgets::{Measure, Shape},
};
use vde_work::Orders;

use crate::files::{Files, Message};

const MANY: usize = 50_000;

fn shows(window: &Offscreen<Files>, name: &str) -> bool {
    window
        .shapes()
        .iter()
        .any(|shape| matches!(shape, Shape::Text { text, .. } if text.as_str() == name))
}

fn middle_of(mut all: Vec<Duration>) -> Duration {
    all.sort_unstable();
    all[all.len() / 2]
}

fn opened(folder: &Path, arranged: Arranged) -> Offscreen<Files> {
    let mut settings = Settings::default();

    settings.files.arranged = arranged;

    let mut window = Offscreen::of(
        Files::new(folder.to_path_buf()),
        &settings,
        Measure::like(1.0, 6.0, 17.0),
    );

    window.is_sized(1100, 720);
    window.says(Message::Begun(Orders::default()));

    while !shows(&window, "file 00000.txt") {
        thread::sleep(Duration::from_micros(200));
        window.hears_what_is_posted();
    }

    window
}

#[test]
#[ignore = "takes the time of a large folder and is read by a person"]
fn a_large_folder_is_timed() {
    const ROUNDS: usize = 9;
    const STEPS: usize = 200;

    let above = env::temp_dir().join(format!("vde-files-timed-{}", process::id()));
    let (small, large) = (above.join("small"), above.join("large"));

    fs::create_dir_all(&small).unwrap();
    fs::create_dir_all(&large).unwrap();
    fs::write(small.join("file 00000.txt"), "").unwrap();

    for at in 0..MANY {
        fs::write(large.join(format!("file {at:05}.txt")), "").unwrap();
    }

    for arranged in [Arranged::List, Arranged::Grid] {
        let opens = |folder: &PathBuf| {
            middle_of(
                (0..ROUNDS)
                    .map(|_| {
                        let began = Instant::now();

                        opened(folder, arranged);
                        began.elapsed()
                    })
                    .collect(),
            )
        };
        let (few, many) = (opens(&small), opens(&large));

        let mut window = opened(&large, arranged);

        window.points(Pointed::Moved { x: 700.0, y: 400.0 });

        let scrolls = middle_of(
            (0..STEPS)
                .map(|_| {
                    let began = Instant::now();

                    window.points(Pointed::Scrolled {
                        across: 0.0,
                        down: 60.0,
                        is_smooth: true,
                    });
                    began.elapsed()
                })
                .collect(),
        );
        let presses = middle_of(
            (0..STEPS)
                .map(|at| {
                    let y = 250.0 + (at % 10) as f64 * 40.0;
                    let began = Instant::now();

                    window.points(Pointed::Moved { x: 700.0, y });
                    window.points(Pointed::Pressed {
                        button: PointerButton::Left,
                        at: 1,
                    });
                    window.points(Pointed::Released {
                        button: PointerButton::Left,
                    });
                    began.elapsed()
                })
                .collect(),
        );

        println!(
            "{arranged:?}: one file {few:?}, {MANY} files {many:?}, a step {scrolls:?}, a press {presses:?}"
        );
    }

    fs::remove_dir_all(above).unwrap();
}
