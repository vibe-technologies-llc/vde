use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_core::Pixels;
use vde_picture::write_a_png;
use vde_programs::Mimes;
use vde_toolkit::{
    self as toolkit, App, Offscreen,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;
use vde_work::Outcome;

use crate::{
    crop,
    scratch::Scratch,
    viewer::{Message, Viewer},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/view");

const WINDOW: (u32, u32) = (960, 732);
const NARROW: (u32, u32) = (470, 620);
const PHOTOS: &str = "VDE_PHOTOS";

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

enum Act {
    Says(Message),
    Points(f32, f32),
    RightClicks(f32, f32),
    Clicks(f32, f32),
    FillsTheScreen,
}

fn clicked(window: &mut Offscreen<Viewer>, button: PointerButton) {
    window.points(Pointed::Pressed { button, at: 0 });
    window.points(Pointed::Released { button });
}

fn pointed(window: &mut Offscreen<Viewer>, at: (f32, f32)) {
    let (x, y) = window.on_the_surface(at);

    window.points(Pointed::Moved { x, y });
}

impl Act {
    fn does(self, window: &mut Offscreen<Viewer>) {
        match self {
            Self::Says(message) => window.says(message),

            Self::Points(x, y) => {
                pointed(window, (x - 1.0, y));
                pointed(window, (x, y));
            }

            Self::FillsTheScreen => window.fills_the_screen(true),

            Self::RightClicks(x, y) => {
                pointed(window, (x, y));
                clicked(window, PointerButton::Right);
            }

            Self::Clicks(x, y) => {
                pointed(window, (x, y));
                clicked(window, PointerButton::Left);
            }
        }
    }
}

impl Stage<'_> {
    fn takes(&self, name: &str, viewer: Viewer, size: (u32, u32), acts: Vec<Act>) {
        let pixels = self.seen(viewer, size, acts);
        let path = Path::new(INTO).join(format!("{name}-{}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;
        settings
    }

    fn of(&self, picture: PathBuf) -> Viewer {
        Viewer::of(picture, self.settings(), Mimes::load())
    }

    fn shows(&self, picture: PathBuf, size: (u32, u32), said: Vec<Message>) -> Pixels {
        self.seen(
            self.of(picture),
            size,
            said.into_iter().map(Act::Says).collect(),
        )
    }

    fn window(&self, viewer: Viewer, size: (u32, u32)) -> Offscreen<Viewer> {
        let settings = self.settings();
        let measure = Offscreen::<Viewer>::measure_of(self.renderer, &settings);

        let mut window = Offscreen::of(viewer, &settings, measure);

        window.is_sized(size.0, size.1);
        window
    }

    fn seen(&self, viewer: Viewer, size: (u32, u32), acts: Vec<Act>) -> Pixels {
        let mut window = self.window(viewer, size);

        settled(&mut window);

        for act in acts {
            act.does(&mut window);
            settled(&mut window);
        }

        window.pictured(self.renderer).unwrap()
    }
}

fn settled(window: &mut Offscreen<Viewer>) {
    const PATIENCE: Duration = Duration::from_secs(20);
    const ROUNDS: usize = 4;

    let begun = Instant::now();
    let mut quiet = 0;

    while quiet < ROUNDS && begun.elapsed() < PATIENCE {
        thread::sleep(Duration::from_millis(25));
        window.hears_what_is_posted();

        let is_quiet = window.app().awaits_nothing();

        quiet = if is_quiet { quiet + 1 } else { 0 };
    }
}

fn photos(scratch: &Scratch) -> PathBuf {
    if let Some(photos) = env::var_os(PHOTOS) {
        return PathBuf::from(photos);
    }

    let folder = scratch.at("");

    for (folder, names) in [
        (
            "Skagen in October",
            &["Bay.jpg", "Lighthouse.jpg", "Yellow house.jpg", "Dunes.jpg"][..],
        ),
        (
            "Everything from the summer, sorted for the exhibition",
            &["IMG_20261231_184233_HDR_PORTRAIT_EDITED_FINAL_v2_export_for_print.jpg"],
        ),
        ("broken/Skagen in October", &["Harbour.jpg"]),
        ("Ideas", &[]),
    ] {
        fs::create_dir_all(scratch.at(folder)).unwrap();

        for name in names {
            scratch.picture(&format!("{folder}/{name}"), (1500, 1000));
        }
    }

    fs::write(
        scratch.at("broken/Skagen in October/Harbour (2).jpg"),
        b"nothing",
    )
    .unwrap();
    folder
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_dark() {
    every_state_is_drawn("dark", Appearance::Dark, 1.0);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_light() {
    every_state_is_drawn("light", Appearance::Light, 1.0);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_with_large_text() {
    every_state_is_drawn("large", Appearance::Dark, 1.5);
}

fn every_state_is_drawn(name: &'static str, appearance: Appearance, text: f64) {
    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = Scratch::new("pictures");
    let photos = photos(&scratch);
    let at = |name: &str| photos.join(name);
    let house = at("Skagen in October/Yellow house.jpg");
    let long = at("Everything from the summer, sorted for the exhibition")
        .join("IMG_20261231_184233_HDR_PORTRAIT_EDITED_FINAL_v2_export_for_print.jpg");
    let broken = at("broken/Skagen in October/Harbour (2).jpg");
    let ideas = at("Ideas");

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    let look = Look {
        name,
        appearance,
        text,
    };
    let stage = Stage {
        renderer: &renderer,
        look,
    };
    let says = |message| vec![Act::Says(message)];
    let of = |path: &PathBuf| stage.of(path.clone());

    stage.takes(
        "yellow",
        of(&house),
        WINDOW,
        vec![Act::Points(936.0, 360.0)],
    );
    stage.takes("plain", of(&house), WINDOW, Vec::new());
    stage.takes(
        "right-click",
        of(&house),
        WINDOW,
        vec![Act::RightClicks(360.0, 148.0)],
    );
    stage.takes(
        "folder",
        of(&house),
        WINDOW,
        vec![Act::Says(Message::Leaves), Act::Points(690.0, 520.0)],
    );
    stage.takes(
        "zoom-menu",
        of(&house),
        WINDOW,
        vec![Act::Clicks(925.0, 703.0), Act::Points(840.0, 590.0)],
    );
    stage.takes(
        "zoomed-in",
        of(&house),
        WINDOW,
        says(Message::Look(toolkit::Look::Scaled(0.7))),
    );
    stage.takes("details", of(&house), WINDOW, says(Message::Details));
    stage.takes(
        "crop",
        of(&house),
        WINDOW,
        vec![
            Act::Says(Message::Crop(crop::Told::Begins)),
            Act::Says(Message::Crop(crop::Told::Shape(crop::Shape::ThreeToTwo))),
            Act::Clicks(40.0, 703.0),
        ],
    );
    stage.takes(
        "crop-plain",
        of(&house),
        WINDOW,
        says(Message::Crop(crop::Told::Begins)),
    );
    stage.takes(
        "slideshow",
        of(&house),
        WINDOW,
        vec![Act::Says(Message::ShowOneAfterAnother), Act::FillsTheScreen],
    );
    stage.takes(
        "trashed",
        of(&house),
        WINDOW,
        says(Message::Thrown(house.clone(), Arc::new(Outcome::default()))),
    );
    stage.takes("very-full", of(&long), WINDOW, Vec::new());
    stage.takes(
        "damaged",
        of(&broken),
        WINDOW,
        vec![Act::Points(20.0, 360.0)],
    );
    stage.takes(
        "empty",
        Viewer::of_an_empty(ideas.clone(), stage.settings(), Mimes::load()),
        WINDOW,
        Vec::new(),
    );
    stage.takes("narrow", of(&house), NARROW, Vec::new());
    stage.takes("narrow-folder", of(&house), NARROW, says(Message::Leaves));
    stage.takes(
        "narrow-crop",
        of(&house),
        NARROW,
        says(Message::Crop(crop::Told::Begins)),
    );
}

#[test]
#[ignore = "needs a GPU"]
fn a_photo_is_opened_by_a_click_and_a_second_one_soon_after_does_not_zoom_it() {
    const ON_THE_FIRST: (f32, f32) = (80.0, 120.0);

    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = Scratch::new("clicked");
    let house = photos(&scratch).join("Skagen in October/Yellow house.jpg");
    let stage = Stage {
        renderer: &renderer,
        look: Look {
            name: "dark",
            appearance: Appearance::Dark,
            text: 1.0,
        },
    };

    let mut window = stage.window(stage.of(house), WINDOW);

    settled(&mut window);
    window.says(Message::Leaves);
    settled(&mut window);

    assert_eq!(window.app().title(), "Skagen in October");

    pointed(&mut window, ON_THE_FIRST);
    clicked(&mut window, PointerButton::Left);

    assert_eq!(window.app().title(), "Bay.jpg");

    settled(&mut window);

    let fitted = window.pictured(&renderer).unwrap();

    clicked(&mut window, PointerButton::Left);

    assert!(window.pictured(&renderer).unwrap() == fitted);
}

#[test]
#[ignore = "needs a GPU"]
fn a_photo_is_filmed_on_its_way_out_of_its_folder_and_back() {
    const MOMENTS: [u64; 6] = [0, 50, 100, 150, 200, 260];

    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = Scratch::new("flight");
    let house = photos(&scratch).join("Skagen in October/Yellow house.jpg");
    let stage = Stage {
        renderer: &renderer,
        look: Look {
            name: "dark",
            appearance: Appearance::Dark,
            text: 1.0,
        },
    };

    let mut window = stage.window(stage.of(house), WINDOW);

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));
    settled(&mut window);
    window.says(Message::Leaves);
    settled(&mut window);
    window.moves();

    for (name, message) in [
        ("in", Message::Look(toolkit::Look::Fitted)),
        ("out", Message::Leaves),
    ] {
        window.says(message);

        for moment in MOMENTS {
            window.waits(Duration::from_millis(moment));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("flight-{name}-{moment}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }

        window.waits(Duration::from_secs(1));
    }
}

#[test]
#[ignore = "needs a GPU"]
fn a_see_through_picture_of_sixteen_bits_is_mixed_in_light_with_the_squares_below() {
    const GREY: u16 = 40_001;
    const IN_THE_MIDDLE: i32 = 60;
    const GAMMA: f64 = 2.2;

    vde_words::settle(Some(Language::English));

    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = Scratch::new("squares");
    let stage = Stage {
        renderer: &renderer,
        look: Look {
            name: "light",
            appearance: Appearance::Light,
            text: 1.0,
        },
    };

    let [ground, mixed, opaque] = [("a.png", 0), ("b.png", 0x8000), ("c.png", 0xffff)]
        .map(|(name, alpha)| scratch.clear_deep_picture(name, (400, 300), |_| [GREY, alpha]))
        .map(|path| stage.shows(path, WINDOW, Vec::new()));
    let green = |pixels: &Pixels, x: i32, y: i32| {
        f64::from(pixels.bytes[((y * pixels.size.width + x) * 4 + 1) as usize])
    };
    let light = |shade: f64| (shade / 255.0).powf(GAMMA);

    let middle = (ground.size.width / 2, ground.size.height / 2);
    let places = (0..IN_THE_MIDDLE)
        .flat_map(|down| (0..IN_THE_MIDDLE).map(move |across| (across, down)))
        .map(|(across, down)| (middle.0 + across, middle.1 + down));
    let mut shades = HashSet::new();

    for (x, y) in places {
        let below = green(&ground, x, y);
        let wanted = f64::midpoint(light(below), light(f64::from(GREY) / 257.0));

        shades.insert(below.to_bits());

        assert!((green(&opaque, x, y) - f64::from(GREY) / 257.0).abs() <= 1.0);
        assert!(
            (green(&mixed, x, y) - wanted.powf(1.0 / GAMMA) * 255.0).abs() <= 1.5,
            "{below}: {} {wanted}",
            green(&mixed, x, y)
        );
    }

    assert_eq!(shades.len(), 2);
}

#[test]
fn viewer_window_passes_the_window_check() {
    let dir = std::env::temp_dir().join(format!("vde-view-window-check-{}", std::process::id()));
    let album = dir.join("Harbour");
    let path = album.join("sample.png");

    fs::create_dir_all(&album).unwrap();

    let pixels = Pixels {
        size: vde_core::Size {
            width: 32,
            height: 32,
        },
        bytes: vec![120; 32 * 32 * 4],
    };

    write_a_png(&pixels, File::create(&path).unwrap()).unwrap();

    let settings = Settings::default();
    let viewer = Viewer::of(path, settings.clone(), Mimes::load());

    let mut window = Offscreen::of(
        viewer,
        &settings,
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(900, 600);
    window.check().assert_clean();

    let _ = fs::remove_dir_all(&dir);
}
