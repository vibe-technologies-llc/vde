use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process,
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Size, Written};
use vde_eye::{Lensed, Sight};
use vde_picture::write_a_png;
use vde_status::Device;
use vde_stream::{Dial, Knob, Mode, Packing, Rate, knobs};
use vde_toolkit::{
    BESIDE_WHAT_IS_RAISED, Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets,
};
use vde_words::Language;

use crate::{
    app::{Camera, Message},
    filming::Reached,
    kept::Kept,
    takes::{Folders, Sort, Take},
    tests::{Pretended, frame_of},
    thumbs::Small,
    values,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/camera");

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
    size: (u32, u32),
}

#[derive(Clone, Copy)]
enum Hangs {
    MenuOver(widgets::Rect),
    LeafOver(widgets::Rect),
    At(f32, f32),
    Below((f32, f32)),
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

        while !window.app().is_listed || !window.app().can_film || window.app().icons.0.is_none() {
            window.hears_what_is_posted();
        }

        (window, world)
    }

    fn after(&self, name: &str, change: impl FnOnce(&mut Offscreen<Camera>, &Pretended)) {
        self.with_what_opens(name, |window, world| {
            change(window, world);
            None
        });
    }

    fn with_what_opens(
        &self,
        name: &str,
        change: impl FnOnce(&mut Offscreen<Camera>, &Pretended) -> Option<Hangs>,
    ) {
        let (mut window, world) = self.window();
        let (width, height) = self.look.size;

        window.raises_what_opens();

        let hangs = change(&mut window, &world);

        window.is_sized(width + 1, height);
        window.is_sized(width, height);
        window.waits(Duration::from_secs(1));

        let mut pixels = window.pictured(self.renderer).unwrap();

        if let Some(hangs) = hangs {
            let size = window.raised().unwrap();
            let card = window.pictured_raised(self.renderer).unwrap().unwrap();

            lay_over(&mut pixels, &card, hangs.lies(size));
        }

        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_all(&self) {
        let live = |window: &mut Offscreen<Camera>, world: &Pretended| {
            shows_a_camera(window, world, lensed());
            takes_six(window);
        };
        let filming = |window: &mut Offscreen<Camera>, world: &Pretended| {
            live(window, world);
            window.says(Message::Films(true));
            window.says(Message::Shutter);
            window.says(Message::Filming(Reached::Going {
                bytes: 118_000_000,
                left: Some(Duration::from_secs(2 * 3600 + 600)),
                loudness: 0.2,
            }));

            if let Some(filmed) = &mut window.app_mut().filmed {
                filmed.begun = Instant::now().checked_sub(Duration::from_secs(42)).unwrap();
                filmed.heard = (0..48)
                    .map(|at| {
                        let at = at as f32;

                        10.0_f32.powf(-1.5 + 0.9 * (at * 0.55).sin() * (at * 0.11).cos())
                    })
                    .collect();
            }

            window.says(Message::Brightens);
        };
        let looks = |window: &mut Offscreen<Camera>, world: &Pretended| {
            live(window, world);
            window.says(Message::Looks);

            let take = window.app().last().unwrap().clone();

            window.says(Message::Weighed(take.path.clone(), 2_400_000));
            window.says(Message::Drawn(take.path, Some(scene(1280, 720, 1))));
            window.app_mut().hint = None;
            knows_the_small_ones(window);
        };
        let opens = |value: &'static str| {
            move |window: &mut Offscreen<Camera>| {
                let lies = window.lies_where(&format!("value: {value}"))?;
                let hangs = if matches!(value, "timer" | "resolution" | "frame rate") {
                    Hangs::MenuOver(lies)
                } else {
                    Hangs::LeafOver(lies)
                };

                presses(window, (lies.x + 14.0, lies.y + 20.0));
                Some(hangs)
            }
        };

        self.after("photo", live);
        self.with_what_opens("exposure", |window, world| {
            let mut camera = lensed();

            camera.knobs[1].1 = 1;
            camera.knobs[2].1 = 154;
            shows_a_camera(window, world, camera);
            takes_six(window);
            opens("exposure")(window)
        });
        self.with_what_opens("white-balance", |window, world| {
            let mut camera = lensed();

            camera.knobs[3].1 = 0;
            camera.knobs[4].1 = 189;
            shows_a_camera(window, world, camera);
            takes_six(window);
            opens("white balance")(window)
        });
        self.with_what_opens("brightness", |window, world| {
            live(window, world);
            opens("brightness")(window)
        });
        self.with_what_opens("timer", |window, world| {
            live(window, world);
            opens("timer")(window)
        });
        self.after("counting", |window, world| {
            live(window, world);
            window.says(Message::TimesBy(5));
            window.says(Message::Shutter);

            if let Some(counting) = &mut window.app_mut().counting {
                counting.left = 3;
            }

            window.says(Message::Brightens);
        });
        self.after("video", |window, world| {
            live(window, world);
            window.says(Message::Films(true));
        });
        self.after("recording", filming);
        self.after("last-photo", looks);
        self.with_what_opens("right-click", |window, world| {
            live(window, world);

            let menu = window.app().menu_of_a_take();
            let lies = window.lies_where("last").unwrap();

            window.offers(menu);
            Some(Hangs::At(lies.x + 18.0, lies.y + 20.0))
        });
        self.with_what_opens("cameras", |window, world| {
            live(window, world);

            let (first, second, third) = (
                lensed(),
                named("other", "Solvik USB 4K"),
                named("third", "Document camera over the workbench"),
            );

            window.says(Message::Sight(Sight::Cameras(vec![first, second, third])));
            presses(window, (120.0, 17.0));
            Some(Hangs::Below((96.0, 34.0)))
        });
        self.after("trashed", |window, world| {
            shows_a_camera(window, world, lensed());
            window.says(Message::Taken(Ok((taken(2), scene(320, 180, 2)))));
            window.app_mut().binned = Some((1, Vec::new()));
            window.says(Message::Brightens);
        });
        self.after("in-use", |window, _| {
            let program = PathBuf::from("/usr/bin/meetings");

            takes_six(window);
            window.says(Message::Sight(Sight::Cameras(vec![
                lensed(),
                named("other", "Solvik USB 4K"),
            ])));
            window.says(Message::Sight(Sight::Busy(Some(program.clone()))));
            window.says(Message::Named(program, "Meetings".to_owned()));
        });
        self.after("no-camera", |window, _| {
            takes_six(window);
            window.says(Message::Sight(Sight::Cameras(Vec::new())));
        });
        self.after("no-access", |window, _| {
            takes_six(window);
            window.says(Message::Sight(Sight::Refused));
        });
        self.after("starting", |window, _| {
            window.says(Message::Sight(Sight::Cameras(vec![lensed()])));
            window.says(Message::Sight(Sight::Starting));
        });
        self.after("asking", |window, _| {
            window.says(Message::Sight(Sight::Asking));
        });
        self.after("silent", |window, _| {
            window.says(Message::Sight(Sight::Cameras(vec![lensed()])));
            window.says(Message::Sight(Sight::Silent));
        });
        self.after("unreachable", |window, _| {
            window.says(Message::Sight(Sight::Unreachable));
        });
        self.after("a-film", |window, world| {
            shows_a_camera(window, world, lensed());
            window.says(Message::Taken(Ok((taken(3), scene(320, 180, 3)))));
            window.says(Message::Looks);
        });
        self.after("settings", |window, world| {
            live(window, world);
            window.says(Message::Own(vde_toolkit::OwnAsked::Open));
        });

        if self.look.size.0 < 640 {
            self.with_what_opens("more", |window, world| {
                live(window, world);

                let lies = window.lies_at("More").unwrap();

                presses(window, (lies.x + 10.0, lies.y + 10.0));
                Some(Hangs::At(lies.right(), lies.y - values::ABOVE_THE_LINE))
            });
        }
    }
}

impl Hangs {
    fn lies(self, size: widgets::Rect) -> (f32, f32) {
        let gap = values::ABOVE_THE_LINE;

        match self {
            Self::At(x, y) => (x - size.width, y - size.height),
            Self::Below(at) => at,

            Self::MenuOver(lies) => (lies.x, lies.y - gap - size.height),

            Self::LeafOver(lies) => (
                (lies.x + (lies.width - size.width) / 2.0).round(),
                lies.y - gap - size.height,
            ),
        }
    }
}

fn lay_over(below: &mut Pixels, card: &Pixels, (x, y): (f32, f32)) {
    let scale = |length: f32| length.round() as i32 - BESIDE_WHAT_IS_RAISED;
    let (left, top) = (scale(x), scale(y));

    for (at, pixel) in card.bytes.as_chunks::<4>().0.iter().enumerate() {
        let at = at as i32;
        let to = (left + at % card.size.width, top + at / card.size.width);

        if to.0 < 0 || to.1 < 0 || to.0 >= below.size.width || to.1 >= below.size.height {
            continue;
        }

        let from = (to.1 * below.size.width + to.0) as usize * 4;
        let left_of_it = 255 - u16::from(pixel[3]);

        for (part, over) in below.bytes[from..from + 3].iter_mut().zip(pixel) {
            *part = (u16::from(*over) + u16::from(*part) * left_of_it / 255).min(255) as u8;
        }
    }
}

fn presses(window: &mut Offscreen<Camera>, at: (f32, f32)) {
    let (x, y) = window.on_the_surface(at);

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 1,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

fn takes_six(window: &mut Offscreen<Camera>) {
    for nth in (1..=6).rev() {
        window.says(Message::Taken(Ok((taken(nth), scene(320, 180, nth)))));
    }

    window.says(Message::Brightens);
}

fn knows_the_small_ones(window: &mut Offscreen<Camera>) {
    for nth in 1..=6 {
        let small = Small {
            picture: Some(scene(320, 180, nth)),
            lasts: (nth == 3).then(|| Duration::from_secs(42)),
        };

        window.app().thumbs.knows(taken(nth).path, small);
    }

    window.says(Message::Brightens);
}

fn taken(nth: usize) -> Take {
    const NAMES: [&str; 6] = [
        "Photo 11.42.10.jpg",
        "Photo 11.40.37.jpg",
        "Video 11.35.02.mp4",
        "Photo 11.31.58.jpg",
        "Photo 11.30.12.jpg",
        "Photo 11.28.44.jpg",
    ];

    let path = Path::new("/nowhere").join(NAMES[nth - 1]);

    Take {
        sort: Sort::of(&path).unwrap(),
        path,
    }
}

fn named(name: &str, label: &str) -> Lensed {
    Lensed {
        name: name.to_owned(),
        label: label.to_owned(),
        ..lensed()
    }
}

fn shows_a_camera(window: &mut Offscreen<Camera>, world: &Pretended, camera: Lensed) {
    window.says(Message::Sight(Sight::Cameras(vec![camera])));
    *world.newest.borrow_mut() = Some(frame_of(scene(1280, 720, 0)));
    window.says(Message::Sight(Sight::Frame));
    window.says(Message::Heard(vec![Device {
        index: 1,
        name: "Built-in microphone".to_owned(),
        is_chosen: true,
        ..Device::default()
    }]));
}

pub fn lensed() -> Lensed {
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
        modes: vec![mode(1920, 1080), mode(1280, 720), mode(640, 480)],
        knobs: vec![
            range(knobs::BRIGHTNESS, 128),
            (
                Knob {
                    id: knobs::EXPOSURE_HOW,
                    dial: Dial::Choice(vec![1, 3]),
                    usual: 3,
                },
                3,
            ),
            range(knobs::EXPOSURE, 128),
            switch(knobs::AUTOMATIC_WARMTH),
            range(knobs::WARMTH, 100),
            switch(knobs::AUTOMATIC_FOCUS),
            range(knobs::FOCUS, 40),
        ],
    }
}

fn scene(width: i32, height: i32, nth: usize) -> Picture {
    let darker = 1.0 - nth as f32 * 0.07;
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

        let [blue, green, red] = [blue, green, red].map(|part| (f32::from(part) * darker) as u8);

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

fn draws(look: Look) {
    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(look.language));
    Stage {
        renderer: &Renderer::open_to_draw().unwrap(),
        look,
    }
    .takes_all();
}

fn usual(name: &'static str, appearance: Appearance) -> Look {
    Look {
        name,
        appearance,
        text: Settings::default().text.size,
        language: Language::English,
        size: (1052, 628),
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_the_dark() {
    draws(usual("dark", Appearance::Dark));
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_light() {
    draws(usual("light", Appearance::Light));
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_from_the_right_to_the_left() {
    draws(Look {
        language: Language::Arabic,
        ..usual("right-to-left", Appearance::Dark)
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_with_large_text() {
    draws(Look {
        text: Settings::default().text.size * 1.5,
        ..usual("large", Appearance::Dark)
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_a_narrow_window() {
    draws(Look {
        size: (480, 620),
        ..usual("narrow", Appearance::Dark)
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_the_smallest_window() {
    draws(Look {
        size: (480, 300),
        ..usual("small", Appearance::Dark)
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_a_window_of_a_middling_width() {
    draws(Look {
        size: (760, 420),
        ..usual("middling", Appearance::Dark)
    });
}
