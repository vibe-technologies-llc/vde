mod providers;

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
    app::{Column, FetchApp, Group, Message, Part, Place},
    fetches::{Download, Event, Found, Hour, NotFound, Speeds, Told},
    kinds::Sort,
    made_up::{app_with, atlas, details, download, failed, found, full, many, says, told, usual},
    prefs::OtherPrograms,
    rpc::SecretFile,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/fetch");
const USUAL: (u32, u32) = (1000, 660);
const NARROW: (u32, u32) = (560, 660);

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
        let (mut app, _) = app_with(told);

        LazyLock::force(&app.kinds);
        desk_has_room(&mut app);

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
        "https://media.coast.example/seagulls",
        "https://media.coast.example/lighthouse/uncut.mp4",
        "magnet:?xt=urn:btih:5b1e&dn=Open+Harbour+Atlas+2027",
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

fn desk_has_room(app: &mut FetchApp) {
    app.room.space = Some(vde_work::Space {
        free: 588_000_000_000,
        whole: 1_000_000_000_000,
    });
}

fn opened(number: u64, has_files: bool) -> Vec<Message> {
    vec![
        Message::SearchTyped(String::new()),
        Message::Picked(Pick::Only(number as usize)),
        Message::TellsDetails,
        Message::Heard(details(number, has_files)),
    ]
}

fn draws_all(stage: &Stage<'_>) {
    let links = links();
    let magnet = "magnet:?xt=urn:btih:00".to_owned();
    let club = "https://members.rowingclub.example/Rowing%20photos%202026.zip".to_owned();

    stage.says("01-list", few(), USUAL, Vec::new());
    stage.says("02-narrow", few(), NARROW, Vec::new());
    stage.says(
        "03-selected",
        few(),
        USUAL,
        vec![Message::Picked(Pick::Only(2))],
    );
    stage.says("04-one", few(), USUAL, opened(1, false));
    stage.says("05-one-narrow", few(), NARROW, opened(1, false));
    stage.says(
        "06-one-pointed",
        few(),
        USUAL,
        [opened(1, false), vec![Message::PointsAt(Some(1))]].concat(),
    );

    for (name, part) in [
        ("07-torrent-files", Part::Files),
        ("08-torrent-peers", Part::Peers),
        ("09-torrent-overview", Part::Overview),
    ] {
        stage.says(
            name,
            few(),
            USUAL,
            [opened(3, true), vec![Message::Turns(part)]].concat(),
        );
    }

    stage.says(
        "10-torrent-narrow",
        few(),
        NARROW,
        [opened(3, true), vec![Message::Turns(Part::Peers)]].concat(),
    );
    stage.says("11-full", told(full()), USUAL, Vec::new());
    stage.says(
        "12-failed",
        few(),
        USUAL,
        vec![
            Message::Goes(Place::Of(Group::Failed)),
            Message::Picked(Pick::Only(1)),
            Message::TellsDetails,
        ],
    );
    stage.says("13-many", many(10_000), USUAL, Vec::new());
    stage.says(
        "14-nothing-found",
        few(),
        USUAL,
        vec![Message::SearchTyped("walrus".to_owned())],
    );
    stage.says(
        "15-sorted-and-folded",
        few(),
        USUAL,
        vec![
            Message::Sorts(Column::Size),
            Message::Folds(Group::Waiting),
            Message::Picked(Pick::Only(4)),
        ],
    );
    stage.says("16-empty", Told::default(), USUAL, Vec::new());

    for (name, size) in [("17-speed", USUAL), ("18-speed-narrow", NARROW)] {
        let mut speed = stage.window(few(), size);

        let limited = &mut speed.app_mut().prefs.limits;

        (limited.down, limited.up, limited.has_schedule) = (400, 5, true);
        limited.week.paints(((0, 8), (4, 17)), Hour::Limited);
        limited.week.paints(((0, 20), (4, 22)), Hour::Paused);
        speed.says(Message::Goes(Place::Speed));
        stage.takes(name, &mut speed);
    }

    let mut menu = stage.window(few(), USUAL);

    right_clicks(&mut menu, (430.0, 211.0));
    stage.takes("19-menu", &mut menu);
    menu.says(Message::OffersLimits);
    stage.takes("20-menu-limits", &mut menu);

    stage.says(
        "21-settings",
        few(),
        USUAL,
        vec![Message::Own(vde_toolkit::OwnAsked::Open)],
    );
    stage.says(
        "22-add-one",
        few(),
        USUAL,
        vec![
            Message::Brings(links[..1].to_vec()),
            says(&links[0], no_files("kestrel-26.12-desktop.iso", 4_700)),
        ],
    );

    let mut several = stage.window(few(), USUAL);

    with_folders(&mut several);
    several.says(Message::Brings(links.clone()));
    several.says(says(
        &links[0],
        no_files("kestrel-26.12-desktop.iso", 4_700),
    ));
    several.says(says(&links[1], no_files("Seagulls.mp3", 5)));
    several.says(says(
        &links[2],
        no_files("Lighthouse documentary.mp4", 12_400),
    ));
    several.says(says(
        &links[3],
        found("Open Harbour Atlas 2027", 38_000, atlas()),
    ));
    several.says(Message::Ticks(3));
    several.says(Message::PicksToAdd(Pick::Within {
        items: vec![1, 2],
        keeps: false,
    }));
    stage.takes("23-add-several", &mut several);

    stage.says(
        "24-add-torrent",
        few(),
        USUAL,
        vec![
            Message::Brings(vec![magnet.clone()]),
            says(&magnet, found("Open Harbour Atlas 2027", 38_000, atlas())),
            Message::Unfolds("Films".into()),
        ],
    );
    stage.says(
        "25-sign-in",
        few(),
        USUAL,
        vec![
            Message::Brings(vec![club.clone()]),
            Message::Heard(Event::Found(
                club,
                Err(NotFound::NeedsSignIn {
                    host: "members.rowingclub.example".to_owned(),
                }),
            )),
            Message::UserTyped("tern.holm".to_owned()),
            Message::PasswordTyped(vde_core::Secret::of("a boat at sea")),
        ],
    );
    stage.says(
        "26-limit-dialog",
        few(),
        USUAL,
        vec![
            Message::Picked(Pick::Only(1)),
            Message::Picked(Pick::UpTo(3)),
            Message::AsksForALimit,
        ],
    );
    draws_a_drag(stage, few());
    draws_other_programs(stage);
}

fn few() -> Told {
    let mut downloads = usual();

    downloads[1] = Download {
        name: "Lighthouse documentary.mp4".to_owned(),
        size: Some(12_000_000_000),
        speed: 50_000_000,
        limits: Speeds { down: 50, up: 0 },
        ..downloads[1].clone()
    };
    downloads.insert(6, failed_one());
    downloads[7] = Download {
        folder: std::sync::Arc::from(Path::new("/home/ines/Music")),
        ..downloads[7].clone()
    };
    downloads[8] = Download {
        folder: std::sync::Arc::from(Path::new("/home/ines/Documents")),
        ..downloads[8].clone()
    };

    let as_long_ago = downloads[10].stand.clone();

    downloads.push(download(12, "Reef sketches.zip", 310_000_000, as_long_ago));
    told(downloads)
}

fn failed_one() -> Download {
    download(
        11,
        "Tide tables north coast.ods",
        2_400_000,
        failed("File not found", "The file is no longer on the server."),
    )
}

fn draws_a_drag(stage: &Stage<'_>, told: Told) {
    let mut dragged = stage.window(told, USUAL);

    let (from, to) = (
        dragged.on_the_surface((430.0, 340.0)),
        dragged.on_the_surface((450.0, 300.0)),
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
    stage.takes("27-dragged", &mut dragged);
}

fn draws_other_programs(stage: &Stage<'_>) {
    const TALL: (u32, u32) = (1000, 1500);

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

fn with_folders(window: &mut Offscreen<FetchApp>) {
    for (sort, folder) in [
        (Sort::Music, "Music"),
        (Sort::Videos, "Videos"),
        (Sort::Archives, "Disk images"),
    ] {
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

#[test]
fn fetch_window_passes_the_window_check() {
    let (app, _) = app_with(told(usual()));
    let mut window = Offscreen::of(
        app,
        &Settings::default(),
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(920, 600);
    window.check().assert_clean();
}
