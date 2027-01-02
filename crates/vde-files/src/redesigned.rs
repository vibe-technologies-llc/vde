use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    path::{Path, PathBuf},
    process,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime},
};

use jiff::ZonedDateTime;
use vde_core::{Pixels, Size};
use vde_picture::write_a_png;
use vde_shares::{Joined, ShareKind};
use vde_status::{Drive, Make};
use vde_toolkit::{
    Desk, Film, Offscreen, OwnAsked, Pick,
    config::{Arranged, Settings},
    render::Renderer,
    theme::Appearance,
    wayland::Pointed,
    widgets::Icon,
};
use vde_work::{
    Choosing, Clash, Fault, Format, Going, How, Orders, Outcome, Space, Told, Trouble, Wanted, Way,
    Why, Work,
};

use crate::{
    behind::Line,
    beside::Siding,
    doing::{Deed, Running},
    files::{Arranging, Files, Message},
    places::{Place, Places},
    plugged::THIS_COMPUTER,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");
const A_MOMENT: Duration = Duration::from_millis(5);
const USUAL: (u32, u32) = (1100, 720);
const NARROW: (u32, u32) = (560, 700);
const DAY: u64 = 86_400;
const FILES: [(&str, u64, (u64, u64)); 16] = [
    ("Posters/Poster final.png", 8_400_000, (0, 14 * 60 + 20)),
    ("Posters/Poster draft 2.png", 7_900_000, (1, 18 * 60 + 41)),
    ("Posters/Poster.kra", 61_000_000, (0, 14 * 60 + 18)),
    ("Band applications/", 31, (0, 11 * 60 + 2)),
    ("Photos 2026/", 214, (5, 600)),
    ("Posters/", 0, (0, 14 * 60 + 20)),
    ("Volunteers/", 6, (12, 600)),
    ("Budget 2027.ods", 94_000, (0, 9 * 60 + 36)),
    ("Festival jingle.flac", 22_000_000, (14, 600)),
    ("Festival trailer.mp4", 1_200_000_000, (4, 600)),
    ("Flyer fonts.zip", 3_100_000, (22, 600)),
    ("Opening speech.odt", 28_000, (1, 21 * 60 + 7)),
    ("Programme draft 4.odt", 212_000, (0, 13 * 60 + 55)),
    ("Site map.pdf", 2_600_000, (16, 600)),
    ("Stage plan.svg", 340_000, (16, 600)),
    ("To do.txt", 2_000, (0, 14 * 60 + 31)),
];
const PHOTOS: [(f32, u64); 18] = [
    (1.78, 3),
    (0.67, 3),
    (1.5, 3),
    (1.5, 3),
    (0.67, 3),
    (1.78, 3),
    (1.5, 3),
    (1.5, 2),
    (1.5, 2),
    (0.67, 2),
    (1.5, 2),
    (1.33, 2),
    (1.78, 2),
    (1.5, 2),
    (1.0, 1),
    (1.5, 1),
    (0.75, 1),
    (1.5, 1),
];

struct Home(PathBuf);

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    size: (u32, u32),
}

const LOOKS: [Look; 4] = [
    Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
        size: USUAL,
    },
    Look {
        name: "light",
        appearance: Appearance::Light,
        text: 1.0,
        size: USUAL,
    },
    Look {
        name: "large",
        appearance: Appearance::Dark,
        text: 1.5,
        size: USUAL,
    },
    Look {
        name: "narrow",
        appearance: Appearance::Dark,
        text: 1.0,
        size: NARROW,
    },
];

impl Home {
    fn made(name: &str) -> Self {
        let home = Self(env::temp_dir().join(format!("vde-a-{name}-{}", process::id())));

        let festival = home.festival();

        fs::create_dir_all(festival.join("Posters")).unwrap();

        for (name, size, (days, minute)) in FILES {
            let path = festival.join(name);

            if name.ends_with('/') {
                fs::create_dir_all(&path).unwrap();

                for at in 0..size {
                    fs::write(path.join(format!("Answer {at}.txt")), "yes").unwrap();
                }
            } else {
                File::create(&path).unwrap().set_len(size).unwrap();
            }

            File::open(path)
                .unwrap()
                .set_modified(at_the_minute(days, minute))
                .unwrap();
        }

        fs::create_dir_all(home.photos()).unwrap();
        fs::create_dir_all(home.0.join("Empty")).unwrap();

        for (at, (shape, days)) in PHOTOS.into_iter().enumerate() {
            let file = File::create(home.photos().join(format!("IMG_{at:02}.png"))).unwrap();
            let ago = Duration::from_secs(days * DAY + 60 * (PHOTOS.len() - at) as u64);

            write_a_png(&picture(at, shape), &file).unwrap();
            file.set_modified(SystemTime::now() - ago).unwrap();
        }

        home
    }

    fn festival(&self) -> PathBuf {
        self.0.join("Documents/Harbour festival")
    }

    fn photos(&self) -> PathBuf {
        self.0.join("Pictures/Skagen")
    }

    fn places(&self) -> Places {
        let place = |name: &str, folder: PathBuf, sign| Place {
            key: "",
            path: folder,
            name: name.to_owned(),
            icon: "folder",
            sign,
        };
        let below = |name: &str| self.0.join(name);

        Places {
            own: vec![
                place("Home", self.0.clone(), Icon::House),
                place("Desktop", below("Desktop"), Icon::Screen),
                place("Documents", below("Documents"), Icon::Page),
                place("Downloads", below("Downloads"), Icon::Fetch),
                place("Music", below("Music"), Icon::Music),
                place("Pictures", below("Pictures"), Icon::Image),
                place("Videos", below("Videos"), Icon::Strip),
                place("Trash", below("Trash"), Icon::Trash),
            ],
            favourites: vec![place("Harbour festival", self.festival(), Icon::Folder)],
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn at_the_minute(days: u64, minute: u64) -> SystemTime {
    let midnight = ZonedDateTime::now().start_of_day().unwrap();

    let seconds = midnight.timestamp().as_second() as u64;

    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds - days * DAY + minute * 60)
}

fn picture(at: usize, shape: f32) -> Pixels {
    const TALL: i32 = 360;

    let wide = (TALL as f32 * shape) as i32;
    let bytes = (0..wide * TALL)
        .flat_map(|pixel| {
            let (x, y) = (pixel % wide, pixel / wide);
            let sea = y > TALL * 3 / 5;
            let down = (y * 120 / TALL) as u8;
            let hue = (at * 37 % 120) as u8;

            if sea {
                [150 - down / 2, 90 + (x % 23) as u8 / 2, 40 + hue / 2, 255]
            } else {
                [210 - down, 150 + hue / 4 - down / 3, 90 + hue, 255]
            }
        })
        .collect();

    Pixels {
        size: Size {
            width: wide,
            height: TALL,
        },
        bytes,
    }
}

fn settings_of(look: &Look, arranged: Arranged) -> Settings {
    let mut settings = Settings {
        appearance: look.appearance,
        ..Settings::default()
    };

    settings.files.arranged = arranged;
    settings.text.size = look.text;
    settings
}

fn rests(window: &mut Offscreen<Files>, rounds: usize) {
    for _ in 0..rounds {
        thread::sleep(A_MOMENT);
        window.hears_what_is_posted();
    }
}

fn opened(
    renderer: &Renderer,
    (files, home): (Files, &Home),
    settings: &Settings,
    (width, height): (u32, u32),
) -> Offscreen<Files> {
    let measure = Offscreen::<Files>::measure_of(renderer, settings);
    let mut window = Offscreen::of(files, settings, measure);

    window.is_sized(width, height);
    window.says(Message::Begun(Orders::default()));
    rests(&mut window, 60);
    window.says(Message::Placed(Arc::new(home.places())));
    beside_this_computer(window.app_mut());
    window
}

fn beside_this_computer(files: &mut Files) {
    const GB: u64 = 1_000_000_000;
    const AT: [&str; 2] = ["/made-up/Skagerrak", "/made-up/Nordsjö"];

    let space = |free: u64, whole: u64| Space {
        free: free * GB,
        whole: whole * GB,
    };
    let drive = |at: &str, name: &str, make| {
        let mut drive = Drive::stick(name, GB);

        drive.name = name.to_owned();
        drive.at = Some(at.into());
        drive.make = make;
        drive
    };

    files.plugged.drives = vec![
        drive(AT[0], "Skagerrak", Make::Stick),
        drive(AT[1], "Nordsjö", Make::BuiltIn),
    ];
    files.plugged.spaces = [
        (THIS_COMPUTER, space(187, 467)),
        (AT[0], space(1_200, 1_935)),
        (AT[1], space(92, 3_067)),
    ]
    .map(|(at, space)| (PathBuf::from(at), space))
    .into();
    files.shares.around.clear();
    files.shares.windows.clear();
    files.shares.joined = vec![Joined::Share {
        kind: ShareKind::Smb,
        host: "lighthouse".to_owned(),
        share: "Photos".to_owned(),
        at: PathBuf::from("/made-up/Photos"),
    }];
}

fn kept(renderer: &Renderer, window: &mut Offscreen<Files>, called: &str) {
    for _ in 0..25 {
        rests(window, 4);
        beside_this_computer(window.app_mut());
        window.pictured(renderer).unwrap();
    }

    let pixels = window.pictured(renderer).unwrap();
    let path = Path::new(INTO).join(format!("a-{called}.png"));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

fn told(done: u64, whole: u64, name: &str) -> Told {
    Told {
        done,
        whole,
        name: name.to_owned(),
        gone: Vec::new(),
    }
}

fn goes(number: u64, work: Work, (share, whole): (f64, u64), name: &str) -> Running {
    const STEPS: u32 = 24;
    const EACH: Duration = Duration::from_millis(600);

    let mut running = Running::of(
        number,
        work,
        Some(Arc::new(Going::new(|_| {}))),
        Line::to(Desk::default().post()),
    );
    let mut done = 0.0;

    for step in 1..=STEPS {
        let wave = 1.0 + 0.45 * (f64::from(step) * 0.55).sin();

        done += wave * share * whole as f64 / f64::from(STEPS) * 0.9;
        running.began = Instant::now().checked_sub(EACH * step).unwrap();
        running.goes_on(told(done as u64, whole, name));
    }

    running.began = Instant::now().checked_sub(EACH * (STEPS + 1)).unwrap();
    running.goes_on(told((share * whole as f64) as u64, whole, name));
    running
}

fn several(folder: &Path) -> Vec<PathBuf> {
    ["Band applications", "Photos 2026", "Posters"]
        .map(|name| folder.join(name))
        .to_vec()
}

fn deletes(home: &Home) -> Running {
    goes(
        1,
        Work::Delete(several(&home.festival())),
        (0.62, 8_310),
        "IMG_2041.jpg",
    )
}

fn copies(home: &Home) -> Running {
    goes(
        2,
        Work::Bring {
            paths: several(&home.festival()),
            into: home.photos(),
            way: Way::Copy,
            clash: Clash::KeepBoth,
        },
        (0.35, 6_600_000_000),
        "Lighthouse at night.jpg",
    )
}

fn packs(number: u64, home: &Home) -> Running {
    goes(
        number,
        Work::Pack {
            paths: several(&home.festival()),
            into: home.festival(),
            name: OsString::from("Festival.zip"),
            how: How::of(Format::Zip),
        },
        (0.35, 900_000_000),
        "Poster final.pdf",
    )
}

fn what_failed(home: &Home) -> Message {
    let fault = |name: &str| {
        let path = home.festival().join("Band applications/2019").join(name);

        Trouble {
            told: format!("could not delete {}", path.display()),
            why: Why::Denied,
            at: Some(Fault {
                path,
                reason: "you do not have permission".to_owned(),
            }),
        }
    };

    Message::Do(Deed::IsDone(
        1,
        Arc::new(Outcome {
            failed: vec![fault("Passport.jpg"), fault("Contract.pdf")],
            deleted: 8_308,
            stays: vec![home.festival().join("Band applications")],
            ..Outcome::default()
        }),
    ))
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_state_of_the_window_is_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("states");

    for look in &LOOKS {
        let list = settings_of(look, Arranged::List);
        let icons = settings_of(look, Arranged::Grid);
        let draws = |called: &str, folder: PathBuf, settings: &Settings, acts: Vec<Message>| {
            let files = Files::new(folder);
            let mut window = opened(&renderer, (files, &home), settings, look.size);

            for act in acts {
                window.says(act);
                rests(&mut window, 10);
            }

            kept(&renderer, &mut window, &format!("{called}-{}", look.name));
        };

        draws(
            "list",
            home.festival(),
            &list,
            vec![Message::Unfold("Posters".into())],
        );
        draws(
            "chosen",
            home.festival(),
            &list,
            vec![Message::Picked(Pick::Only(4))],
        );
        draws("icons", home.festival(), &icons, Vec::new());
        draws(
            "photos",
            home.photos(),
            &icons,
            vec![
                Message::Picked(Pick::Only(3)),
                Message::Picked(Pick::UpTo(4)),
            ],
        );
        draws(
            "search",
            home.festival(),
            &list,
            vec![Message::Seek("poster".to_owned())],
        );
        draws(
            "path",
            home.festival(),
            &list,
            vec![
                Message::TypeAPath,
                Message::Typed(format!("{}/P", home.festival().display())),
            ],
        );
        draws(
            "split",
            home.festival(),
            &list,
            vec![Message::Side(Siding::Open(home.0.clone()))],
        );
        draws("empty", home.0.join("Empty"), &list, Vec::new());
        draws(
            "settings",
            home.festival(),
            &list,
            vec![Message::Own(OwnAsked::Open)],
        );
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_state_of_what_is_going_on_is_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("going");

    for look in &LOOKS {
        let list = settings_of(look, Arranged::List);
        let draws = |called: &str, all: Vec<Running>, acts: Vec<Message>| {
            let mut files = Files::new(home.festival());

            files.doing.running = all;

            let mut window = opened(&renderer, (files, &home), &list, look.size);

            for act in acts {
                window.says(act);
            }

            kept(&renderer, &mut window, &format!("{called}-{}", look.name));
        };
        let counting = || {
            let mut running = deletes(&home);

            running.goes_on(told(1_240, 0, "IMG_2041.jpg"));
            running
        };

        draws("deletes", vec![deletes(&home)], Vec::new());
        draws(
            "deletes-page",
            vec![deletes(&home), packs(3, &home)],
            vec![Message::ShowTheWork(Some(1))],
        );
        draws(
            "counts-page",
            vec![counting()],
            vec![Message::ShowTheWork(Some(1))],
        );
        draws(
            "copies-page",
            vec![copies(&home)],
            vec![Message::ShowTheWork(Some(2))],
        );
        draws(
            "several",
            vec![
                deletes(&home),
                copies(&home),
                packs(3, &home),
                packs(4, &home),
                packs(5, &home),
            ],
            Vec::new(),
        );
        draws("failed", vec![deletes(&home)], vec![what_failed(&home)]);
        draws(
            "failed-page",
            vec![deletes(&home)],
            vec![Message::ShowTheWork(Some(1)), what_failed(&home)],
        );
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_dialogs_that_choose_files_are_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("dialogs");
    let asked = |title: &str, folder, wanted| Choosing {
        title: title.to_owned(),
        folder: Some(folder),
        wanted,
        ..Choosing::default()
    };

    for look in &LOOKS {
        let size = (look.size.0.min(960), 640);

        for (called, arranged, asked) in [
            (
                "open",
                Arranged::Grid,
                asked(
                    "Open a picture",
                    home.photos(),
                    Wanted::Files { several: false },
                ),
            ),
            (
                "save",
                Arranged::List,
                asked(
                    "Save as",
                    home.festival(),
                    Wanted::ANewFile {
                        name: "Programme draft 5.pdf".into(),
                    },
                ),
            ),
        ] {
            let files = Files::choosing(asked);
            let settings = settings_of(look, arranged);

            let mut window = opened(&renderer, (files, &home), &settings, size);

            kept(&renderer, &mut window, &format!("{called}-{}", look.name));
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_moves_is_filmed() {
    const MOMENTS: [u64; 9] = [0, 8, 24, 40, 64, 96, 128, 160, 240];

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let home = Home::made("moves");
    let look = &LOOKS[0];
    let moments = MOMENTS.map(Duration::from_millis);

    let films = |called: &str,
                 (folder, arranged): (PathBuf, Arranged),
                 before: &dyn Fn(&mut Offscreen<Files>),
                 act: &dyn Fn(&mut Offscreen<Files>)| {
        let settings = settings_of(look, arranged);
        let files = Files::new(folder);

        let mut window = opened(&renderer, (files, &home), &settings, (760, 480));

        before(&mut window);
        rests(&mut window, 40);

        let mut film = Film::of(&settings.motion);

        window.rests(&mut film);
        act(&mut window);

        let pixels = window.filmed(&renderer, &mut film, &moments, 3).unwrap();
        let path = Path::new(INTO).join(format!("film-{called}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    };
    let list = || (home.festival(), Arranged::List);
    let runs =
        |window: &mut Offscreen<Files>| window.app_mut().doing.running = vec![deletes(&home)];
    let goes_on = Message::Do(Deed::GoesOn(1, told(5_300, 8_310, "IMG_2042.jpg")));

    films("foot-comes", list(), &|_| {}, &|window| {
        runs(window);
        window.says(goes_on.clone());
    });
    films(
        "foot-goes",
        list(),
        &|window| {
            runs(window);
            window.says(goes_on.clone());
        },
        &|window| {
            window.says(Message::Do(Deed::IsDone(1, Arc::new(Outcome::default()))));
        },
    );
    films(
        "page-opens",
        list(),
        &|window| {
            runs(window);
            window.says(goes_on.clone());
        },
        &|window| window.says(Message::ShowTheWork(Some(1))),
    );
    films("unfolds", list(), &|_| {}, &|window| {
        window.says(Message::Unfold("Posters".into()));

        while window.app().shown().just_unfolded().is_none() {
            rests(window, 1);
        }
    });
    films(
        "folds",
        list(),
        &|window| window.says(Message::Unfold("Posters".into())),
        &|window| window.says(Message::Fold("Posters".into())),
    );
    films(
        "to-photos",
        (home.photos(), Arranged::List),
        &|_| {},
        &|window| {
            window.says(Message::Arrange(Arranging::As(Arranged::Grid)));
            rests(window, 10);
        },
    );
    films(
        "photo-pointed",
        (home.photos(), Arranged::Grid),
        &|_| {},
        &|window| {
            let (x, y) = window.on_the_surface((500.0, 200.0));

            window.points(Pointed::Moved { x, y });
        },
    );
}
