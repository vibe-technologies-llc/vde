use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use vde_core::Pixels;
use vde_picture::write_a_png;
use vde_programs::Mimes;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{
    crop,
    scratch::Scratch,
    viewer::{Message, Viewer},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/view");

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

impl Stage<'_> {
    fn takes(&self, name: &str, picture: PathBuf, size: (u32, u32), said: Vec<Message>) {
        let pixels = self.shows(picture, size, said);
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn shows(&self, picture: PathBuf, size: (u32, u32), said: Vec<Message>) -> Pixels {
        const ROUNDS: usize = 25;

        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<Viewer>::measure_of(self.renderer, &settings);
        let viewer = Viewer::of(picture, settings.clone(), Mimes::load());

        let mut window = Offscreen::of(viewer, &settings, measure);

        window.is_sized(size.0, size.1);

        let wait = |window: &mut Offscreen<Viewer>| {
            for _ in 0..ROUNDS {
                thread::sleep(Duration::from_millis(20));
                window.hears_what_is_posted();
            }
        };

        wait(&mut window);

        for message in said {
            window.says(message);
            wait(&mut window);
        }

        window.pictured(self.renderer).unwrap()
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at() {
    const WINDOW: (u32, u32) = (900, 600);
    const NARROW: (u32, u32) = (480, 420);

    let renderer = Renderer::open_to_draw().unwrap();
    let scratch = Scratch::new("pictures");
    let harbour = scratch.picture("harbour.png", (1200, 800));
    let broken = scratch.at("torn.png");

    scratch.picture("jetty.png", (600, 900));
    fs::write(&broken, b"nothing").unwrap();
    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let look = Look {
            name,
            appearance,
            text,
        };
        let stage = Stage {
            renderer: &renderer,
            look,
        };
        let crops = || vec![Message::Crop(crop::Told::Begins)];

        stage.takes("1-shown", harbour.clone(), WINDOW, Vec::new());
        stage.takes("2-facts", harbour.clone(), WINDOW, vec![Message::Facts]);
        stage.takes("3-cropped", harbour.clone(), WINDOW, crops());
        stage.takes("4-torn", broken.clone(), WINDOW, Vec::new());
        stage.takes("5-narrow", harbour.clone(), NARROW, Vec::new());
        stage.takes("6-narrow-cropped", harbour.clone(), NARROW, crops());
    }
}

#[test]
#[ignore = "needs a GPU"]
fn a_see_through_picture_of_sixteen_bits_is_mixed_in_light_with_the_squares_below() {
    const WINDOW: (u32, u32) = (900, 600);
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
