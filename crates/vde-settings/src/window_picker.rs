use std::{
    collections::HashMap,
    io::{self, Write},
    rc::Rc,
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::Settings;
use vde_core::{Chord, Key, Modifiers, Picture};
use vde_programs::{Dress, Shelf};
use vde_toolkit::{
    App, Command, Desk, Drawn, Element, Heeded, Input, Place, Post, is_leftward_now, own_name,
    wayland::{PointerButton, SeenWindow, windows_seen},
    widgets::{Glider, Icon, Ink, Measure, Moving, Rect, Size, Sketch, Tint, named},
};
use vde_words::common;

use crate::{error::Result, words};

pub const ASKED_BY: &str = "--pick-window";

#[derive(Default)]
pub struct Shared {
    chosen: Mutex<Option<String>>,
    screens: Mutex<Vec<Post<Message>>>,
}

#[derive(Clone, Debug, Default)]
pub struct Named {
    pub name: String,
    pub icon: Option<Picture>,
}

pub struct Picker {
    windows: Vec<SeenWindow>,
    names: HashMap<String, Named>,
    pointed: Option<(f32, f32)>,
    room: (f32, f32),
    shared: Arc<Shared>,
    looks: Option<Dress>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Named(Vec<(String, Named)>),
    Cancel,
    Leave,
}

impl Shared {
    pub fn chosen(&self) -> Option<String> {
        self.chosen.lock().clone()
    }

    fn end(&self) {
        for screen in self.screens.lock().iter() {
            screen.send(Message::Leave);
        }
    }
}

impl Picker {
    pub fn on(
        screen: &str,
        windows: &[SeenWindow],
        shared: Arc<Shared>,
        looks: Option<Dress>,
    ) -> Self {
        Self {
            windows: windows
                .iter()
                .filter(|window| window.screen == screen)
                .cloned()
                .collect(),
            names: HashMap::new(),
            pointed: None,
            room: (0.0, 0.0),
            shared,
            looks,
        }
    }

    fn area_of(window: &SeenWindow, width: f32) -> Rect {
        let area = window.area;
        let (x, wide) = (area.origin.x as f32, area.size.width as f32);

        let x = if is_leftward_now() {
            width - x - wide
        } else {
            x
        };

        Rect::new(x, area.origin.y as f32, wide, area.size.height as f32)
    }

    fn under(&self, (x, y): (f32, f32), width: f32) -> Option<&SeenWindow> {
        self.windows
            .iter()
            .find(|window| Self::area_of(window, width).holds(x, y))
    }
}

pub fn pick() -> Result<()> {
    const PATIENCE: Duration = Duration::from_secs(120);

    let own = own_name();
    let windows: Arc<[SeenWindow]> = windows_seen()
        .map_err(vde_toolkit::Error::from)?
        .into_iter()
        .filter(|window| window.program != own && !window.program.is_empty())
        .collect();
    let settings = Settings::load()?;
    let looks = Dress {
        theme: settings.icons.theme.clone(),
        folders: None,
        is_on_dark: settings.appearance == vde_theme::Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    };
    let shared = Arc::new(Shared::default());
    let of_all = Arc::clone(&shared);
    let waited_for = Arc::clone(&shared);
    let listened_to = Arc::clone(&shared);

    thread::spawn(move || {
        thread::sleep(PATIENCE);
        waited_for.end();
    });
    thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());

        listened_to.end();
    });

    vde_toolkit::run_on_each_named_screen(move |screen| {
        Picker::on(
            &screen.unwrap_or_default(),
            &windows,
            Arc::clone(&of_all),
            Some(looks.clone()),
        )
    })?;

    if let Some(chosen) = shared.chosen() {
        let _ = writeln!(io::stdout(), "{chosen}");
    }

    Ok(())
}

fn names_of(programs: Vec<String>, looks: &Dress) -> Vec<(String, Named)> {
    const SIDE: u32 = 48;

    let installed = vde_programs::all();
    let mut shelf = Shelf::default();

    let icons = shelf.icons(looks);

    programs
        .into_iter()
        .map(|program| {
            let entry = vde_programs::of_a_window(&installed, &program);
            let name = entry.map_or_else(|| program.clone(), |entry| entry.name.clone());
            let icon = entry
                .and_then(|entry| entry.icon.as_deref())
                .and_then(|icon| icons.drawn(icon, SIDE));

            (program, Named { name, icon })
        })
        .collect()
}

fn outline(area: Rect, named_as: &Named, on: &mut Sketch<'_>) {
    const ROUNDED: f32 = 10.0;
    const THICK: f32 = 3.0;
    const FILLED: f32 = 0.1;

    let wear = *on.wear;
    let radius = on.of(ROUNDED);

    on.moving(Moving::Ring {
        who: Glider::Of(named("picked window")),
        rect: area,
        tint: Tint::solid(wear.accent),
        radius,
        width: on.of(THICK),
    });
    on.moving(Moving::Gliding {
        who: Glider::Of(named("picked window fill")),
        along: vde_toolkit::widgets::Along::Across,
        rect: area,
        tint: Tint::solid(wear.accent).faded(FILLED),
        radius,
        is_held: false,
    });

    name_within(area, named_as, on);
}

fn name_within(area: Rect, named_as: &Named, on: &mut Sketch<'_>) {
    const FROM_THE_CORNER: f32 = 10.0;
    const INSIDE: f32 = 8.0;
    const TALL: f32 = 32.0;
    const SIGN: f32 = 20.0;
    const BETWEEN: f32 = 8.0;
    const ROUNDED: f32 = 8.0;

    let wear = *on.wear;
    let (away, inside) = (on.of(FROM_THE_CORNER), on.of(INSIDE));
    let (side, between) = (on.of(SIGN), on.of(BETWEEN));

    let sign = named_as.icon.as_ref().map_or(0.0, |_| side + between);
    let words = on
        .measure
        .width_as(Size::Plain, true, &named_as.name)
        .ceil();

    let card = Rect::new(
        area.x + away,
        area.y + away,
        (sign + words + 2.0 * inside).min((area.width - 2.0 * away).max(0.0)),
        on.of(TALL),
    );
    let within = card.inset(inside).x;
    let mut left = within;

    on.fill(card, wear.raised, on.of(ROUNDED));

    if let Some(icon) = &named_as.icon {
        let at = Rect::new(left, card.y + (card.height - side) / 2.0, side, side);

        on.picture(at, icon);
        left += side + between;
    }

    on.left(
        Rect {
            x: left,
            width: (card.right() - inside - left).max(0.0),
            ..card
        },
        &named_as.name,
        Ink::of(wear.text, wear.raised).bold(),
    );
}

fn hint(text: &str, (x, y): (f32, f32), within: (f32, f32), on: &mut Sketch<'_>) {
    const AWAY: f32 = 18.0;
    const BESIDE: f32 = 12.0;
    const TALL: f32 = 32.0;
    const ROUNDED: f32 = 8.0;

    let wear = *on.wear;
    let (away, beside, tall) = (on.of(AWAY), on.of(BESIDE), on.of(TALL));
    let wide = (on.measure.width_of(text) + 2.0 * beside).ceil();

    let left = if x + away + wide > within.0 {
        x - away - wide
    } else {
        x + away
    };
    let top = if y + away + tall > within.1 {
        y - away - tall
    } else {
        y + away
    };

    let card = Rect::new(left.max(0.0).round(), top.max(0.0).round(), wide, tall);
    let radius = on.of(ROUNDED);

    on.card(card, wear.raised, radius);
    on.middle(card, text, Ink::of(wear.text, wear.raised));
}

impl App for Picker {
    type Message = Message;

    fn title(&self) -> String {
        words::rules_pick().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.shared.screens.lock().push(desk.post());

        let Some(looks) = self.looks.take() else {
            return;
        };
        let programs = self
            .windows
            .iter()
            .map(|window| window.program.clone())
            .collect();
        let post = desk.post();

        thread::spawn(move || post.send(Message::Named(names_of(programs, &looks))));
    }

    fn view(&self) -> Element<Message> {
        let picked = self.pointed.and_then(|pointed| {
            let window = self.under(pointed, self.room.0)?;
            let named_as = self
                .names
                .get(&window.program)
                .cloned()
                .unwrap_or_else(|| Named {
                    name: window.program.clone(),
                    icon: None,
                });

            Some((window.clone(), named_as))
        });
        let pointed = self.pointed;
        let (width, height) = self.room;

        Element::Drawn(Drawn {
            wide: None,
            tall: 1.0,
            draw: Rc::new(move |_, on| {
                let Some((x, y)) = pointed else {
                    return;
                };
                let text = match &picked {
                    Some((window, named_as)) => {
                        outline(Picker::area_of(window, width), named_as, on);
                        words::rules_pick_here(&named_as.name)
                    }

                    None => words::rules_pick_point().to_owned(),
                };

                hint(&text, (x, y), (width, height), on);
            }),
        })
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, common::close(), Message::Cancel)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        window: Rect,
        _: &Measure,
        _: &mut Desk<Message>,
    ) -> Heeded {
        self.room = (window.width, window.height);

        match input {
            Input::Pointed(pointed) => {
                self.pointed = pointed;
                Heeded::Anew
            }

            Input::Pressed(at, button) => {
                if button == PointerButton::Left
                    && let Some(window) = self.under(at, window.width)
                {
                    *self.shared.chosen.lock() = Some(window.identifier.clone());
                }

                self.shared.end();
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Named(names) => self.names.extend(names),
            Message::Cancel => self.shared.end(),
            Message::Leave => desk.close(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        sync::Arc,
    };

    use vde_config::Settings;
    use vde_core::{Key, KeyEvent, Modifiers, Rect};
    use vde_picture::write_a_png;
    use vde_toolkit::{
        Offscreen, Wish,
        render::Renderer,
        wayland::{Pointed, PointerButton, SeenWindow},
        widgets::Measure,
    };
    use vde_words::Language;

    use super::{Named, Picker, Shared};

    fn seen(identifier: &str, program: &str, screen: &str, area: Rect) -> SeenWindow {
        SeenWindow {
            screen: screen.to_owned(),
            area,
            is_active: false,
            program: program.to_owned(),
            identifier: identifier.to_owned(),
        }
    }

    fn windows() -> Vec<SeenWindow> {
        vec![
            seen(
                "above",
                "org.example.terminal",
                "DP-1",
                Rect::new(100, 100, 600, 400),
            ),
            seen("below", "mail", "DP-1", Rect::new(400, 300, 900, 600)),
            seen(
                "elsewhere",
                "steam",
                "HDMI-A-1",
                Rect::new(0, 0, 1920, 1080),
            ),
        ]
    }

    fn overlay(measure: Measure) -> (Offscreen<Picker>, Arc<Shared>) {
        let settings = Settings::default();
        let shared = Arc::new(Shared::default());
        let picker = Picker::on("DP-1", &windows(), Arc::clone(&shared), None);

        let mut overlay = Offscreen::of(picker, &settings, measure);

        overlay.is_sized(1920, 1080);
        (overlay, shared)
    }

    fn moves_to(overlay: &mut Offscreen<Picker>, at: (f32, f32)) {
        let (x, y) = overlay.on_the_surface(at);

        overlay.points(Pointed::Moved { x, y });
    }

    fn clicks(overlay: &mut Offscreen<Picker>, at: (f32, f32), button: PointerButton) {
        moves_to(overlay, (at.0 - 3.0, at.1));
        moves_to(overlay, at);
        overlay.points(Pointed::Pressed { button, at: 0 });
        overlay.hears_what_is_posted();
    }

    fn chosen_by_a_click(at: (f32, f32), button: PointerButton) -> (Option<String>, bool) {
        let (mut overlay, shared) = overlay(Measure::like(1.0, 8.0, 17.0));

        clicks(&mut overlay, at, button);

        let is_closed = overlay
            .wishes()
            .iter()
            .any(|wish| matches!(wish, Wish::Close));

        (shared.chosen(), is_closed)
    }

    #[test]
    fn a_click_takes_the_highest_window_under_the_pointer_and_closes_the_picker() {
        assert_eq!(
            chosen_by_a_click((450.0, 350.0), PointerButton::Left),
            (Some("above".to_owned()), true)
        );
        assert_eq!(
            chosen_by_a_click((1200.0, 800.0), PointerButton::Left),
            (Some("below".to_owned()), true)
        );
    }

    #[test]
    fn a_click_on_nothing_and_a_right_click_choose_nothing_and_close_the_picker() {
        assert_eq!(
            chosen_by_a_click((1800.0, 50.0), PointerButton::Left),
            (None, true)
        );
        assert_eq!(
            chosen_by_a_click((450.0, 350.0), PointerButton::Right),
            (None, true)
        );
    }

    #[test]
    fn escape_chooses_nothing_and_closes_the_picker() {
        let (mut overlay, shared) = overlay(Measure::like(1.0, 8.0, 17.0));

        overlay.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));
        overlay.hears_what_is_posted();

        assert_eq!(shared.chosen(), None);
        assert!(
            overlay
                .wishes()
                .iter()
                .any(|wish| matches!(wish, Wish::Close))
        );
    }

    #[test]
    #[ignore = "draws with a graphics card and is looked at by a person"]
    fn the_picker_is_drawn_over_a_window_and_over_nothing() {
        const PICTURES: &str =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures/rules");

        fs::create_dir_all(PICTURES).unwrap();

        let renderer = Renderer::open(None).unwrap();

        for (look, language) in [
            ("dark", Language::English),
            ("right-to-left", Language::Arabic),
        ] {
            let settings = Settings {
                language: Some(language),
                ..Settings::default()
            };

            vde_words::settle(settings.language);

            let measure = Offscreen::<Picker>::measure_of(&renderer, &settings);
            let (mut overlay, _) = overlay(measure);

            overlay.says(super::Message::Named(vec![(
                "org.example.terminal".to_owned(),
                Named {
                    name: "Terminal".to_owned(),
                    icon: None,
                },
            )]));

            for (state, at) in [
                ("picker", (450.0, 250.0)),
                ("picker-nothing", (1500.0, 120.0)),
            ] {
                let at = if language == Language::Arabic {
                    (1920.0 - at.0, at.1)
                } else {
                    at
                };

                moves_to(&mut overlay, (at.0 - 3.0, at.1));
                moves_to(&mut overlay, at);

                let pixels = overlay.pictured(&renderer).unwrap();
                let path = format!("{PICTURES}/{look}-{state}.png");

                write_a_png(&pixels, File::create(path).unwrap()).unwrap();
            }
        }

        vde_words::settle(Some(Language::English));
    }
}
