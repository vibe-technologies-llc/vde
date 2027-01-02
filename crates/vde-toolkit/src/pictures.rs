mod album;
mod dialogs;
mod hanging;
mod mixers;
mod months;
mod panes;
mod spins;
mod ticks;
mod touched;
mod trees;

use std::{
    fs::{self, File},
    io::BufWriter,
    path::Path,
    rc::Rc,
    time::Duration,
};

use vde_config::Settings;
use vde_core::Pixels;
use vde_render::Renderer;
use vde_theme::Appearance;
use vde_wayland::{Pointed, PointerButton};
use vde_words::Language;

use crate::{
    app::App,
    desk::Desk,
    element::{Dialog, Element},
    glazing::glazed,
    mirror::is_leftward_now,
    offscreen::Offscreen,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/elements");

#[derive(Clone, Copy)]
pub struct Look {
    pub name: &'static str,
    pub appearance: Appearance,
    pub text: f64,
    pub language: Language,
}

pub const LOOKS: [Look; 4] = [
    Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::English,
    },
    Look {
        name: "light",
        appearance: Appearance::Light,
        text: 1.0,
        language: Language::English,
    },
    Look {
        name: "right-to-left",
        appearance: Appearance::Dark,
        text: 1.0,
        language: Language::Arabic,
    },
    Look {
        name: "large",
        appearance: Appearance::Dark,
        text: 1.5,
        language: Language::English,
    },
];

pub struct Shown {
    pub view: Rc<dyn Fn() -> Element<()>>,
    pub asks: Option<Rc<dyn Fn() -> Dialog<()>>>,
}

pub struct Camera {
    renderer: Renderer,
}

impl App for Shown {
    type Message = ();

    fn title(&self) -> String {
        "Elements".to_owned()
    }

    fn view(&self) -> Element<()> {
        (self.view)()
    }

    fn dialog(&self) -> Option<Dialog<()>> {
        self.asks.as_ref().map(|asks| asks())
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

impl Camera {
    pub fn new() -> Self {
        fs::create_dir_all(INTO).unwrap();

        Self {
            renderer: Renderer::open_to_draw().unwrap(),
        }
    }

    pub fn window(
        &self,
        look: Look,
        size: (u32, u32),
        view: impl Fn() -> Element<()> + 'static,
    ) -> Offscreen<Shown> {
        let shown = Shown {
            view: Rc::new(view),
            asks: None,
        };

        self.window_of(look, size, shown)
    }

    pub fn window_of(&self, look: Look, size: (u32, u32), shown: Shown) -> Offscreen<Shown> {
        self.window_for(look, size, shown)
    }

    fn window_for<A: App>(&self, look: Look, (width, height): (u32, u32), app: A) -> Offscreen<A> {
        let mut settings = Settings {
            appearance: look.appearance,
            language: Some(look.language),
            ..Settings::default()
        };

        settings.text.size = look.text;
        vde_words::settle(settings.language);

        let measure = Offscreen::<A>::measure_of(&self.renderer, &settings);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(width, height);
        window
    }

    pub fn takes(&self, name: &str, look: Look, window: &mut Offscreen<Shown>) {
        window.waits(Duration::from_secs(2));

        let pixels = window.pictured(&self.renderer).unwrap();

        write(&format!("{name}-{}", look.name), &pixels);
    }

    pub fn takes_as_glass(&self, name: &str, look: Look, window: &mut Offscreen<Shown>) {
        const SEEN_THROUGH: f32 = 0.25;

        window.waits(Duration::from_secs(2));

        let shapes = glazed(&window.shapes(), SEEN_THROUGH).shapes;
        let surface = window.surface();

        let pixels = crate::offscreen::drawn(
            &self.renderer,
            (&shapes, &[]),
            &vde_widgets::Tiles::NONE,
            (0.0, 0.0),
            surface,
            1.0,
        )
        .unwrap();

        for (behind, over) in [("white", 255), ("black", 0)] {
            let mut laid = pixels.clone();

            for pixel in laid.bytes.as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>().0 {
                let left = 255 - u16::from(pixel[3]);

                for part in &mut pixel[..3] {
                    *part = (u16::from(*part) + left * over / 255).min(255) as u8;
                }

                pixel[3] = 255;
            }

            write(&format!("{name}-glass-{behind}-{}", look.name), &laid);
        }
    }

    pub fn points(window: &mut Offscreen<Shown>, at: (f32, f32)) {
        let (mut x, y) = window.on_the_surface(at);

        if is_leftward_now() {
            x = f64::from(window.surface().0) - x;
        }

        window.points(Pointed::Moved { x, y });
    }

    pub fn holds(window: &mut Offscreen<Shown>, at: (f32, f32)) {
        Self::points(window, at);
        window.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
    }
}

fn write(name: &str, pixels: &Pixels) {
    let path = Path::new(INTO).join(format!("{name}.png"));
    let file = BufWriter::new(File::create(path).unwrap());

    let mut encoder = png::Encoder::new(
        file,
        pixels.size.width.unsigned_abs(),
        pixels.size.height.unsigned_abs(),
    );

    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);

    let bytes: Vec<u8> = pixels
        .bytes
        .as_chunks::<{ Pixels::BYTES_OF_ONE }>()
        .0
        .iter()
        .flat_map(|[blue, green, red, alpha]| [*red, *green, *blue, *alpha])
        .collect();

    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn room_to_read_dialog_and_heavy_rings() {
    use vde_config::{FocusRing, LetterSpacing, LineSpacing, Text as TextSettings};
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_widgets::{Icon, Pane, Tab, Tabs};

    use crate::{
        element::{Item, Tone},
        offscreen::Offscreen,
    };

    let out = Path::new(INTO);

    fs::create_dir_all(out).unwrap();

    let save = |name: &str, pixels: &Pixels| {
        let path = out.join(format!("{name}.png"));
        let file = BufWriter::new(File::create(path).unwrap());
        let mut encoder = png::Encoder::new(
            file,
            pixels.size.width.unsigned_abs(),
            pixels.size.height.unsigned_abs(),
        );

        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);

        let bytes: Vec<u8> = pixels
            .bytes
            .as_chunks::<{ Pixels::BYTES_OF_ONE }>()
            .0
            .iter()
            .flat_map(|[blue, green, red, alpha]| [*red, *green, *blue, *alpha])
            .collect();

        encoder
            .write_header()
            .unwrap()
            .write_image_data(&bytes)
            .unwrap();
    };

    let renderer = Renderer::open_to_draw().unwrap();

    struct Tabbed {
        tabs: Tabs,
    }

    impl App for Tabbed {
        type Message = ();

        fn title(&self) -> String {
            "Focus rings".to_owned()
        }

        fn tabs(&self) -> Option<&Tabs> {
            Some(&self.tabs)
        }

        fn view(&self) -> Element<()> {
            Element::page(Element::column(vec![
                Element::button("Primary action", ()),
                Element::typing("field", "Sample text", |_| ()),
                Element::Item(Item {
                    icon: Some(Icon::Folder),
                    picture: None,
                    text: "Documents".to_owned(),
                    about: "42 items".to_owned(),
                    tone: Tone::Plain,
                    is_chosen: false,
                    means: Some(()),
                    menu: None,
                }),
            ]))
        }

        fn update(&mut self, (): (), _: &mut Desk<()>) {}
    }

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = TextSettings::LARGEST;
        settings.text.letter_spacing = LetterSpacing::Widest;
        settings.text.line_spacing = LineSpacing::Widest;
        settings.ease.focus_ring = FocusRing::Heavier;

        let shown = Shown {
            view: Rc::new(|| Element::page(Element::prose("Background window.", Tone::Plain))),
            asks: Some(Rc::new(|| Dialog {
                title: "Rename file".to_owned(),
                icon: Icon::File,
                view: Element::column(vec![
                    Element::prose(
                        "Enter a new name for this document. Spaces between letters and lines stay clear at the largest text size.",
                        Tone::Faint,
                    ),
                    Element::typing("name", "Quarterly report.pdf", |_| ()),
                    Element::answers(vec![
                        Element::button("Cancel", ()),
                        Element::main_button("Rename", ()),
                    ]),
                ]),
                wide: 540.0,
                tall: 0.0,
                closed: (),
            })),
        };
        let measure = Offscreen::<Shown>::measure_of(&renderer, &settings);

        let mut dialog_win = Offscreen::of(shown, &settings, measure);

        dialog_win.is_sized(760, 560);
        dialog_win.waits(Duration::from_secs(1));
        dialog_win.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
        dialog_win.waits(Duration::from_secs(1));

        let pixels = dialog_win.pictured(&renderer).unwrap();

        save(&format!("dialog-{look}"), &pixels);

        let mut ring_settings = Settings {
            appearance,
            ..Settings::default()
        };

        ring_settings.ease.focus_ring = FocusRing::Heavier;

        let mut tabs = Tabs::with_one("First tab".to_owned());

        tabs.insert(Tab::of(Pane::new("Second tab".to_owned())), 1);

        let measure = Offscreen::<Tabbed>::measure_of(&renderer, &ring_settings);
        let mut win = Offscreen::of(Tabbed { tabs }, &ring_settings, measure);

        win.is_sized(600, 320);
        win.waits(Duration::from_secs(1));

        for name in ["button", "field", "row", "tab"] {
            win.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
            win.waits(Duration::from_secs(1));

            let pixels = win.pictured(&renderer).unwrap();

            save(&format!("ring-{name}-{look}"), &pixels);
        }
    }
}
