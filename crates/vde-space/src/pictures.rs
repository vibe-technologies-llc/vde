use std::{
    ffi::OsString,
    fs::{self, File},
    path::{Path, PathBuf},
    time::Instant,
};

use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Offscreen,
    config::Settings,
    render::Renderer,
    theme::{Accent, Appearance},
};
use vde_words::Language;

use crate::{
    app::{Deed, Message, PLACES_LEAF, SpaceApp, UNDO_LASTS},
    count::{Snapshot, Unreadable},
    imagined::{
        GB, empty_home, full_home, half_counted_home, home, many_parts, with_an_empty_folder,
    },
    places::{Counted, Mounted},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/space");

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    accent: Accent,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

impl Stage<'_> {
    fn open(&self, snapshot: Snapshot) -> Offscreen<SpaceApp> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            accent: self.look.accent,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<SpaceApp>::measure_of(self.renderer, &settings);
        let root = snapshot.root_path.clone();
        let app = SpaceApp::imagined(root, PathBuf::from("/home/person"), snapshot);
        let sign = |side| own_icons::drawn(own_icons::SPACE, side, None);

        let mut window = Offscreen::of(app, &settings, measure);

        window.says(Message::Icons(sign(18), sign(128)));
        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<SpaceApp>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn takes_what_is_raised(&self, name: &str, window: &mut Offscreen<SpaceApp>) {
        let pixels = window.pictured_raised(self.renderer).unwrap().unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn points_at(&self, window: &mut Offscreen<SpaceApp>, names: &[&str]) {
        let trail: Vec<OsString> = names.iter().map(OsString::from).collect();
        let app = window.app_mut();

        let at = app
            .rings
            .borrow()
            .middle_of(&app.snapshot.root, &trail)
            .unwrap();

        app.pointer = Some(at);
        app.is_detailed = true;
        window.says(Message::Nothing);
    }

    fn chosen(&self, all: &[&[&str]], snapshot: Snapshot) -> Offscreen<SpaceApp> {
        let mut window = self.open(snapshot);

        window.app_mut().chosen = all
            .iter()
            .map(|names| names.iter().map(OsString::from).collect())
            .collect();
        window.says(Message::Nothing);
        window
    }

    fn takes_all(&self) {
        let unreadable = || Snapshot {
            unreadable: Unreadable {
                count: 3,
                names: ["root-only", "var/private", "backup/locked"]
                    .map(PathBuf::from)
                    .to_vec(),
            },
            ..home()
        };
        let videos: &[&[&str]] = &[&["Videos"]];

        let mut rest = self.chosen(videos, unreadable());

        self.takes("01-rest", &mut rest);
        rest.says(Message::Unreadable(true));
        self.takes("02-not-read", &mut rest);

        let mut pointed = self.open(home());

        self.points_at(&mut pointed, &["Videos", "Harbour film", "Exports"]);
        self.takes("03-pointed-at", &mut pointed);

        let mut several = self.chosen(
            &[
                &["Videos", "Trip north"],
                &["Games", "Nordic"],
                &["Photos", "2025"],
            ],
            home(),
        );

        self.takes("04-several", &mut several);

        let mut inside = self.open(home());

        inside.says(Message::DoesTo(vec!["Videos".into()], Deed::Open));
        self.takes("05-inside", &mut inside);
        inside.says(Message::DoesTo(
            ["Videos", "Harbour film", "Footage"]
                .map(OsString::from)
                .to_vec(),
            Deed::Open,
        ));
        self.takes("06-deep-inside", &mut inside);

        let mut full = self.chosen(
            &[&["Norðurljós – Ljósmyndasafn og kvikmyndir 2019–2026"]],
            full_home(),
        );

        self.takes("07-very-full", &mut full);
        full.says(Message::Does(Deed::Open));
        self.takes("08-long-name", &mut full);

        self.takes("09-scanning", &mut self.open(half_counted_home()));

        let mut gone = self.chosen(&[&["Games"]], home());

        gone.says(Message::Does(Deed::Bin));
        gone.app_mut().chosen.clear();
        runs_out(&mut gone);
        gone.says(Message::Nothing);
        self.takes("10-moved-to-trash", &mut gone);

        let mut all_gone = self.chosen(&[&["Games"], &["Photos"], &["Caches"]], home());

        all_gone.says(Message::Does(Deed::Bin));
        runs_out(&mut all_gone);
        all_gone.says(Message::Nothing);
        self.takes("11-several-moved-to-trash", &mut all_gone);

        self.takes("12-empty", &mut self.open(empty_home()));

        let mut inside_an_empty_one = self.open(with_an_empty_folder());

        inside_an_empty_one.says(Message::DoesTo(vec!["Nothing".into()], Deed::Open));
        self.takes("23-empty-inside", &mut inside_an_empty_one);

        let mut sought = self.open(home());

        sought.says(Message::Seek("harbour".to_owned()));
        self.takes("13-search", &mut sought);
        sought.says(Message::Seek("nowhere".to_owned()));
        self.takes("14-nothing-found", &mut sought);

        let mut narrow = self.chosen(videos, unreadable());

        narrow.is_sized(560, 700);
        self.takes("15-narrow", &mut narrow);
        self.points_at(&mut narrow, &["Videos", "Harbour film", "Exports"]);
        self.takes("16-narrow-pointed-at", &mut narrow);

        let mut narrow_sought = self.open(home());

        narrow_sought.is_sized(560, 700);
        narrow_sought.says(Message::Seek("harbour".to_owned()));
        self.takes("17-narrow-search", &mut narrow_sought);

        narrow_sought.says(Message::Seek("nowhere".to_owned()));
        self.takes("24-narrow-nothing-found", &mut narrow_sought);

        let mut large = self.chosen(videos, unreadable());

        large.is_sized(1600, 960);
        self.takes("18-large", &mut large);

        let mut places = self.open(home());

        places.app_mut().counted = vec![
            counted("/home/person", &[118, 59, 42, 22, 12, 8, 3]),
            counted("/home/person/Projects", &[31, 15, 9, 4]),
            counted("/Scratch", &[22, 9, 7]),
        ];
        places.app_mut().mounted = vec![
            mounted("System", 59, 118),
            mounted("Games", 37, 500),
            mounted("Archive", 1100, 2000),
            mounted("Pocket", 50, 62),
        ];
        places.raises(PLACES_LEAF);
        self.takes("19-places", &mut places);

        for (place, gone) in [0.0, 0.25, 0.5, 0.75, 0.95].into_iter().enumerate() {
            let mut turning = self.open(home());

            turning.app_mut().trail = vec!["Projects".into()];
            turning.app_mut().is_turned_from(Vec::new(), gone);
            turning.says(Message::Nothing);
            self.takes(&format!("20-turning-{place}"), &mut turning);
        }

        let mut menu = self.chosen(&[&["Projects", "harbour-site"]], home());

        let entries = menu.app().menu_of_the_chosen(Message::Does);

        menu.raises_what_opens();
        menu.offers(entries);
        self.takes_what_is_raised("21-menu", &mut menu);
        self.takes("22-many-parts", &mut self.open(many_parts()));
    }
}

fn runs_out(window: &mut Offscreen<SpaceApp>) {
    const LEFT: f32 = 0.64;

    if let Some(undo) = &mut window.app_mut().undo {
        undo.until = Some(Instant::now() + UNDO_LASTS.mul_f32(LEFT));
    }
}

fn counted(root: &str, gigabytes: &[u64]) -> Counted {
    Counted {
        root: PathBuf::from(root),
        bytes: gigabytes.iter().sum::<u64>() * GB,
        parts: gigabytes.iter().map(|part| part * GB).collect(),
    }
}

fn mounted(name: &str, free: u64, whole: u64) -> Mounted {
    Mounted {
        name: name.to_owned(),
        at: Path::new("/mounted").join(name),
        free: free * GB,
        whole: whole * GB,
        is_read_only: false,
    }
}

fn draws(name: &'static str, appearance: Appearance, text: f64, accent: Accent) {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    Stage {
        renderer: &renderer,
        look: Look {
            name,
            appearance,
            text,
            accent,
        },
    }
    .takes_all();
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_dark() {
    draws("dark", Appearance::Dark, 1.0, Accent::Purple);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_light() {
    draws("light", Appearance::Light, 1.0, Accent::Purple);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_with_large_text() {
    draws("text15", Appearance::Dark, 1.5, Accent::Purple);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_in_other_accents() {
    draws("green", Appearance::Dark, 1.0, Accent::Green);
    draws("orange-light", Appearance::Light, 1.0, Accent::Orange);
    draws("grey", Appearance::Dark, 1.0, Accent::Grey);
}

#[test]
fn space_window_passes_the_window_check() {
    let snapshot = home();
    let root = snapshot.root_path.clone();

    let app = SpaceApp::imagined(root, PathBuf::from("/home/person"), snapshot);
    let mut window = Offscreen::of(
        app,
        &Settings::default(),
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    let exceptions = [
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "Vid…",
            reason: "ring-chart wedge label is bounded by arc geometry; full name is in the sidebar list",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "Proje…",
            reason: "ring-chart wedge label is bounded by arc geometry; full name is in the sidebar list",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "Gam…",
            reason: "ring-chart wedge label is bounded by arc geometry; full name is in the sidebar list",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "42 …",
            reason: "ring-chart wedge size is bounded by arc geometry; full size is in the sidebar list",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "vde-…",
            reason: "ring-chart outer wedge label is bounded by arc geometry; full name is shown on focus/hover",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "264 …",
            reason: "ring-chart center summary is bounded by inner circle radius; total is shown in header",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "482 GB…",
            reason: "ring-chart center summary is bounded by inner circle radius; total is shown in header",
        },
        vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "Largest item…",
            reason: "sidebar section heading beside fixed-width ring chart at 200% text size",
        },
    ];

    window.is_sized(960, 640);
    window.check_with(&exceptions).assert_clean();
}
