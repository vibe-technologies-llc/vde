use std::{
    fs::{self, File},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::{Page, Settings};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_pads::{GamepadId, GamepadInfo, StandInControl};
use vde_picture::write_a_png;
use vde_programs::Entry;
use vde_toolkit::{
    Film, Offscreen, Post,
    render::Renderer,
    wayland::{Pointed, PointerButton, RecordedEvent},
    widgets::Measure,
};

use super::{Asked, Door, MacrosPage, Stopper, message};
use crate::{Message, SettingsApp, pages::gamepad::stage::Stage as PadStage, pictures::Drawing};

const LONG: Duration = Duration::from_millis(10);

#[derive(Default)]
struct RecorderWorld {
    active: Option<(u64, Post<Message>)>,
    stopped: Arc<AtomicBool>,
    fail_with: Option<String>,
    start_count: usize,
}

pub struct Stage {
    recorder: Arc<Mutex<RecorderWorld>>,
    pads: PadStage,
}

impl Stage {
    pub fn new() -> Self {
        Self::with_pads(Vec::new())
    }

    pub fn with_pads(pads: Vec<GamepadInfo>) -> Self {
        Self {
            recorder: Arc::new(Mutex::new(RecorderWorld::default())),
            pads: PadStage::with(pads),
        }
    }

    pub fn fail_recording(&self, reason: &str) {
        self.recorder.lock().fail_with = Some(reason.to_owned());
    }

    pub fn send_recorded(&self, event: RecordedEvent) {
        let active = self.recorder.lock().active.clone();

        if let Some((generation, post)) = active {
            let _ = post.send(message(Asked::Recorded(generation, event)));
        }
    }

    pub fn was_stopped(&self) -> bool {
        self.recorder.lock().stopped.load(Ordering::SeqCst)
    }

    pub fn pad_control(&self, id: &GamepadId) -> Option<StandInControl> {
        self.pads.control(id)
    }

    pub fn door(&self) -> Door {
        let recorder = Arc::clone(&self.recorder);
        let pad_door = self.pads.door();

        Door::pretend(
            move |generation, post| {
                let mut world = recorder.lock();

                world.start_count += 1;

                if let Some(reason) = world.fail_with.clone() {
                    return Err(reason);
                }

                let stopped = Arc::new(AtomicBool::new(false));

                world.stopped = Arc::clone(&stopped);
                world.active = Some((generation, post));

                Ok(Stopper::new(move || {
                    stopped.store(true, Ordering::SeqCst);
                }))
            },
            pad_door,
        )
    }
}

pub struct Window {
    pub shown: Offscreen<Drawing>,
}

impl Window {
    pub fn open(door: Door, settings: &Settings) -> Self {
        Self::sized(door, settings, Measure::like(1.0, 8.0, 17.0), (1060, 900))
    }

    pub fn sized(
        door: Door,
        settings: &Settings,
        measure: Measure,
        (wide, tall): (u32, u32),
    ) -> Self {
        let mut app = SettingsApp {
            settings: settings.clone(),
            macros: MacrosPage::through(door),
            ..SettingsApp::default()
        };

        app.macros.follow(&settings.macros);

        let mut shown = Offscreen::of(Drawing(app), settings, measure);

        shown.is_sized(wide, tall);
        shown.says(Message::Turn(Page::Macros));

        Self { shown }
    }

    pub fn with_programs(door: Door, settings: &Settings, programs: Vec<Entry>) -> Self {
        let mut app = SettingsApp {
            settings: settings.clone(),
            macros: MacrosPage::through(door),
            ..SettingsApp::default()
        };

        app.shortcuts.programs = programs;
        app.macros.follow(&settings.macros);

        let mut shown = Offscreen::of(Drawing(app), settings, Measure::like(1.0, 8.0, 17.0));

        shown.is_sized(1060, 900);
        shown.says(Message::Turn(Page::Macros));

        Self { shown }
    }

    pub fn page(&self) -> &MacrosPage {
        &self.shown.app().0.macros
    }

    pub fn settings(&self) -> &Settings {
        &self.shown.app().0.settings
    }

    pub fn reads(&mut self) -> String {
        self.shown.reads_aloud().join("\n")
    }

    pub fn says(&mut self, asked: Asked) {
        self.shown.says(Message::Macros(asked));
    }

    pub fn until(&mut self, what: &str, is_so: impl Fn(&MacrosPage) -> bool) {
        for _ in 0..400 {
            self.shown.hears_what_is_posted();

            if is_so(self.page()) {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("{what} never came to be");
    }

    pub fn types(&mut self, key: Key) {
        self.types_with(key, Modifiers::NONE);
    }

    pub fn types_with(&mut self, key: Key, modifiers: Modifiers) {
        self.shown.types(&KeyEvent::pressed(key, modifiers));
    }

    pub fn points_button(&mut self, button: PointerButton) {
        let (x, y) = self.shown.on_the_surface((500.0, 400.0));

        self.shown.points(Pointed::Moved { x, y });
        self.shown.points(Pointed::Pressed { button, at: 0 });
        self.shown.points(Pointed::Released { button });
    }

    pub fn hover_stop(&mut self) {
        let mut film = Film::of(&self.settings().motion);

        self.shown.rests(&mut film);

        let rect = self.page().stop_rect.get().expect("Stop button rect drawn");
        let (x, y) = self
            .shown
            .on_the_surface((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0));

        self.shown.points(Pointed::Moved { x: x - 20.0, y });
        self.shown.points(Pointed::Moved { x, y });
    }

    pub fn goes_by_keys_to(&mut self, name: &str) {
        const STEPS: usize = 300;
        const LAST: &str = "Sidebar edge";

        let mut way = Modifiers::NONE;

        for _ in 0..STEPS {
            let focused = self.shown.name_of_the_focused();

            if focused.as_deref() == Some(name) {
                return;
            }

            if focused.as_deref() == Some(LAST) {
                way = Modifiers::SHIFT;
            }

            self.shown.types(&KeyEvent::pressed(Key::Tab, way));
        }

        panic!("the keys do not come to {name:?} in {}", self.reads());
    }

    pub fn is_walked_through(&mut self) {
        self.goes_by_keys_to("Search settings");

        let walked = self.shown.walks_by_keys();

        assert!(walked.stops > 8, "{walked:#?}");
        assert_eq!(walked.nameless, Vec::<String>::new());
        assert_eq!(walked.unreached, Vec::<String>::new());
    }

    pub fn save_picture(&mut self, path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        let mut film = Film::of(&self.settings().motion);

        self.shown.rests(&mut film);

        let renderer = Renderer::open_to_draw().unwrap();
        let pixels = self.shown.pictured(&renderer).unwrap();
        let file = File::create(path).unwrap();

        write_a_png(&pixels, file).unwrap();
    }
}
