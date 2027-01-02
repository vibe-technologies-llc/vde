use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process, slice,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use vde_core::Pixels;
use vde_picture::write_a_png;
use vde_toolkit::{
    Film, Offscreen, OwnAsked, Pick, Wish,
    config::{Arranged, Movement, Settings, SidePart, TitleBars},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::{Icon, Measure, Shape},
};
use vde_words::common;
use vde_work::{Choosing, Orders, Sort, Wanted};

use crate::{
    beside::Siding,
    doing::Deed,
    files::{Arranging, Files, Message},
    places::{Place, Places},
    properties::{Asked, Tab},
    seen::Step,
    words,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/paging");
const A_MOMENT: Duration = Duration::from_millis(5);
const WHAT_GLIDES: [&str; 3] = [ANOTHER_TAB, "b-new-tab", PROPERTIES];
const ANOTHER_TAB: &str = "6-tab";
const PROPERTIES: &str = "c-properties";
const SIZE: (u32, u32) = (760, 560);
const FOLDERS: [(&str, &[&str]); 6] = [
    (
        "Documents",
        &[
            "Letters/",
            "Taxes/",
            "Budget.ods",
            "Notes.txt",
            "Travel plan.pdf",
        ],
    ),
    (
        "Documents/Letters",
        &["Bank.txt", "Landlord.txt", "School.txt"],
    ),
    ("Documents/Taxes", &[]),
    (
        "Downloads",
        &["Installer.iso", "Manual.pdf", "Song.flac", "Wallpaper.png"],
    ),
    ("Pictures", &["Beach.png", "Harbour.png", "Lighthouse.png"]),
    ("Music", &["Evening.flac", "Morning.flac"]),
];

struct Home(PathBuf);

struct Scene {
    name: &'static str,
    arranged: Arranged,
    before: fn(&Home) -> Vec<Message>,
    act: fn(&Home) -> Vec<Message>,
}

impl Home {
    fn made(name: &str) -> Self {
        let home = env::temp_dir().join(format!("vde-paging-{name}-{}", process::id()));

        for (folder, names) in FOLDERS {
            fs::create_dir_all(home.join(folder)).unwrap();

            for name in names {
                let path = home.join(folder).join(name);

                if name.ends_with('/') {
                    fs::create_dir_all(path).unwrap();
                } else {
                    fs::write(path, name.repeat(40)).unwrap();
                }
            }
        }

        Self(home)
    }

    fn at(&self, folder: &str) -> PathBuf {
        self.0.join(folder)
    }

    fn places(&self) -> Places {
        let place = |name: &str, folder: &str, sign| Place {
            key: "",
            path: self.at(folder),
            name: name.to_owned(),
            icon: "folder",
            sign,
        };

        Places {
            own: vec![
                place("Documents", "Documents", Icon::File),
                place("Downloads", "Downloads", Icon::Fetch),
                place("Music", "Music", Icon::Music),
                place("Pictures", "Pictures", Icon::Image),
            ],
            favourites: vec![place("Letters", "Documents/Letters", Icon::Folder)],
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scenes() -> Vec<Scene> {
    let scene = |name, arranged, before, act| Scene {
        name,
        arranged,
        before,
        act,
    };

    vec![
        scene(
            "1-opened",
            Arranged::List,
            |_| Vec::new(),
            |_| vec![Message::Picked(Pick::Open(0))],
        ),
        scene(
            "2-back",
            Arranged::List,
            |home| vec![Message::Go(home.at("Documents/Letters"))],
            |_| vec![Message::Step(Step::Back)],
        ),
        scene(
            "3-forward",
            Arranged::List,
            |home| {
                vec![
                    Message::Go(home.at("Documents/Letters")),
                    Message::Step(Step::Back),
                ]
            },
            |_| vec![Message::Step(Step::Forward)],
        ),
        scene(
            "4-up",
            Arranged::List,
            |home| vec![Message::Go(home.at("Documents/Letters"))],
            |_| vec![Message::Up],
        ),
        scene(
            "5-place",
            Arranged::List,
            |_| Vec::new(),
            |home| vec![Message::Go(home.at("Pictures"))],
        ),
        scene(
            ANOTHER_TAB,
            Arranged::List,
            |home| vec![Message::GoInATab(home.at("Downloads"))],
            |_| vec![Message::NextTab],
        ),
        scene(
            "7-to-icons",
            Arranged::List,
            |_| Vec::new(),
            |_| vec![Message::Arrange(Arranging::As(Arranged::Grid))],
        ),
        scene(
            "8-to-list",
            Arranged::Grid,
            |_| Vec::new(),
            |_| vec![Message::Arrange(Arranging::As(Arranged::List))],
        ),
        scene(
            "9-opened-as-icons",
            Arranged::Grid,
            |_| Vec::new(),
            |_| vec![Message::Picked(Pick::Open(0))],
        ),
        scene(
            "a-empty",
            Arranged::List,
            |_| Vec::new(),
            |home| vec![Message::Go(home.at("Documents/Taxes"))],
        ),
        scene(
            "b-new-tab",
            Arranged::List,
            |_| Vec::new(),
            |home| vec![Message::GoInATab(home.at("Downloads"))],
        ),
        scene(
            PROPERTIES,
            Arranged::List,
            |home| {
                vec![Message::Do(Deed::TellAbout(vec![
                    home.at("Documents/Notes.txt"),
                ]))]
            },
            |_| vec![Message::Do(Deed::Properties(Asked::Show(Tab::Permissions)))],
        ),
    ]
}

fn has_read(window: &Offscreen<Files>) -> bool {
    window.app().seen.values().all(|seen| seen.asked.is_none())
}

fn reads(window: &mut Offscreen<Files>) {
    while !has_read(window) {
        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
    }
}

fn takes(window: &mut Offscreen<Files>, messages: Vec<Message>) {
    for message in messages {
        window.says(message);
        reads(window);
    }
}

fn knows_the_properties(window: &mut Offscreen<Files>) {
    const PATIENCE: usize = 2_000;

    for _ in 0..PATIENCE {
        if window.app().doing.properties.is_some() {
            return;
        }

        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
    }

    panic!("the properties never came");
}

fn knows_the_real_places(window: &mut Offscreen<Files>) {
    const PATIENCE: usize = 2_000;

    for _ in 0..PATIENCE {
        if !window.app().places.own.is_empty() {
            return;
        }

        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
    }

    panic!("the places of this computer were never told");
}

fn opened(files: Files, home: &Home, settings: &Settings, measure: Measure) -> Offscreen<Files> {
    let mut window = Offscreen::of(files, settings, measure);

    window.is_sized(SIZE.0, SIZE.1);
    takes(&mut window, vec![Message::Begun(Orders::default())]);
    knows_the_real_places(&mut window);
    awaits_the_icons(&mut window);
    window.says(Message::Placed(Arc::new(home.places())));
    window
}

fn set(arranged: Arranged) -> Settings {
    let mut settings = Settings::default();

    settings.files.arranged = arranged;
    settings.files.side_parts = vec![SidePart::Places, SidePart::Favourites];
    settings
}

fn awaits_the_icons(window: &mut Offscreen<Files>) {
    const ROUNDS: usize = 60;

    for _ in 0..ROUNDS {
        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
    }
}

fn kept(name: &str, pixels: &Pixels) {
    let path = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(pixels, File::create(path).unwrap()).unwrap();
}

fn below_the_title_bar(shapes: Vec<Shape>) -> Vec<Shape> {
    const TITLE_BAR: f32 = 30.0;

    shapes
        .into_iter()
        .filter(|shape| match shape {
            Shape::Text { y, .. } => *y > TITLE_BAR,
            Shape::Picture { rect, .. } => rect.y > TITLE_BAR,
            _ => false,
        })
        .collect()
}

fn middle_of(window: &Offscreen<Files>, measure: &Measure, sought: &str) -> Option<f32> {
    below_the_title_bar(window.shapes())
        .into_iter()
        .find_map(|shape| match shape {
            Shape::Text { y, text, size, .. } if text == sought => {
                let letters = measure.letters(size);

                Some(y + letters.baseline - letters.capital / 2.0)
            }

            _ => None,
        })
}

#[test]
fn another_folder_place_or_view_is_there_whole_and_in_its_place_from_the_first_picture() {
    let home = Home::made("still");

    for style in [Movement::Depth, Movement::Flow, Movement::Calm] {
        for scene in scenes()
            .into_iter()
            .filter(|scene| !WHAT_GLIDES.contains(&scene.name))
        {
            let mut settings = set(scene.arranged);

            settings.motion.style = style;

            let files = Files::new(home.at("Documents"));
            let measure = Measure::like(1.0, 8.0, 17.0);

            let mut window = opened(files, &home, &settings, measure);

            takes(&mut window, (scene.before)(&home));

            let mut film = Film::of(&settings.motion);

            window.rests(&mut film);

            let (before, _) = window.goes_on(&mut film, Duration::ZERO);

            takes(&mut window, (scene.act)(&home));

            let (first, _) = window.goes_on(&mut film, Duration::ZERO);

            window.rests(&mut film);

            let (last, is_moving) = window.goes_on(&mut film, Duration::ZERO);
            let first = below_the_title_bar(first);

            assert_ne!(first, below_the_title_bar(before), "{}", scene.name);
            assert_eq!(first, below_the_title_bar(last), "{}", scene.name);
            assert!(!is_moving, "{}", scene.name);
        }
    }
}

#[test]
fn another_tab_of_the_window_moves_beside_the_sidebar_which_stands_still() {
    let home = Home::made("tabs");
    let settings = set(Arranged::List);
    let measure = Measure::like(1.0, 8.0, 17.0);

    let mut window = opened(
        Files::new(home.at("Documents")),
        &home,
        &settings,
        measure.clone(),
    );

    takes(&mut window, vec![Message::GoInATab(home.at("Downloads"))]);

    let mut film = Film::of(&settings.motion);

    window.rests(&mut film);

    let of_the_sidebar = |shapes: Vec<Shape>| -> Vec<Shape> {
        below_the_title_bar(shapes)
            .into_iter()
            .filter(|shape| matches!(shape, Shape::Text { x, .. } if *x < 150.0))
            .collect()
    };

    takes(&mut window, vec![Message::NextTab]);

    let (between, is_moving) = window.goes_on(&mut film, Duration::from_millis(96));
    let (last, goes_on) = window.goes_on(&mut film, Duration::from_secs(1));

    assert!(is_moving && !goes_on);
    assert_ne!(
        below_the_title_bar(between.clone()),
        below_the_title_bar(last.clone())
    );
    assert!(!of_the_sidebar(last.clone()).is_empty());
    assert_eq!(of_the_sidebar(between), of_the_sidebar(last));
}

#[test]
fn the_columns_keep_their_heads_while_a_folder_is_read_and_when_it_is_empty() {
    let home = Home::made("heads");
    let settings = set(Arranged::List);
    let measure = Measure::like(1.0, 8.0, 17.0);

    let mut window = opened(
        Files::new(home.at("Documents")),
        &home,
        &settings,
        measure.clone(),
    );
    let of_the_name = |window: &Offscreen<Files>| middle_of(window, &measure, common::name());

    let before = of_the_name(&window);

    takes(&mut window, vec![Message::Go(home.at("Documents/Taxes"))]);

    assert!(before.is_some());
    assert_eq!(of_the_name(&window), before);

    window.says(Message::GoInATab(home.at("Pictures")));

    assert!(!has_read(&window));
    assert_eq!(of_the_name(&window), before);
}

#[test]
fn the_sidebar_begins_in_line_with_the_toolbar_and_the_heads_of_the_list_under_every_title_bar() {
    const HALF_A_ROW: f32 = 17.0;
    const HALF_A_TOOLBAR: f32 = 20.0;

    let home = Home::made("lines");

    for (title_bars, hides_the_places, tall) in [
        (TitleBars::Small, false, 17.0),
        (TitleBars::Usual, false, 17.0),
        (TitleBars::Large, false, 17.0),
        (TitleBars::Small, true, 17.0),
        (TitleBars::Small, false, 26.0),
    ] {
        let mut settings = set(Arranged::List);
        let measure = Measure::like(1.0, (tall / 2.0_f32).round(), tall);

        settings.windows.title_bars = title_bars;

        let (heading, row) = if hides_the_places {
            settings.files.side_parts = vec![SidePart::Favourites, SidePart::Network];
            (words::group_favourites(), "Letters")
        } else {
            (words::group_places(), "Documents")
        };

        let files = Files::new(home.at("Pictures"));
        let window = opened(files, &home, &settings, measure.clone());
        let middle = |sought: &str| middle_of(&window, &measure, sought).unwrap();
        let toolbar = window.lies_at(words::toolbar_folder_above()).unwrap();
        let of_the_toolbar = toolbar.y + toolbar.height / 2.0;

        assert!((middle(heading) - of_the_toolbar).abs() <= 1.0);
        assert!((middle(row) - middle(common::name())).abs() <= 1.0);

        if !hides_the_places {
            let from_above = middle(words::group_favourites()) - middle("Pictures") - HALF_A_ROW;
            let from_the_top = middle(heading) - of_the_toolbar + HALF_A_TOOLBAR;

            assert!(
                (from_above - from_the_top).abs() <= 1.5,
                "{from_above} {from_the_top}"
            );
        }
    }
}

fn lies_in_the_list(window: &Offscreen<Files>, sought: &str) -> (f32, f32) {
    const SIDEBAR: f32 = 240.0;

    below_the_title_bar(window.shapes())
        .into_iter()
        .find_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text == sought && x > SIDEBAR => Some((x, y + 8.0)),
            _ => None,
        })
        .unwrap()
}

fn drags(window: &mut Offscreen<Files>, from: (f32, f32), to: (f32, f32)) -> Vec<PathBuf> {
    const LONG_AFTER_THE_LAST: u32 = 10_000;
    static PRESSED_AT: AtomicU32 = AtomicU32::new(0);

    let (x, y) = window.on_the_surface(from);

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: PRESSED_AT.fetch_add(LONG_AFTER_THE_LAST, Ordering::Relaxed),
    });

    let (x, y) = window.on_the_surface(to);

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });
    window
        .wishes()
        .into_iter()
        .find_map(|wish| match wish {
            Wish::Carry(carried) => Some(carried.paths),
            _ => None,
        })
        .unwrap_or_default()
}

fn chosen(window: &Offscreen<Files>) -> Vec<PathBuf> {
    window.app().shown().listing.chosen_paths()
}

#[test]
fn files_are_dragged_from_their_names_and_tiles_and_a_frame_begins_in_free_room() {
    const IN_THE_NAME_COLUMN: f32 = 440.0;
    const IN_THE_SIZE_COLUMN: f32 = 540.0;
    const BELOW_ALL: f32 = 500.0;

    let home = Home::made("dragged");
    let measure = Measure::like(1.0, 8.0, 17.0);
    let (budget, notes) = (
        home.at("Documents/Budget.ods"),
        home.at("Documents/Notes.txt"),
    );
    let asked = Choosing {
        folder: Some(home.at("Documents")),
        ..Choosing::default()
    };

    for files in [
        Files::new(home.at("Documents")),
        Files::choosing(Choosing {
            wanted: Wanted::Files { several: true },
            ..asked
        }),
    ] {
        let mut window = opened(files, &home, &set(Arranged::List), measure.clone());

        let (_, of_the_budget) = lies_in_the_list(&window, "Budget.ods");
        let (_, of_the_notes) = lies_in_the_list(&window, "Notes.txt");

        let taken = drags(
            &mut window,
            (IN_THE_NAME_COLUMN, of_the_notes),
            (IN_THE_NAME_COLUMN + 6.0, of_the_notes),
        );

        assert_eq!(taken, slice::from_ref(&notes));
        assert_eq!(chosen(&window), slice::from_ref(&notes));

        let taken = drags(
            &mut window,
            (IN_THE_SIZE_COLUMN, of_the_budget),
            (IN_THE_SIZE_COLUMN, of_the_notes),
        );

        assert!(taken.is_empty());
        assert_eq!(chosen(&window), [budget.clone(), notes.clone()]);

        let taken = drags(
            &mut window,
            (IN_THE_SIZE_COLUMN, of_the_budget),
            (IN_THE_SIZE_COLUMN + 6.0, of_the_budget),
        );

        assert_eq!(taken, [budget.clone(), notes.clone()]);

        let taken = drags(
            &mut window,
            (IN_THE_NAME_COLUMN, BELOW_ALL),
            (IN_THE_NAME_COLUMN, of_the_notes),
        );

        assert!(taken.is_empty());
        assert!(chosen(&window).contains(&notes));
        assert!(!chosen(&window).contains(&budget));
    }

    let files = Files::new(home.at("Documents"));
    let mut window = opened(files, &home, &set(Arranged::Grid), measure);

    let (x, y) = lies_in_the_list(&window, "Notes.txt");

    assert_eq!(
        drags(&mut window, (x, y), (x + 6.0, y)),
        slice::from_ref(&notes)
    );
    assert_eq!(
        drags(&mut window, (x + 20.0, y - 40.0), (x + 20.0, y - 46.0)),
        slice::from_ref(&notes)
    );
    assert!(drags(&mut window, (x, BELOW_ALL), (x + 20.0, y)).is_empty());
    assert!(chosen(&window).contains(&notes));
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_change_of_what_is_shown_is_filmed() {
    const MOMENTS: [u64; 9] = [0, 8, 24, 40, 64, 96, 128, 160, 240];

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("film");
    let moments = MOMENTS.map(Duration::from_millis);

    for scene in scenes() {
        let settings = set(scene.arranged);
        let measure = Offscreen::<Files>::measure_of(&renderer, &settings);
        let files = Files::new(home.at("Documents"));

        let mut window = opened(files, &home, &settings, measure);

        takes(&mut window, (scene.before)(&home));
        awaits_the_icons(&mut window);

        if scene.name == PROPERTIES {
            knows_the_properties(&mut window);
        }

        let mut film = Film::of(&settings.motion);

        window.rests(&mut film);
        takes(&mut window, (scene.act)(&home));

        let pixels = window.filmed(&renderer, &mut film, &moments, 3).unwrap();

        kept(scene.name, &pixels);
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_top_of_the_sidebar_is_drawn_under_every_title_bar() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("top");
    let asked = || Choosing {
        title: "Open a picture".to_owned(),
        folder: Some(home.at("Documents")),
        sorts: vec![Sort {
            name: "All files".to_owned(),
            rules: Vec::new(),
        }],
        ..Choosing::default()
    };

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        for (bar, title_bars) in [
            ("small", TitleBars::Small),
            ("usual", TitleBars::Usual),
            ("large", TitleBars::Large),
        ] {
            let mut settings = Settings {
                appearance,
                ..set(Arranged::List)
            };

            settings.text.size = text;
            settings.windows.title_bars = title_bars;

            let measure = Offscreen::<Files>::measure_of(&renderer, &settings);
            let draw = |name: &str, files: Files, settings: &Settings| {
                let mut window = opened(files, &home, settings, measure.clone());

                window.pictured(&renderer).unwrap();
                awaits_the_icons(&mut window);
                kept(
                    &format!("top-{look}-{bar}-{name}"),
                    &window.pictured(&renderer).unwrap(),
                );
            };

            draw("window", Files::new(home.at("Documents")), &settings);
            draw("dialog", Files::choosing(asked()), &settings);

            settings.files.side_parts = vec![SidePart::Favourites, SidePart::Network];
            draw(
                "without-places",
                Files::new(home.at("Documents")),
                &settings,
            );
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn two_sides_nothing_found_the_settings_and_the_dialog_to_save_are_drawn() {
    const SMALL: (u32, u32) = (520, 380);
    const VAST: (u32, u32) = (1900, 1100);

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("rest");
    let asked = || Choosing {
        title: "Save the letter".to_owned(),
        folder: Some(home.at("Documents")),
        wanted: Wanted::ANewFile {
            name: "A letter to the harbour office.odt".to_owned(),
        },
        ..Choosing::default()
    };

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..set(Arranged::List)
        };

        settings.text.size = text;

        let measure = Offscreen::<Files>::measure_of(&renderer, &settings);
        let draw = |name: &str, files: Files, (wide, tall): (u32, u32), says: Vec<Message>| {
            let mut window = opened(files, &home, &settings, measure.clone());

            window.is_sized(wide, tall);
            takes(&mut window, says);
            window.pictured(&renderer).unwrap();
            awaits_the_icons(&mut window);
            kept(
                &format!("rest-{look}-{name}"),
                &window.pictured(&renderer).unwrap(),
            );
        };
        let folder = || Files::new(home.at("Documents"));

        draw(
            "two-sides",
            folder(),
            SIZE,
            vec![Message::Side(Siding::Open(home.at("Pictures")))],
        );
        draw(
            "nothing-found",
            folder(),
            SIZE,
            vec![Message::Seek("nowhere".to_owned())],
        );
        draw(
            "settings",
            folder(),
            SIZE,
            vec![Message::Own(OwnAsked::Open)],
        );
        draw(
            "settings-small",
            folder(),
            SMALL,
            vec![Message::Own(OwnAsked::Open)],
        );
        draw("vast", folder(), VAST, Vec::new());
        draw("small", folder(), SMALL, Vec::new());
        draw("save", Files::choosing(asked()), SIZE, Vec::new());
    }
}
