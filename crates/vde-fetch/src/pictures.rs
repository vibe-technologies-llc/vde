use std::{
    fs::{self, File},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use vde_picture::write_a_png;
use vde_toolkit::{
    Offscreen, Pick,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};
use vde_words::Language;

use crate::{
    app::{FetchApp, Message, Part, Place},
    fetches::{Event, Found, Hour, NotFound, Speeds, Told},
    kinds::Sort,
    made_up::{app_with, atlas, details, found, full, many, says, told, usual},
    prefs::OtherPrograms,
    rpc::SecretFile,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/fetch");
const USUAL: (u32, u32) = (1020, 600);
const NARROW: (u32, u32) = (498, 600);

struct Stage<'a> {
    renderer: &'a Renderer,
    name: &'static str,
    appearance: Appearance,
    text: f64,
}

impl Stage<'_> {
    fn window(&self, told: Told, (width, height): (u32, u32)) -> Offscreen<FetchApp> {
        let mut settings = Settings {
            appearance: self.appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.text.size = self.text;

        let measure = Offscreen::<FetchApp>::measure_of(self.renderer, &settings);
        let (app, _) = app_with(told);

        LazyLock::force(&app.kinds);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(width, height);
        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<FetchApp>) {
        const PATIENCE: usize = 25;

        for _ in 0..PATIENCE {
            let _ = window.pictured(self.renderer).unwrap();

            std::thread::sleep(Duration::from_millis(12));
            window.hears_what_is_posted();
        }

        window.waits(Duration::from_secs(2));

        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();

        if let Some(raised) = window.pictured_raised(self.renderer).unwrap() {
            let path = Path::new(INTO).join(format!("{}-{name}-raised.png", self.name));

            write_a_png(&raised, File::create(path).unwrap()).unwrap();
        }
    }

    fn says(&self, name: &str, told: Told, size: (u32, u32), all: Vec<Message>) {
        let mut window = self.window(told, size);

        for message in all {
            window.says(message);
        }

        self.takes(name, &mut window);
    }
}

fn links() -> Vec<String> {
    [
        "https://mirror.kestrel.example/26.12/kestrel-26.12-desktop.iso",
        "https://tiles.openharbour.example/2027/harbour-map-tiles.tar.zst",
        "https://media.coast.example/lighthouse/uncut.mp4",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn no_files(name: &str, size: u64) -> Found {
    found(name, size, std::sync::Arc::from([]))
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        draws_all(&Stage {
            renderer: &renderer,
            name,
            appearance,
            text,
        });
    }
}

fn draws_all(stage: &Stage<'_>) {
    let usual = || told(usual());
    let links = links();
    let magnet = "magnet:?xt=urn:btih:00".to_owned();
    let club = "https://members.rowingclub.example/Rowing%20club%20photos%202026.zip".to_owned();

    stage.says("01-list", usual(), USUAL, Vec::new());
    stage.says("02-narrow", usual(), NARROW, Vec::new());
    stage.says(
        "03-selected",
        usual(),
        USUAL,
        vec![
            Message::Picked(Pick::Only(0)),
            Message::Heard(details(1, false)),
        ],
    );
    stage.says(
        "04-servers",
        usual(),
        USUAL,
        vec![
            Message::Picked(Pick::Only(0)),
            Message::Heard(details(1, false)),
            Message::Turns(Part::Servers),
        ],
    );
    stage.says(
        "05-torrent",
        usual(),
        (1020, 640),
        vec![
            Message::Picked(Pick::Only(2)),
            Message::Heard(details(3, true)),
            Message::Turns(Part::Files),
            Message::Unfolds("Films".into()),
        ],
    );
    stage.says(
        "06-add-one",
        usual(),
        USUAL,
        vec![
            Message::Brings(links[..1].to_vec()),
            says(&links[0], no_files("kestrel-26.12-desktop.iso", 4_700)),
        ],
    );
    stage.says(
        "07-add-several",
        usual(),
        USUAL,
        vec![
            Message::Brings(links.clone()),
            says(&links[0], no_files("kestrel-26.12-desktop.iso", 4_700)),
            says(&links[1], no_files("harbour-map-tiles.tar.zst", 2_100)),
            says(
                &links[2],
                no_files("Lighthouse documentary, uncut.mp4", 12_400),
            ),
            Message::Ticks(2),
        ],
    );
    stage.says(
        "08-add-torrent",
        usual(),
        USUAL,
        vec![
            Message::Brings(vec![magnet.clone()]),
            says(&magnet, found("Open Harbour Atlas 2027", 38_000, atlas())),
            Message::Unfolds("Films".into()),
        ],
    );
    stage.says(
        "09-sign-in",
        usual(),
        USUAL,
        vec![
            Message::Brings(vec![club.clone()]),
            Message::Heard(Event::Found(
                club,
                Err(NotFound::NeedsSignIn {
                    host: "members.rowingclub.example".to_owned(),
                }),
            )),
            Message::UserTyped("mira.holm".to_owned()),
            Message::PasswordTyped(vde_core::Secret::of("a boat at sea")),
        ],
    );
    stage.says("10-empty", Told::default(), (760, 470), Vec::new());
    stage.says("11-full", told(full()), USUAL, Vec::new());
    stage.says(
        "12-failed",
        told(full()),
        USUAL,
        vec![Message::Goes(Place::Failed), Message::Picked(Pick::Only(0))],
    );
    stage.says("13-many", many(10_000), USUAL, Vec::new());
    stage.says(
        "14-nothing-found",
        usual(),
        USUAL,
        vec![Message::SearchTyped("walrus".to_owned())],
    );

    let mut limits = stage.window(usual(), USUAL);

    let limited = &mut limits.app_mut().prefs.limits;

    (limited.down, limited.up, limited.has_schedule) = (50, 5, true);
    limited.week.paints(((0, 8), (4, 17)), Hour::Limited);
    limited.week.paints(((0, 20), (4, 22)), Hour::Paused);
    limits.says(Message::Goes(Place::Limits));
    stage.takes("15-limits", &mut limits);

    let mut menu = stage.window(usual(), USUAL);

    let at = menu.on_the_surface((400.0, 180.0));

    menu.points(Pointed::Moved { x: at.0, y: at.1 });

    for pointed in [
        Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        },
        Pointed::Released {
            button: PointerButton::Right,
        },
    ] {
        menu.points(pointed);
    }

    stage.takes("16-menu", &mut menu);

    let mut places = stage.window(usual(), NARROW);

    places.raises(crate::view::PLACES);
    stage.takes("17-places", &mut places);

    let mut dragged = stage.window(usual(), USUAL);

    let (from, to) = (
        dragged.on_the_surface((400.0, 220.0)),
        dragged.on_the_surface((420.0, 150.0)),
    );

    dragged.points(Pointed::Moved {
        x: from.0,
        y: from.1,
    });
    dragged.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    dragged.points(Pointed::Moved { x: to.0, y: to.1 });
    dragged.points(Pointed::Moved {
        x: to.0,
        y: to.1 + 2.0,
    });
    stage.takes("18-dragged", &mut dragged);

    stage.says(
        "19-settings",
        usual(),
        USUAL,
        vec![Message::Own(vde_toolkit::OwnAsked::Open)],
    );
    draws_use(stage);
    draws_other_programs(stage);
}

fn draws_other_programs(stage: &Stage<'_>) {
    const TALL: (u32, u32) = (1020, 1500);

    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let folder = std::env::temp_dir().join(format!("vde-fetch-pictures-{}", std::process::id()));

    for (name, may_add, port) in [
        ("28-programs-off", false, 6800),
        ("29-programs-on", true, 6800),
        (
            "30-programs-port-taken",
            true,
            taken.local_addr().unwrap().port(),
        ),
    ] {
        let mut window = stage.window(told(usual()), TALL);

        let app = window.app_mut();

        app.prefs.other_programs = OtherPrograms { may_add, port };
        app.behind
            .lives_in(SecretFile::at(folder.join("secret")), folder.clone());
        app.behind.knows(&app.prefs);
        app.behind.serves();
        window.says(Message::Own(vde_toolkit::OwnAsked::Open));
        stage.takes(name, &mut window);
    }

    let _ = fs::remove_dir_all(folder);
}

fn limited() -> Told {
    let mut downloads = crate::made_up::usual();

    downloads[0].limits = Speeds { down: 5, up: 0 };
    downloads[2].limits = Speeds { down: 5, up: 1 };
    told(downloads)
}

fn with_folders(window: &mut Offscreen<FetchApp>) {
    for (sort, folder) in [(Sort::Music, "Music"), (Sort::Videos, "Videos")] {
        window
            .app_mut()
            .prefs
            .folders
            .insert(sort, PathBuf::from("/home/ines").join(folder));
    }
}

fn right_clicks(window: &mut Offscreen<FetchApp>, at: (f32, f32)) {
    let at = window.on_the_surface(at);

    window.points(Pointed::Moved { x: at.0, y: at.1 });

    for pointed in [
        Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        },
        Pointed::Released {
            button: PointerButton::Right,
        },
    ] {
        window.points(pointed);
    }
}

fn draws_use(stage: &Stage<'_>) {
    let mut menu = stage.window(limited(), (1020, 700));

    right_clicks(&mut menu, (400.0, 130.0));
    stage.takes("20-menu-limit", &mut menu);

    stage.says(
        "21-pane-limited",
        limited(),
        (1020, 700),
        vec![
            Message::Picked(Pick::Only(0)),
            Message::Heard(details(1, false)),
        ],
    );
    stage.says(
        "22-pane-torrent-limited",
        limited(),
        (1020, 700),
        vec![
            Message::Picked(Pick::Only(2)),
            Message::Heard(details(3, true)),
        ],
    );
    stage.says(
        "23-limit-dialog",
        limited(),
        USUAL,
        vec![
            Message::Picked(Pick::Only(0)),
            Message::Picked(Pick::UpTo(2)),
            Message::AsksForALimit,
        ],
    );

    let mut settings = stage.window(limited(), (1020, 900));

    with_folders(&mut settings);
    settings.says(Message::Own(vde_toolkit::OwnAsked::Open));
    stage.takes("24-settings-folders", &mut settings);

    let mut one = stage.window(limited(), USUAL);
    let song = "https://media.coast.example/seagulls".to_owned();

    with_folders(&mut one);
    one.says(Message::Brings(vec![song.clone()]));
    one.says(says(&song, no_files("Seagulls.mp3", 5)));
    stage.takes("25-add-by-kind", &mut one);

    let mut several = stage.window(limited(), USUAL);
    let all = links();

    with_folders(&mut several);
    several.says(Message::Brings(all.clone()));
    several.says(says(&all[0], no_files("kestrel-26.12-desktop.iso", 4_700)));
    several.says(says(&all[1], no_files("Seagulls.mp3", 5)));
    several.says(says(
        &all[2],
        no_files("Lighthouse documentary, uncut.mp4", 12_400),
    ));
    stage.takes("26-add-several-by-kind", &mut several);

    stage.says(
        "27-not-made",
        limited(),
        USUAL,
        vec![Message::Heard(Event::FolderNotMade {
            folder: PathBuf::from("/mnt/boat/Music"),
            instead: PathBuf::from("/home/ines/Downloads"),
        })],
    );
}
