use std::{
    fs::{self, File},
    path::Path,
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{Modifiers, Pixels, Point, Rect, Size};
use vde_picture::write_a_png;
use vde_toolkit::{
    App, BESIDE_WHAT_IS_RAISED, Desk, Input, Offscreen, Stroke,
    config::{Afterwards, ColourFormat, ColourSample, Films, Settings},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::{self, Measure},
};

use crate::{
    alone::Alone,
    colours::Colour,
    cover::{self, Aiming, Cover, Covers},
    editor::{Editor, Message as EditorMessage},
    hidden::Hidden,
    marks::Tool,
    part::{Lit, Share},
    picked::{self, Picked},
    screens::{Screens, Seen},
    signs::{Sign, Signs},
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

#[test]
#[ignore = "measures with a graphics card"]
fn the_time_to_the_first_picture_and_to_follow_the_pointer_is_told() {
    const MOVES: usize = 200;

    let renderer = Renderer::open_to_draw().unwrap();
    let settings = Settings::default();
    let middle = |mut times: Vec<Duration>| {
        times.sort_unstable();
        (times[times.len() / 2], times[times.len() * 95 / 100])
    };
    let mut firsts = Vec::new();

    for _ in 0..20 {
        let captured = Arc::new(captured());
        let (says, _said) = channel();
        let began = Instant::now();

        let taker = Taker::over(
            (0, captured),
            Arc::new(Mutex::new(Selection::new(&settings.pictures))),
            &settings.pictures,
            says,
            Others::default(),
        );
        let measure = Offscreen::<Taker>::measure_of(&renderer, &settings);

        let mut cover = Offscreen::of(taker, &settings, measure);

        cover.is_sized(SCREEN.width as u32, SCREEN.height as u32);
        cover.pictured(&renderer).unwrap();
        firsts.push(began.elapsed());
    }

    println!("first picture: {:?}", middle(firsts));

    let (says, _said) = channel();
    let taker = Taker::over(
        (0, Arc::new(captured())),
        Arc::new(Mutex::new(Selection::new(&settings.pictures))),
        &settings.pictures,
        says,
        Others::default(),
    );
    let measure = Offscreen::<Taker>::measure_of(&renderer, &settings);

    let mut cover = Offscreen::of(taker, &settings, measure);

    cover.is_sized(SCREEN.width as u32, SCREEN.height as u32);
    cover.pictured(&renderer).unwrap();

    let at = |place: usize| {
        (
            0.3 + 0.4 * place as f32 / MOVES as f32,
            0.3 + 0.3 * place as f32 / MOVES as f32,
        )
    };
    let timed = |cover: &mut Offscreen<Taker>, name: &str, stroke: fn(f32, f32) -> Stroke| {
        let times = (0..MOVES)
            .map(|place| {
                let (across, down) = at(place);
                let began = Instant::now();

                cover.says(Message::Stroke(stroke(across, down)));
                cover.hears_what_is_posted();
                cover.pictured(&renderer).unwrap();
                began.elapsed()
            })
            .collect();

        println!("{name}: {:?}", middle(times));
    };

    timed(&mut cover, "pointing", |across, down| Stroke::Over {
        across,
        down,
    });
    cover.says(Message::Stroke(Stroke::Begins {
        across: 0.1,
        down: 0.1,
    }));
    timed(&mut cover, "dragging an area", |across, down| {
        Stroke::Goes { across, down }
    });
    cover.says(Message::Stroke(Stroke::Ends));
    std::thread::sleep(Duration::from_millis(500));
    cover.hears_what_is_posted();
    cover.says(Message::Pick(Tool::Pen));
    cover.pictured(&renderer).unwrap();
    cover.says(Message::Stroke(Stroke::Begins {
        across: 0.2,
        down: 0.2,
    }));
    timed(&mut cover, "drawing with the pen", |across, down| {
        Stroke::Goes { across, down }
    });
}

const DESK: &str = "VDE_SHOT_DESK";
const VIEWER: Rect = Rect::new(580, 58, 960, 732);
const FILES: Rect = Rect::new(40, 104, 1100, 720);

struct Stage<'a> {
    cover: Offscreen<Taker>,
    renderer: &'a Renderer,
    size: Size,
    look: String,
}

fn cut(from: &Pixels, area: Rect) -> Pixels {
    let bytes = (area.origin.y..area.bottom())
        .flat_map(|y| {
            let at = |x: i32| ((y * from.size.width + x) * 4) as usize;

            from.bytes[at(area.origin.x)..at(area.right())]
                .iter()
                .copied()
        })
        .collect();

    Pixels {
        size: area.size,
        bytes,
    }
}

fn desk_as_drawn(size: Size) -> Captured {
    let Some(path) = std::env::var_os(DESK) else {
        return captured();
    };
    let screen = Pixels {
        size: SCREEN,
        bytes: fs::read(path).unwrap(),
    };
    let share = |at: i32, length: i32| (at as f32 / length as f32).clamp(0.0, 1.0);

    let lit = [(VIEWER, "viewer"), (FILES, "files")]
        .map(|(area, name)| Lit {
            share: Share {
                left: share(area.origin.x, size.width),
                top: share(area.origin.y, size.height),
                right: share(area.right(), size.width),
                bottom: share(area.bottom(), size.height),
            },
            program: name.to_owned(),
            identifier: name.to_owned(),
            is_active: false,
            alone: (size == SCREEN).then(|| Alone::of(cut(&screen, area), area.origin, None)),
            panel: None,
        })
        .to_vec();
    let whole = Rect {
        size,
        ..Rect::default()
    };
    let screens = Screens::laid_out(&[Seen {
        name: "DP-1".to_owned(),
        at: whole,
        pixels: size,
    }]);

    Captured::of(screens, vec![cut(&screen, whole).into()], &[lit])
}

impl<'a> Stage<'a> {
    fn of(
        (look, settings, size): (&str, &Settings, Size),
        films: bool,
        renderer: &'a Renderer,
    ) -> Self {
        let (says, _said) = channel();
        let wishes = Films {
            has_the_sound: true,
            has_the_microphone: true,
            ..Films::default()
        };
        let captured = desk_as_drawn(size);
        let last = (size == SCREEN).then_some(Rect::new(690, 140, 560, 380));
        let signs = Signs::known([(
            "viewer",
            Sign {
                name: "Yellow house.jpg".to_owned(),
                icon: None,
            },
        )]);

        let taker = Taker::over(
            (0, Arc::new(captured)),
            Arc::new(Mutex::new(
                Selection::new(&settings.pictures)
                    .filming(films, wishes)
                    .offering_again(last),
            )),
            &settings.pictures,
            says,
            Others::default(),
        )
        .naming(signs)
        .measuring(|_| Box::new(()));
        let measure = Offscreen::<Taker>::measure_of(renderer, settings);

        let mut cover = Offscreen::of(taker, settings, measure);

        cover.raises_what_opens();
        cover.is_sized(size.width as u32, size.height as u32);

        Self {
            cover,
            renderer,
            size,
            look: look.to_owned(),
        }
    }

    fn strokes(&mut self, from: (f32, f32), to: (f32, f32), is_let_go: bool) {
        let share = |(x, y): (f32, f32)| (x / self.size.width as f32, y / self.size.height as f32);
        let ((across, down), (then_across, then_down)) = (share(from), share(to));
        let ends = is_let_go.then_some(Stroke::Ends);

        for stroke in [
            Stroke::Begins { across, down },
            Stroke::Goes {
                across: then_across,
                down: then_down,
            },
        ]
        .into_iter()
        .chain(ends)
        {
            self.cover.says(Message::Stroke(stroke));
            self.cover.hears_what_is_posted();
        }

        if is_let_go {
            let until = Instant::now() + Duration::from_millis(400);

            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
                self.cover.hears_what_is_posted();
            }
        }
    }

    fn takes(&mut self, name: &str) {
        self.cover.waits(Duration::from_secs(1));
        self.cover.hears_what_is_posted();

        let mut pixels = self.cover.pictured(self.renderer).unwrap();
        let raised = self.cover.pictured_raised(self.renderer).unwrap();

        if let (Some(raised), Some(at)) = (raised, self.cover.raised()) {
            let origin = Point {
                x: at.x as i32 - BESIDE_WHAT_IS_RAISED,
                y: at.y as i32 - BESIDE_WHAT_IS_RAISED,
            };

            pixels = crate::pointer::laid_over(&pixels, &raised, origin);
        }

        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn clicks(&mut self, button: PointerButton, (x, y): (f64, f64)) {
        self.cover.points(Pointed::Moved { x, y });
        self.cover.points(Pointed::Pressed { button, at: 0 });
        self.cover.points(Pointed::Released { button });
    }
}

fn draws_what_the_drawing_shows(stage: &mut Stage<'_>, (right, bottom): (f32, f32)) {
    let (left, top) = (right - 760.0, bottom - 520.0);

    stage.strokes((left, top), (right, bottom), true);
    stage.takes("area-kept");

    stage.cover.says(Message::Pick(Tool::Pixelate));
    stage.strokes(
        (left + 572.0, top + 304.0),
        (left + 668.0, top + 412.0),
        true,
    );
    stage.cover.says(Message::Pick(Tool::Box));
    stage.strokes(
        (left + 374.0, top + 294.0),
        (left + 481.0, top + 486.0),
        true,
    );
    stage.takes("box-chosen");
    stage.cover.says(Message::Pick(Tool::Text));
    stage.takes("text");
    stage.cover.says(Message::Pick(Tool::Arrow));
    stage.strokes((left + 320.0, top + 92.0), (left + 486.0, top + 60.0), true);
    stage.cover.says(Message::Pick(Tool::Arrow));
    stage.takes("drawing");

    stage.clicks(
        PointerButton::Right,
        (f64::from(left) + 440.0, f64::from(top) + 190.0),
    );
    stage.takes("right-click");
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_at_the_area_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let narrow = Size {
        width: 1000,
        height: 700,
    };

    fs::create_dir_all(INTO).unwrap();

    for (look, appearance, text, size) in [
        ("dark", Appearance::Dark, 1.0, SCREEN),
        ("light", Appearance::Light, 1.0, SCREEN),
        ("large", Appearance::Dark, 1.5, SCREEN),
        ("narrow", Appearance::Dark, 1.0, narrow),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size *= text;

        let corner = if size == SCREEN {
            (1450.0, 660.0)
        } else {
            (900.0, 640.0)
        };
        let asked = (look, &settings, size);
        let mut stage = Stage::of(asked, false, &renderer);
        let over = |x: f32, y: f32| {
            Message::Stroke(Stroke::Over {
                across: x / size.width as f32,
                down: y / size.height as f32,
            })
        };

        stage.cover.says(over(corner.0 - 345.0, 428.0));
        stage.takes("window");
        stage.strokes(
            (corner.0 - 760.0, corner.1 - 520.0),
            (corner.0 - 200.0, corner.1 - 140.0),
            false,
        );
        stage.takes("area");

        let mut stage = Stage::of(asked, false, &renderer);

        draws_what_the_drawing_shows(&mut stage, corner);

        let mut stage = Stage::of(asked, false, &renderer);

        stage.strokes((corner.0 - 760.0, corner.1 - 520.0), corner, true);
        stage.clicks(
            PointerButton::Left,
            (f64::from(corner.0) - 730.0, f64::from(corner.1) - 543.0),
        );
        stage.takes("size");

        let mut stage = Stage::of(asked, true, &renderer);

        stage.strokes((corner.0 - 760.0, corner.1 - 520.0), corner, true);

        for peak in [0.02, 0.1, 0.3, 0.6, 0.9, 0.4, 0.3, 0.8, 0.5, 0.2, 0.1, 0.04] {
            stage.cover.says(Message::Heard(peak));
        }

        stage.takes("record");

        let mut stage = Stage::of(asked, false, &renderer);

        stage.cover.says(Message::Whole);
        stage.takes("whole");
    }
}

#[test]
#[ignore = "needs a GPU"]
fn the_editor_and_the_countdown_are_drawn_to_look_at() {
    let Some(picture) = std::env::var_os("VDE_SHOT_PICTURE") else {
        return;
    };
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    for (look, appearance, text, (width, height)) in [
        ("dark", Appearance::Dark, 1.0, (1100, 686)),
        ("light", Appearance::Light, 1.0, (1100, 686)),
        ("large", Appearance::Dark, 1.5, (1100, 686)),
        ("narrow", Appearance::Dark, 1.0, (520, 586)),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size *= text;

        let measure = Offscreen::<Editor>::measure_of(&renderer, &settings);
        let mut editor = Editor::of(picture.clone().into(), &settings.pictures);
        let mut desk = Desk::default();

        editor.settled(&settings, &mut desk);

        let mut window = Offscreen::of(editor, &settings, measure);

        window.is_sized(width, height);

        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(20));
            window.hears_what_is_posted();
        }

        let share = |(x, y): (f32, f32)| (x / 760.0, y / 520.0);

        for (tool, from, to) in [
            (Tool::Pixelate, (572.0, 304.0), (668.0, 412.0)),
            (Tool::Box, (374.0, 294.0), (481.0, 486.0)),
            (Tool::Arrow, (320.0, 92.0), (486.0, 60.0)),
        ] {
            let ((across, down), (to_across, to_down)) = (share(from), share(to));

            window.says(EditorMessage::Pick(tool));

            for stroke in [
                Stroke::Begins { across, down },
                Stroke::Goes {
                    across: to_across,
                    down: to_down,
                },
                Stroke::Ends,
            ] {
                window.says(EditorMessage::Stroke(stroke));
                window.hears_what_is_posted();
            }
        }

        let kept = |name: &str, window: &mut Offscreen<Editor>| {
            window.waits(Duration::from_secs(1));

            let path = Path::new(INTO).join(format!("{look}-{name}.png"));

            write_a_png(
                &window.pictured(&renderer).unwrap(),
                File::create(path).unwrap(),
            )
            .unwrap();
        };

        kept("editor", &mut window);
        window.says(EditorMessage::Pick(Tool::Box));
        kept("editor-box", &mut window);
        window.says(EditorMessage::Pick(Tool::Text));
        kept("editor-text", &mut window);

        let mut countdown = Offscreen::of(
            crate::waiting::tests::countdown(Duration::from_secs(3)).0,
            &settings,
            Offscreen::<crate::waiting::Countdown>::measure_of(&renderer, &settings),
        );

        countdown.is_sized(640, 100);

        let path = Path::new(INTO).join(format!("{look}-countdown.png"));

        write_a_png(
            &countdown.pictured(&renderer).unwrap(),
            File::create(path).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "needs a GPU"]
fn uploading_in_the_tool_and_the_editor_is_drawn_to_look_at() {
    const SMALL: Size = Size {
        width: 1100,
        height: 700,
    };

    let renderer = Renderer::open_to_draw().unwrap();
    let picture = std::env::temp_dir().join("vde-shot-upload-drawn.png");
    let settings_of = |appearance, text, uploads| {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text;
        settings.pictures.uploads = uploads;
        settings
    };

    fs::create_dir_all(INTO).unwrap();
    write_a_png(
        &window(
            Size {
                width: 760,
                height: 520,
            },
            [90, 60, 40],
        ),
        File::create(&picture).unwrap(),
    )
    .unwrap();

    for (look, appearance, text, uploads) in [
        ("dark", Appearance::Dark, 1.0, true),
        ("light", Appearance::Light, 1.0, true),
        ("large", Appearance::Dark, 1.5, true),
        ("usual", Appearance::Dark, 1.0, true),
        ("off", Appearance::Dark, 1.0, false),
    ] {
        let mut settings = settings_of(appearance, text, uploads);

        if look == "usual" {
            settings.pictures.afterwards = Afterwards::Upload;
        }

        for (name, size) in [("upload", SCREEN), ("upload-small", SMALL)] {
            let mut stage = Stage::of((look, &settings, size), false, &renderer);

            stage.strokes((200.0, 120.0), (900.0, 520.0), true);
            stage.takes(name);

            if size == SCREEN {
                stage.clicks(PointerButton::Right, (500.0, 300.0));
                stage.takes("upload-menu");
            }
        }

        for (name, width, height) in [
            ("upload-editor", 1100, 700),
            ("upload-editor-narrow", 560, 640),
        ] {
            let measure = Offscreen::<Editor>::measure_of(&renderer, &settings);
            let mut editor = Editor::of(picture.clone(), &settings.pictures);

            editor.settled(&settings, &mut Desk::default());

            let mut window = Offscreen::of(editor, &settings, measure);

            window.is_sized(width, height);

            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(20));
                window.hears_what_is_posted();
            }

            window.says(EditorMessage::Pick(Tool::Arrow));

            let path = Path::new(INTO).join(format!("{look}-{name}.png"));

            write_a_png(
                &window.pictured(&renderer).unwrap(),
                File::create(path).unwrap(),
            )
            .unwrap();
        }
    }

    fs::remove_file(picture).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn a_color_that_is_picked_and_shown_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let captured = captured();
    let behind = captured.opened_picture();
    let orange_past_srgb = Colour::seen([255, 107, 0], Some([1.06, 0.42, -0.2]));
    let lilac = Colour::plain([0xc4, 0xa7, 0xe7]);

    let lately = [
        lilac,
        orange_past_srgb,
        Colour::plain([0x1f, 0x4e, 0x79]),
        Colour::plain([0xe0, 0xb8, 0x72]),
        Colour::plain([0x2f, 0x7a, 0x34]),
        Colour::plain([0xf5, 0xf5, 0xf5]),
    ];
    let mut with_a_hidden_one = behind.copied();

    for y in OVER.origin.y..OVER.bottom() {
        let from = ((y * SCREEN.width + OVER.origin.x) * 4) as usize;
        let to = ((y * SCREEN.width + OVER.right().min(SCREEN.width)) * 4) as usize;

        with_a_hidden_one.bytes[from..to].fill(0);
    }

    fs::create_dir_all(INTO).unwrap();

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size *= text;

        let save = |name: &str, pixels: &Pixels| {
            let path = Path::new(INTO).join(format!("{look}-{name}.png"));

            write_a_png(pixels, File::create(path).unwrap()).unwrap();
        };

        for (name, picture, hidden) in [
            ("picking", behind.clone(), Hidden::default()),
            (
                "picking-hidden",
                with_a_hidden_one.clone().into(),
                Hidden::one("DP-1", "Savings Bank", OVER),
            ),
        ] {
            let covers = Arc::new(Covers {
                screens: captured.screens.clone(),
                pictures: vec![picture],
                light: Vec::new(),
                hidden,
            });
            let (says, _said) = channel();
            let aiming = Aiming::new(ColourSample::Five, Some(ColourFormat::Oklch));

            let cover = Cover::over(
                (0, covers),
                Arc::new(Mutex::new(aiming)),
                says,
                cover::Others::default(),
            );
            let measure = Offscreen::<Cover>::measure_of(&renderer, &settings);

            let mut cover = Offscreen::of(cover, &settings, measure);

            cover.is_sized(SCREEN.width as u32, SCREEN.height as u32);
            cover.says(cover::Message::Stroke(Stroke::Over {
                across: 0.5,
                down: 0.45,
            }));
            cover.waits(Duration::from_secs(1));
            save(name, &cover.pictured(&renderer).unwrap());

            cover.says(cover::Message::Move(4, 2));
            cover.waits(Duration::from_secs(1));
            save(
                &format!("{name}-by-keys"),
                &cover.pictured(&renderer).unwrap(),
            );
        }

        for (name, colour, at, is_unfolded) in [
            ("picked", lilac, (0.4, 0.3), false),
            ("picked-unfolded", lilac, (0.4, 0.15), true),
            ("picked-past-srgb", orange_past_srgb, (0.9, 0.3), false),
            (
                "picked-past-srgb-unfolded",
                orange_past_srgb,
                (0.9, 0.85),
                true,
            ),
        ] {
            let measure = Offscreen::<Picked>::measure_of(&renderer, &settings);
            let picked = Picked::of(colour, ColourFormat::Hex, lately.to_vec())
                .in_text_of(&settings)
                .at(at);

            let mut window = Offscreen::of(picked, &settings, measure);

            window.is_sized(SCREEN.width as u32, SCREEN.height as u32);

            if is_unfolded {
                let _ = window.pictured(&renderer).unwrap();

                window.says(picked::Message::Unfold);
            }

            window.waits(Duration::from_secs(1));

            let drawn = window.pictured(&renderer).unwrap();

            save(
                name,
                &crate::pointer::laid_over(&behind.copied(), &drawn, Point::default()),
            );
        }
    }
}

#[test]
fn shot_taker_passes_the_window_check() {
    let settings = Settings::default();
    let (says, _said) = channel();
    let captured = Arc::new(captured());

    let taker = Taker::over(
        (0, captured),
        Arc::new(Mutex::new(Selection::new(&settings.pictures))),
        &settings.pictures,
        says,
        Others::default(),
    );
    let mut cover = Offscreen::of(taker, &settings, Measure::like(1.0, 8.0, 17.0));

    cover.is_sized(SCREEN.width as u32, SCREEN.height as u32);
    cover.check().assert_clean();
}

#[test]
fn shot_color_picker_passes_the_window_check() {
    let settings = Settings::default();
    let measure = Measure::like(1.0, 8.0, 17.0);
    let captured = captured();
    let picture = captured.opened_picture();

    let covers = Arc::new(Covers {
        screens: captured.screens.clone(),
        pictures: vec![picture],
        light: Vec::new(),
        hidden: Hidden::default(),
    });
    let (says, _said) = channel();
    let aiming = Aiming::new(ColourSample::Five, Some(ColourFormat::Oklch));

    let cover = Cover::over(
        (0, covers),
        Arc::new(Mutex::new(aiming)),
        says,
        cover::Others::default(),
    );
    let mut cover_window = Offscreen::of(cover, &settings, measure.clone());

    cover_window.is_sized(SCREEN.width as u32, SCREEN.height as u32);
    cover_window.says(cover::Message::Stroke(Stroke::Over {
        across: 0.5,
        down: 0.45,
    }));

    let exceptions = [
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "35% 0.0…",
            reason: "cursor-following magnifying loupe readout is bounded by pixel grid width at 200% text size; full values are spoken and shown in Picked",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "rgb 40, 6…",
            reason: "cursor-following magnifying loupe readout is bounded by pixel grid width at 200% text size; full values are spoken and shown in Picked",
        },
    ];

    cover_window.check_with(&exceptions).assert_clean();

    let lilac = Colour::plain([0xc4, 0xa7, 0xe7]);
    let lately = vec![
        lilac,
        Colour::plain([0x1f, 0x4e, 0x79]),
        Colour::plain([0xe0, 0xb8, 0x72]),
    ];

    for is_unfolded in [false, true] {
        let picked = Picked::of(lilac, ColourFormat::Hex, lately.clone())
            .in_text_of(&settings)
            .at((0.4, 0.2));
        let mut window = Offscreen::of(picked, &settings, measure.clone());

        window.is_sized(SCREEN.width as u32, SCREEN.height as u32);

        if is_unfolded {
            window.says(picked::Message::Unfold);
        }

        window.check().assert_clean();
    }
}
