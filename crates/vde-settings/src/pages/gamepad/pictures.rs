use std::{
    fs::{self, File},
    path::Path,
    rc::Rc,
};

use vde_config::{GamepadButton, Settings};
use vde_core::Rgb;
use vde_pads::{Kind, PadState, StickPoint};
use vde_picture::write_a_png;
use vde_theme::{Accent, Appearance};
use vde_toolkit::{App, Desk, Element, Offscreen, render::Renderer, widgets::Rect};

use super::draw::{KeptPad, PadLook, draw_pad};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

struct Cards(Vec<(Rect, Rect, PadLook)>);

impl App for Cards {
    type Message = ();

    fn title(&self) -> String {
        "Controllers".to_owned()
    }

    fn view(&self) -> Element<()> {
        let cards = self.0.clone();

        Element::Filling(Rc::new(move |whole, on| {
            on.fill(whole, on.wear.ground, 0.0);

            for (card, place, look) in &cards {
                let [card, place] = [card, place].map(|rect| {
                    Rect::new(
                        whole.x + on.of(rect.x),
                        whole.y + on.of(rect.y),
                        on.of(rect.width),
                        on.of(rect.height),
                    )
                });

                on.fill(card, on.wear.raised, on.of(10.0));
                draw_pad(look, place, &KeptPad::default(), on);
            }
        }))
    }

    fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
}

fn pressed(buttons: &[GamepadButton]) -> PadState {
    PadState {
        buttons: buttons.iter().copied().collect(),
        ..PadState::default()
    }
}

fn look_of(kind: Kind, state: &PadState, is_small: bool) -> PadLook {
    PadLook::from_state(kind, kind.face_labels(), state, None, is_small)
}

fn large_ones() -> Vec<(Rect, Rect, PadLook)> {
    let mut used = pressed(&[GamepadButton::South]);

    used.left_stick.calibrated = StickPoint { x: -0.62, y: -0.48 };
    used.right_trigger.calibrated = 0.6;

    let kinds = [Kind::PlayStation, Kind::Xbox, Kind::Nintendo, Kind::Other];

    [PadState::default(), used]
        .iter()
        .flat_map(|state| kinds.map(|kind| look_of(kind, state, false)))
        .enumerate()
        .map(|(place, look)| {
            let (x, y) = (
                24.0 + (place % 2) as f32 * 806.0,
                20.0 + (place / 2) as f32 * 272.0,
            );

            (
                Rect::new(x, y, 786.0, 252.0),
                Rect::new(x + 14.0, y + 14.0, 758.0, 224.0),
                look,
            )
        })
        .collect()
}

fn small_ones() -> Vec<(Rect, Rect, PadLook)> {
    let mut left = pressed(&[
        GamepadButton::LeftStick,
        GamepadButton::DpadRight,
        GamepadButton::Touchpad,
    ]);
    let mut right = pressed(&[
        GamepadButton::RightStick,
        GamepadButton::RightBumper,
        GamepadButton::Start,
        GamepadButton::Guide,
        GamepadButton::North,
    ]);

    left.right_stick.calibrated = StickPoint { x: 0.9, y: 0.1 };
    left.left_trigger.calibrated = 1.0;
    right.left_trigger.calibrated = 0.25;

    [
        (Kind::PlayStation, pressed(&[GamepadButton::LeftBumper])),
        (Kind::Xbox, pressed(&[GamepadButton::DpadUp])),
        (Kind::PlayStation, left),
        (Kind::Xbox, right.clone()),
        (Kind::Nintendo, PadState::default()),
        (Kind::Nintendo, right),
        (Kind::Other, pressed(&[GamepadButton::Share])),
        (Kind::PlayStation, PadState::default()),
    ]
    .iter()
    .enumerate()
    .map(|(place, (kind, state))| {
        let (x, y) = (
            24.0 + (place % 4) as f32 * 403.0,
            1108.0 + (place / 4) as f32 * 180.0,
        );

        (
            Rect::new(x, y, 383.0, 160.0),
            Rect::new(x + 14.0, y + 14.0, 355.0, 132.0),
            look_of(*kind, state, true),
        )
    })
    .collect()
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn controllers_are_drawn_in_every_state() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, accent) in [
        ("dark", Appearance::Dark, Accent::Purple),
        ("light", Appearance::Light, Accent::Purple),
        (
            "pink",
            Appearance::Dark,
            Accent::Own(Rgb::new(230, 160, 196)),
        ),
    ] {
        let settings = Settings {
            appearance,
            accent,
            ..Settings::default()
        };
        let measure = Offscreen::<Cards>::measure_at(&renderer, &settings, 2.0);
        let cards = Cards(large_ones().into_iter().chain(small_ones()).collect());

        let mut window = Offscreen::of(cards, &settings, measure);

        window.is_sized(1672, 1570);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("controllers-{name}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}
