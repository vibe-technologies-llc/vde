use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process,
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Size, Written};
use vde_picture::write_a_png;
use vde_status::Device;
use vde_stream::{Dial, Knob, Mode, Packing, Rate, knobs};
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{
    app::{Camera, Message},
    eye::{Lensed, Sight},
    filming::Reached,
    kept::Kept,
    takes::{Folders, Sort, Take},
    tests::{Pretended, frame_of},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/camera");

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
    size: (u32, u32),
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

impl Stage<'_> {
    fn window(&self) -> (Offscreen<Camera>, Pretended) {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let folder = env::temp_dir().join(format!("vde-camera-pictures-{}", process::id()));
        let folders = Folders {
            photos: folder.join("Pictures"),
            films: folder.join("Videos"),
        };
        let world = Pretended {
            writes_films: true,
            ..Pretended::default()
        };

        let camera = Camera::new(Rc::new(world.clone()), folders, Kept::default(), None);
        let measure = Offscreen::<Camera>::measure_of(self.renderer, &settings);

        let mut window = Offscreen::of(camera, &settings, measure);
        let (width, height) = self.look.size;

        window.is_sized(width, height);

        while !window.app().is_listed || !window.app().can_film {
            window.hears_what_is_posted();
        }

        (window, world)
    }

    fn after(&self, name: &str, change: impl FnOnce(&mut Offscreen<Camera>, &Pretended)) {
        let (mut window, world) = self.window();
        let (width, height) = self.look.size;

        change(&mut window, &world);
        window.is_sized(width + 1, height);
        window.is_sized(width, height);
        window.waits(Duration::from_secs(1));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_all(&self) {
        let live = |window: &mut Offscreen<Camera>, world: &Pretended| {
            shows_a_camera(window, world);
            window.says(Message::Taken(Ok((taken(Sort::Photo), scene(320, 180)))));
        };
        let filming = |window: &mut Offscreen<Camera>, world: &Pretended| {
            live(window, world);
            window.says(Message::Films(true));
            window.says(Message::Shutter);
            window.says(Message::Filming(Reached::Going {
                bytes: 118_000_000,
                left: Some(Duration::from_secs(2 * 3600 + 300)),
                loudness: 0.2,
            }));

            if let Some(filmed) = &mut window.app_mut().filmed {
                filmed.begun = Instant::now().checked_sub(Duration::from_secs(42)).unwrap();
            }
        };

        self.after("01-live", live);
        self.after("02-card", |window, world| {
            live(window, world);
            window.says(Message::Card);
        });
        self.after("03-counting", |window, world| {
            live(window, world);
            window.says(Message::Times);
            window.says(Message::Shutter);
        });
        self.after("04-film", |window, world| {
            live(window, world);
            window.says(Message::Films(true));
        });
        self.after("05-filming", filming);
        self.after("06-looking", |window, world| {
            live(window, world);
            window.says(Message::Looks);
            window.says(Message::Drawn(
                taken(Sort::Photo).path,
                Some(scene(1280, 720)),
            ));
        });
        self.after("07-a-film", |window, world| {
            shows_a_camera(window, world);
            window.says(Message::Taken(Ok((taken(Sort::Film), scene(320, 180)))));
            window.says(Message::Looks);
        });
        self.after("08-binned", |window, world| {
            live(window, world);
            window.app_mut().binned = Some((1, Vec::new()));
            window.says(Message::Brightens);
        });
        self.after("09-starting", |window, _| {
            window.says(Message::Sight(Sight::Cameras(vec![lensed()])));
            window.says(Message::Sight(Sight::Starting));
        });
        self.after("10-asking", |window, _| {
            window.says(Message::Sight(Sight::Asking));
        });
        self.after("11-refused", |window, _| {
            window.says(Message::Sight(Sight::Refused));
        });
        self.after("12-no-camera", |window, _| {
            window.says(Message::Sight(Sight::Cameras(Vec::new())));
        });
        self.after("13-busy", |window, _| {
            let program = PathBuf::from("/usr/bin/meetings");
            let mut other = lensed();

            other.name = "other".to_owned();
            window.says(Message::Sight(Sight::Cameras(vec![lensed(), other])));
            window.says(Message::Sight(Sight::Busy(Some(program.clone()))));
            window.says(Message::Named(program, "Meetings".to_owned()));
        });
        self.after("14-silent", |window, _| {
            window.says(Message::Sight(Sight::Cameras(vec![lensed()])));
            window.says(Message::Sight(Sight::Silent));
        });
        self.after("15-unreachable", |window, _| {
            window.says(Message::Sight(Sight::Unreachable));
        });
    }
}

fn taken(sort: Sort) -> Take {
    let name = match sort {
        Sort::Photo => "Photo 2026-05-14 18.20.jpg",
        Sort::Film => "Film 2026-05-14 18.21.mp4",
    };

    Take {
        path: Path::new("/nowhere").join(name),
        sort,
    }
}

fn shows_a_camera(window: &mut Offscreen<Camera>, world: &Pretended) {
    window.says(Message::Sight(Sight::Cameras(vec![lensed()])));
    *world.newest.borrow_mut() = Some(frame_of(scene(1280, 720)));
    window.says(Message::Sight(Sight::Frame));
    window.says(Message::Heard(vec![Device {
        index: 1,
        name: "Built-in microphone".to_owned(),
        is_chosen: true,
        ..Device::default()
    }]));
}

fn lensed() -> Lensed {
    let mode = |width, height| Mode {
        packing: Packing::Mjpeg,
        size: Size { width, height },
        rate: Rate {
            count: 30,
            seconds: 1,
        },
    };
    let range = |id, usual| {
        (
            Knob {
                id,
                dial: Dial::Range {
                    least: 0,
                    most: 255,
                    step: 1,
                },
                usual,
            },
            usual,
        )
    };
    let switch = |id| {
        (
            Knob {
                id,
                dial: Dial::Switch,
                usual: 1,
            },
            1,
        )
    };

    Lensed {
        name: "built-in".to_owned(),
        label: "Built-in camera".to_owned(),
        modes: vec![mode(1280, 720), mode(640, 480)],
        knobs: vec![
            range(knobs::BRIGHTNESS, 128),
            (
                Knob {
                    id: knobs::EXPOSURE_HOW,
                    dial: Dial::Choice(vec![1, 3]),
                    usual: 3,
                },
                1,
            ),
            range(knobs::EXPOSURE, 90),
            switch(knobs::AUTOMATIC_WARMTH),
            range(knobs::WARMTH, 100),
            switch(knobs::AUTOMATIC_FOCUS),
            range(knobs::FOCUS, 40),
        ],
    }
}

fn scene(width: i32, height: i32) -> Picture {
    let at = |x: i32, y: i32| {
        let (across, down) = (x as f32 / width as f32, y as f32 / height as f32);

        let is_in = |left: f32, top: f32, right: f32, bottom: f32| {
            across >= left && across < right && down >= top && down < bottom
        };
        let is_round = |middle_x: f32, middle_y: f32, reach: f32| {
            let wide = (across - middle_x) * width as f32 / height as f32;

            wide.hypot(down - middle_y) < reach
        };
        let hill = 0.46 + (across * 14.0).sin() * 0.05;

        let [red, green, blue]: [u8; 3] = if down > 0.74 {
            if is_in(0.62, 0.6, 0.72, 0.86) {
                [196, 90, 70]
            } else {
                [122, 86, 58]
            }
        } else if is_in(0.62, 0.6, 0.72, 0.86) {
            [196, 90, 70]
        } else if is_in(0.12, 0.08, 0.56, 0.62) {
            if is_in(0.335, 0.08, 0.345, 0.62) || is_in(0.12, 0.345, 0.56, 0.36) {
                [236, 232, 224]
            } else if down > hill {
                [70, 110, 92]
            } else if is_round(0.45, 0.22, 0.06) {
                [250, 214, 120]
            } else {
                [150, 190, 226]
            }
        } else if is_in(0.8, 0.5, 0.9, 0.74) {
            [168, 110, 78]
        } else if is_round(0.85, 0.42, 0.11) {
            [76, 128, 84]
        } else {
            [206, 194, 178]
        };

        [blue, green, red, 255]
    };
    let bytes: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| at(x, y)))
        .collect();

    Picture::written_in(
        Pixels {
            size: Size { width, height },
            bytes: bytes.into(),
        },
        Written::default(),
    )
}

#[test]
#[ignore = "needs a GPU"]
fn the_camera_is_drawn_in_every_state() {
    let renderer = Renderer::open_to_draw().unwrap();
    let usual = |name, appearance, language| Look {
        name,
        appearance,
        text: Settings::default().text.size,
        language,
        size: (920, 552),
    };
    let looks = [
        usual("dark", Appearance::Dark, Language::English),
        usual("light", Appearance::Light, Language::English),
        usual("german", Appearance::Dark, Language::German),
        usual("arabic", Appearance::Dark, Language::Arabic),
        Look {
            text: Settings::default().text.size * 1.5,
            ..usual("large", Appearance::Dark, Language::Polish)
        },
        Look {
            size: (480, 300),
            ..usual("small", Appearance::Dark, Language::German)
        },
    ];

    fs::create_dir_all(INTO).unwrap();

    for look in looks {
        vde_words::settle(Some(look.language));
        Stage {
            renderer: &renderer,
            look,
        }
        .takes_all();
    }
}
