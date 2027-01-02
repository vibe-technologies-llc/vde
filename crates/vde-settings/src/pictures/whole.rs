use std::{
    collections::{BTreeSet, HashMap},
    env,
    fs::{self, File},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use vde_config::{
    Easing, Hours, InACorner, Motion, Movement, OnDesktop, Page, Power, Rule, Ruled, Settings,
    Strangers, Turns, Typing, When,
};
use vde_connections::network::Asked as AskedOfTheNetwork;
use vde_core::Picture;
use vde_input::{Kind as InputKind, PluggedIn};
use vde_password::{FingerForPolkit, KeyForPolkit, People, SecurityKey, Ways as WaysIn};
use vde_picture::{read, write_a_png};
use vde_programs::{Beginner, Entry, Openers, own_icons};
use vde_status::{
    Account, Around, Bluetooth, BudPart, BudPlace, Buds, Card, Charge, Decided, Enrolled, Finger,
    KeyRack, Link, ListeningMode, Lock, Medium, Nearby, Network, Peer, Permission, Player,
    PowerProfiles, Radios, Saved, Scan, Security, Served, SoftKey, SoftKeyMake, Sort, Sound,
    TimeAndDate, Tunnel, Way,
};
use vde_theme::Appearance;
use vde_toolkit::{
    Desk, Element, Film, Offscreen, Setting,
    render::Renderer,
    wayland::Pointed,
    widgets::{Measure, Shape},
};

use super::{
    Drawing, INTO, a_device, a_tunnel, display, remembered, square, the_headset, tuned, used,
};
use crate::{
    Message, SettingsApp,
    faces::Faces,
    pages::{
        about::About,
        beginning::Beginning,
        connections::Heard,
        date_and_time::Asked as AskedOfTheClock,
        defaults::Defaults,
        fingers, key_care,
        people::{ByItself, Local, Origin, People as PeoplePage},
        permitting::{Nameable, Permitting},
        phones::{
            Phones,
            stage::{Stage as PhonesStage, World as PhonesWorld, pc_device, phone_device},
        },
        printers::{
            Printers,
            stage::{ATTIC, HALL, JOBS, STUDY, Stage as PrintersStage, World as PrintersWorld},
        },
        region::Regions,
        screens::{Known, Screens},
        security_keys, sheets_of,
        sound::Levels,
        sound_quality::Quality,
        system_security::{self, SystemSecurity},
        window_rules,
    },
    sheet::{Change, Row},
};

const SHELL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/look/redesign/src-shell"
);
const OWN_ICONS: [&str; 9] = [
    own_icons::FILES,
    own_icons::TERMINAL,
    own_icons::EDITOR,
    own_icons::VIEW,
    own_icons::CALCULATOR,
    own_icons::SETTINGS,
    own_icons::PDF,
    own_icons::FETCH,
    own_icons::ARCHIVE,
];
const ICONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/look/redesign/icons"
);

const PROGRAMS: [(&str, &str, &str); 19] = [
    (
        "heron",
        "Heron",
        "x-scheme-handler/http;x-scheme-handler/https;text/html",
    ),
    ("mail", "Mailbox", "x-scheme-handler/mailto"),
    ("fetch", "Downloads", "x-scheme-handler/magnet"),
    ("view", "Image Viewer", "image/png;image/jpeg"),
    ("vlc", "VLC", "video/mp4"),
    ("tidepool", "Tidepool", "audio/mpeg"),
    ("editor", "Text Editor", "text/plain"),
    ("okular", "Okular", "application/pdf"),
    ("archive", "Archives", "application/zip"),
    ("files", "Files", "inode/directory"),
    ("terminal", "Terminal", ""),
    ("tasks", "Task Manager", ""),
    ("parley", "Parley", ""),
    ("driftsync", "Driftsync", ""),
    ("keepass", "KeePassXC", ""),
    ("steam", "Steam", ""),
    ("obs", "OBS Studio", ""),
    ("maps", "Maps", ""),
    ("call", "Jami", ""),
];

pub struct Whole {
    pub window: Offscreen<Drawing>,
    _printers: PrintersStage,
    _phones: PhonesStage,
}

impl Whole {
    pub fn of(settings: &Settings, measure: Measure, (width, height): (u32, u32)) -> Self {
        let printers = PrintersStage::with(PrintersWorld {
            jobs: JOBS.to_owned(),
            ..PrintersWorld::having(&[STUDY, HALL, ATTIC])
        });
        let phones = PhonesStage::with(PhonesWorld::running(vde_phones_client::State {
            devices: vec![
                phone_device(1, "Fairphone 5", true),
                pc_device(2, "Studio PC", true),
            ],
            ..vde_phones_client::State::default()
        }));

        let app = SettingsApp {
            printers: Printers::through(printers.door()),
            phones: Phones::through(phones.door()),
            ..known(settings)
        };
        let mut window = Offscreen::of(Drawing(app), settings, measure);

        window.is_sized(width, height);

        for said in said() {
            window.says(said);
        }

        Self {
            window,
            _printers: printers,
            _phones: phones,
        }
    }

    pub fn turns(&mut self, page: Page) {
        self.window.says(Message::Turn(page));

        let has_read = |app: &SettingsApp| match page {
            Page::Printers => app.printers.has_read() && !app.printers.is_looking(),
            Page::Phones => app.phones.has_read(),
            _ => true,
        };

        for _ in 0..400 {
            self.window.hears_what_is_posted();

            if has_read(&self.window.app().0) {
                break;
            }

            thread::sleep(Duration::from_millis(5));
        }

        for said in said() {
            self.window.says(said);
        }
    }
}

pub fn program(id: &str) -> Entry {
    let (id, name, opens) = PROGRAMS
        .into_iter()
        .find(|(known, ..)| *known == id)
        .unwrap();

    let mut entry = Entry::of_a_command(name.to_owned(), id.to_owned());

    entry.id = id.to_owned();
    entry.icon = Some(id.to_owned());
    entry.opens = opens
        .split(';')
        .filter(|mime| !mime.is_empty())
        .map(str::to_owned)
        .collect();
    entry
}

fn face(id: &str) -> Picture {
    read(&Path::new(ICONS).join(format!("{id}.png")), 96)
        .map_or_else(|_| square([0x5b, 0x8d, 0xd9]), Picture::from)
}

fn displays() -> Vec<Known> {
    vec![
        display("eDP-1", "Built-in display", (0, 420), (1536, 960), 1.0),
        display("DP-1", "Desk display", (1536, 0), (2560, 1440), 1.0),
        display("DP-2", "Side display", (4096, -240), (1080, 1920), 1.0),
    ]
}

fn sound() -> Sound {
    let player = |index, program: &str, share| Player {
        index,
        program: program.to_owned(),
        output: 1,
        share,
        ..Player::default()
    };
    let mut dac = a_device(1, "usb", "Studio DAC", 0.6);
    let mut podcast = a_device(3, "microphone", "Podcast microphone", 0.72);

    dac.is_chosen = true;
    podcast.is_chosen = true;

    Sound {
        outputs: vec![dac, a_device(2, "screen", "Living room screen", 0.4)],
        inputs: vec![podcast, a_device(4, "camera", "Webcam", 0.5)],
        players: vec![
            player(9, "Tidepool", 0.62),
            player(10, "Films", 0.8),
            player(11, "Parley", 1.0),
        ],
        cards: vec![Card {
            index: 5,
            id: "alsa_card.dac".to_owned(),
            name: "Studio DAC".to_owned(),
            ways: vec![Way {
                id: "output:analog-stereo".to_owned(),
                name: "Analog Stereo Output".to_owned(),
                is_taken: true,
            }],
        }],
        ..Sound::default()
    }
}

fn buds() -> Peer {
    let charge = |part, share, place| Charge {
        part,
        share,
        is_charging: false,
        place,
    };
    let mut worn = Peer::unknown("Aurora Buds", Sort::Headphones, super::HEADSET);

    worn.is_joined = true;
    worn.is_known = true;
    worn.buds = Some(Buds {
        charges: vec![
            charge(BudPart::Left, 84, Some(BudPlace::InEar)),
            charge(BudPart::Right, 80, Some(BudPlace::InEar)),
            charge(BudPart::Case, 55, None),
        ],
        mode: Some(ListeningMode::NoiseCancellation),
        modes: ListeningMode::ALL.to_vec(),
        ..Buds::default()
    });
    worn
}

fn networks_around() -> Around {
    let mut air = vde_status::InUse::unknown(
        "Lighthouse",
        vde_status::Through::Air {
            strength: 88,
            security: Security::Wpa3,
            band: Some(vde_status::Band::Five),
        },
    );
    let harbour = used("Harbour", |tunnel| {
        tunnel.is_open = true;
        tunnel.by_itself = true;
    });
    let mut campus = Tunnel::unknown("Campus");

    air.kilobits_a_second = Some(866_000);
    air.v4 = "192.168.1.24".parse().ok();
    campus.is_openvpn = true;

    Around {
        has_an_antenna: true,
        is_on: true,
        takes_openvpn: true,
        networks: vec![
            Nearby::known("Attic", 88, Lock::Password),
            Nearby::known("Lighthouse 2.4", 71, Lock::Password),
            Nearby::unknown("Birch and Sons", 52, Lock::Password),
            Nearby::unknown("Café on the corner", 44, Lock::Open),
            Nearby::unknown("campus", 31, Lock::Account),
            Nearby::unknown("Research lab", 24, Lock::StrongAccount),
        ],
        tunnels: vec![harbour, a_tunnel("Island office"), campus],
        saved: vec![
            Saved::unknown("Lighthouse", Medium::Wireless, true),
            Saved::unknown("Attic", Medium::Wireless, false),
            Saved::unknown("Wired connection 1", Medium::Wired, false),
        ],
        in_use: vec![air],
        ..Around::default()
    }
}

fn people() -> PeoplePage {
    let account = |number, name: &str, called: &str, is_administrator| Account {
        number,
        name: name.to_owned(),
        called: called.to_owned(),
        is_administrator,
    };
    let all = vec![
        account(1000, "ines", "Ines Kvist", true),
        account(1001, "mathis", "Mathis", false),
        account(1002, "guest", "Guest", false),
    ];
    let local = Local {
        me: Some(1000),
        people: all.clone(),
        origins: HashMap::from([
            (1000, Origin::Local),
            (1001, Origin::Local),
            (1002, Origin::Local),
        ]),
        is_loaded: true,
        directory_cut_short: None,
        by_itself: Some(ByItself {
            named: None,
            offered: vec!["ines".to_owned(), "mathis".to_owned()],
        }),
    };

    PeoplePage::for_picture(local, Some(all), None)
}

fn permitting() -> Permitting {
    let nameable = |id: &str| Nameable {
        key: format!("/usr/bin/{id}"),
        entry: program(id),
    };
    let decided = |permission, app: &str, is_allowed| Decided {
        permission,
        app: app.to_owned(),
        is_allowed,
    };
    let mut permitting = Permitting::default();

    permitting.programs = ["heron", "parley", "obs", "maps", "call"]
        .map(nameable)
        .into();
    permitting.decided = Some(vec![
        decided(Permission::Camera, "heron", true),
        decided(Permission::Microphone, "heron", true),
        decided(Permission::Camera, "parley", true),
        decided(Permission::Microphone, "parley", true),
        decided(Permission::Location, "maps", true),
        decided(Permission::Location, "heron", false),
    ]);
    permitting
}

fn defaults() -> Defaults {
    let programs = PROGRAMS.map(|(id, ..)| program(id)).to_vec();

    Defaults::showing(
        Openers::with(programs, &[]),
        vec![program("terminal")],
        vec![program("tasks")],
    )
}

fn bluetooth() -> Bluetooth {
    let mut mouse = Peer::unknown("Pebble mouse", Sort::Mouse, "AC:12:2F:6B:00:02");
    let mut controller = the_headset(None);
    let mut bluetooth = Bluetooth::default();

    mouse.is_known = true;
    mouse.is_joined = true;
    mouse.battery = Some(80);
    controller.is_known = true;
    controller.name = "Studio controller".to_owned();
    bluetooth.is_on = true;
    bluetooth.is_looking = true;
    bluetooth.peers = vec![
        buds(),
        mouse,
        controller,
        Peer::unknown("Kitchen speaker", Sort::Headphones, "AC:12:2F:6B:00:03"),
    ];
    bluetooth
}

pub fn known(settings: &Settings) -> SettingsApp {
    let soft = SoftKey::new(SoftKeyMake {
        pin: Some("2468"),
        keeps_passkeys: true,
        has_a_reader: true,
        ..SoftKeyMake::default()
    });
    let rack = KeyRack::default();

    for (site, account) in [
        ("northport.example", "ines"),
        ("ferry-office.example", "ines@harbour.example"),
        ("code.example", "inesk"),
    ] {
        soft.keeps(site, account);
    }

    rack.plugs_in("Blue key", &soft);

    let plugged = |name: &str, kind| PluggedIn {
        name: name.to_owned(),
        kind,
        feels_pressure: kind != InputKind::Touchscreen,
        pen_buttons: [true, true, true],
    };
    let started = |id, is_on| Beginner {
        entry: program(id),
        is_on,
    };

    let mut app = SettingsApp {
        settings: settings.clone(),
        place: super::a_city(),
        remembered: remembered(),
        screens: Screens::showing(displays()),
        levels: Levels::showing(0.48, 0.34),
        quality: Quality::showing(tuned(), false, None),
        people: people(),
        permitting: permitting(),
        defaults: defaults(),
        security_keys: security_keys::Keys::with_a_stand_in(rack.keyholes()),
        key_care: key_care::Care::through(rack.keyholes()),
        system_security: SystemSecurity::having(system_security::tests::found()),
        can_hibernate: true,
        has_a_battery: true,
        has_a_lid: true,
        regions: Regions::showing(&["LANG=nb_NO.UTF-8"], &["nb_NO.UTF-8", "en_US.UTF-8"]),
        beginning: Beginning::showing(
            vec![
                started("driftsync", true),
                started("parley", true),
                started("keepass", true),
                started("mail", false),
                started("steam", false),
            ],
            PROGRAMS.map(|(id, ..)| program(id)).to_vec(),
        ),
        plugged_in: vec![
            plugged("Meridian Touchpad", InputKind::Touchpad),
            plugged("Meridian Medium Pen", InputKind::PenTablet),
            plugged("Meridian Touch", InputKind::Touchscreen),
        ],
        power_profiles: Some(PowerProfiles {
            active: "balanced".to_owned(),
            offered: ["power-saver", "balanced", "performance"]
                .map(str::to_owned)
                .into(),
        }),
        ..super::appearance_of(settings, super::Part::Theme)
    };

    app.shortcuts.programs = PROGRAMS.map(|(id, ..)| program(id)).to_vec();

    for (id, ..) in PROGRAMS {
        app.faces.knows(id, face(id));
    }

    for name in OWN_ICONS {
        if let Some(icon) = own_icons::drawn(name, 96, Some(settings.theme().accent)) {
            app.faces.knows(name, icon);
        }
    }

    for program in ["Parley", "Mailbox", "Tidepool", "Steam"] {
        app.notifiers.add(program);
    }

    app.packs.learn(
        "VDE".to_owned(),
        OWN_ICONS
            .into_iter()
            .take(4)
            .filter_map(|name| own_icons::drawn(name, 96, Some(settings.theme().accent)))
            .collect(),
    );
    app.window_rules.follow(&settings.rules);
    app.walls.look(settings, None, &Desk::default().post());
    app.connections.see_the_headphones(bluetooth(), None);
    app.faces
        .knows("application-x-executable", face("calculator"));
    app
}

pub fn said() -> Vec<Message> {
    let found = fingers::Found {
        reader: Some(Enrolled {
            fingers: vec![Finger::RightIndex, Finger::LeftThumb],
            scan: Scan::Press,
        }),
        polkit: FingerForPolkit::OnByVde,
        signs_in: Some(true),
    };
    let keys = security_keys::Found {
        person: People::read("ines:x:1000:1000::/home/ines:/bin/sh")
            .named("ines")
            .unwrap()
            .clone(),
        ways: WaysIn {
            key_signs_in: true,
            ..WaysIn::default()
        },
        may_sign_in: true,
        polkit: KeyForPolkit::Off,
        keys: vec![SecurityKey {
            credential: vec![1; 32],
            point: [4; 65],
            asks_who: true,
            count: 0,
            added: 1_797_000_000,
            name: "Blue key".to_owned(),
        }],
    };
    let clock = TimeAndDate {
        zone: "Europe/Oslo".to_owned(),
        zones: vec!["Europe/Oslo".to_owned(), "Europe/Lisbon".to_owned()],
        follows_the_network: false,
        can_follow_the_network: true,
    };

    vec![
        Message::Heard(Heard::Sound(Some(sound()))),
        Message::Heard(Heard::Network(Some(Network {
            link: Link::Wireless { strength: 88 },
            name: "Lighthouse".to_owned(),
            reaches_the_internet: true,
            radios: Radios {
                wifi: Some(true),
                broadband: None,
            },
        }))),
        Message::Network(AskedOfTheNetwork::Heard(Some(networks_around()))),
        Message::Fingers(fingers::Asked::Looked(Box::new(found))),
        Message::SecurityKeys(security_keys::Asked::Looked(Box::new(keys))),
        Message::DateAndTime(AskedOfTheClock::Heard(Served::Now(Some(clock)))),
        Message::About(Box::new(About {
            system: "Skerry Linux".to_owned(),
            kernel: "7.4.0".to_owned(),
            processor: "Meridian M9, 16 threads".to_owned(),
            graphics: "Meridian Graphics 780".to_owned(),
            memory: "32 GB".to_owned(),
            machine: "Meridian 14".to_owned(),
            is_loaded: true,
        })),
    ]
}

pub fn settings_of(appearance: Appearance, text: f64) -> Settings {
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.time.hours = Hours::TwentyFour;
    settings.day.follows = true;
    settings.text.size = text;
    settings.night_light.is_on = true;
    settings.powers.unknown = Strangers::Asked;
    settings.powers.say("/usr/bin/heron", Power::Overlay, true);
    settings
}

pub fn as_it_is_drawn(appearance: Appearance) -> Settings {
    let wall = match appearance {
        Appearance::Light => "wall-bright.jpg",
        _ => "wall-dark.jpg",
    };
    let rule = |program: &str, is_on, ruled| Rule {
        is_on,
        program: program.to_owned(),
        ruled,
        ..Rule::default()
    };

    let mut settings = settings_of(appearance, 1.0);

    settings.wallpaper.picture = Some(Path::new(SHELL).join(wall));
    settings.notifications.silenced = vec!["Tidepool".to_owned()];
    settings.start.most_used = 6;
    settings.windows.are_arranged = true;
    settings.motion.style = Movement::Custom;
    settings.motion.windows_curve = Easing::Custom;
    settings.glass.is_on = true;
    settings.keyboard.layout = Some("us,no".to_owned());
    settings.keyboard.options = ["caps:escape", "compose:rctrl", "grp:alt_shift_toggle"]
        .map(str::to_owned)
        .into();
    settings.corners.top_left = InACorner::AllWindows;
    settings.corners.bottom_right = InACorner::TheDesktop;
    settings.rules = vec![
        rule(
            "tidepool",
            true,
            Ruled {
                in_the_switcher: Some(false),
                desktop: Some(OnDesktop::One(3)),
                ..Ruled::default()
            },
        ),
        rule(
            "keepass",
            true,
            Ruled {
                hidden_from_captures: Some(true),
                stays_on_top: Some(true),
                ..Ruled::default()
            },
        ),
        rule(
            "steam",
            true,
            Ruled {
                comes_forward: Some(false),
                ..Ruled::default()
            },
        ),
        rule(
            "obs",
            false,
            Ruled {
                gets_all_keys: Some(true),
                ..Ruled::default()
            },
        ),
    ];
    settings
}

fn with_everything_on() -> Settings {
    let mut settings = settings_of(Appearance::Dark, 1.0);

    settings.day.when = Turns::Times;
    settings.night_light.when = When::Hours;
    settings.windows.are_arranged = true;
    settings.windows.typing = Typing::Follows;
    settings.motion.style = Movement::Custom;
    settings.motion.windows_curve = Easing::Custom;
    settings.start.most_used = 6;
    settings.glass.is_on = true;
    settings.keyboard.layout = Some("us,no".to_owned());
    settings
}

fn all_that_is_found() -> BTreeSet<String> {
    [settings_of(Appearance::Dark, 1.0), with_everything_on()]
        .into_iter()
        .flat_map(|settings| {
            let measure = Measure::like(1.0, 8.0, 17.0);

            let mut whole = Whole::of(&settings, measure, (1060, 800));

            Page::all()
                .flat_map(|page| {
                    whole.turns(page);

                    let app = &mut whole.window.app_mut().0;

                    app.permitting.chosen = Some("/usr/bin/heron".to_owned());
                    app.people = people();

                    let mut all = whole.window.app().0.all_single_settings();

                    all.retain(|one| one.page == page.id());
                    all
                })
                .collect::<Vec<_>>()
        })
        .map(|one| format!("{}|{}|{}", one.page, one.group, one.name))
        .collect()
}

#[test]
fn every_setting_of_the_pages_before_is_still_found() {
    const MOVED: [(&str, &str); 21] = [
        (
            "Animations|Menus and search|Opening and closing",
            "Animations|Customize|Opening",
        ),
        (
            "Animations|Notifications and the taskbar|Showing and hiding",
            "Animations|Customize|Showing",
        ),
        (
            "Animations|Windows|Opening and closing",
            "Animations|Customize|Opening",
        ),
        ("Animations||Custom speed", "Animations||Speed"),
        (
            "Appearance|Text|Focus outline",
            "Accessibility|Vision|Focus outline",
        ),
        (
            "Appearance||App icon in title bar",
            "Windows|Title bars|App icon in title bar",
        ),
        (
            "Appearance||Title bar buttons",
            "Windows|Title bars|Title bar buttons",
        ),
        (
            "Appearance||Title bar height",
            "Windows|Title bars|Title bar height",
        ),
        ("Appearance||Strength", "Appearance|Blur|Blur strength"),
        ("Security||Maps", "Security|App permissions|Location"),
        ("Security||Parley", "Security|App permissions|Camera"),
        ("Start menu|Menu|Layout", "Start menu|Show|Pinned"),
        (
            "Start menu|Menu|Show most used apps",
            "Start menu|Show|Most used",
        ),
        (
            "Start menu|Recent files|Clear recent files",
            "Start menu|Show|Recent files",
        ),
        (
            "Start menu|Recent files|Show recent files",
            "Start menu|Show|Recent files",
        ),
        ("Panel|Items|Second spacer", "Panel|Items|Spacer"),
        ("Panel|Items|Show all windows", "Panel|Items|All windows"),
        ("Panel|Position|Custom size", "Panel||Size"),
        ("Panel|Windows|Windows", "Panel|Apps|Other windows"),
        (
            "Printers|Nearby printers|Looking for printers…",
            "Printers|Nearby printers|Add by address",
        ),
        (
            "Power and lock|Screen and sleep|Turn off screen",
            "Power and lock|Screen and sleep|Turn off screen when plugged in",
        ),
    ];
    const ONLY_TOLD: [&str; 3] = [
        "Notifications|Apps|No app has sent a notification yet",
        "People|Other users|Guest",
        "People|Other users|Mathis",
    ];

    let found = all_that_is_found();
    let without_its_group = |one: &str| {
        let (page, rest) = one.split_once('|').unwrap();
        let (_, name) = rest.split_once('|').unwrap();

        (page.to_owned(), name.to_owned())
    };

    let named: BTreeSet<(String, String)> =
        found.iter().map(|one| without_its_group(one)).collect();

    let lost: Vec<&str> = include_str!("settings_before.txt")
        .lines()
        .filter(|before| !ONLY_TOLD.contains(before))
        .filter(
            |before| match MOVED.iter().find(|(from, _)| from == before) {
                Some((_, to)) => !found.contains(*to),
                None => !named.contains(&without_its_group(before)),
            },
        )
        .collect();

    assert_eq!(lost, Vec::<&str>::new(), "{found:#?}");
}

fn switches_in(element: &Element<Message>) -> Vec<Change> {
    match element {
        Element::Several(_, all) => all.iter().flat_map(switches_in).collect(),
        Element::Around(_, inner)
        | Element::Told(_, inner)
        | Element::Called(_, inner)
        | Element::AtMost(_, inner)
        | Element::AsTallAs(_, inner) => switches_in(inner),
        Element::Area(area) => switches_in(&area.inner),

        Element::Setting {
            control:
                Setting::Switch {
                    turned: Message::Change(change),
                    ..
                },
            ..
        } => vec![change.clone()],

        _ => Vec::new(),
    }
}

#[test]
fn no_row_leaves_its_place_while_something_is_switched() {
    let settings = with_everything_on();
    let mut whole = Whole::of(&settings, Measure::like(1.0, 8.0, 17.0), (1060, 800));
    let mut turned = 0;

    for page in Page::all() {
        whole.turns(page);

        let rows = |app: &SettingsApp| -> Vec<(String, Row)> {
            sheets_of(page, app)
                .into_iter()
                .flat_map(|(_, sheet)| sheet.groups)
                .flat_map(|group| {
                    let named = group.name.clone();

                    group
                        .every_row()
                        .into_iter()
                        .map(move |row| (named.clone(), row))
                })
                .collect()
        };
        let names = |app: &SettingsApp| -> Vec<(String, String)> {
            rows(app)
                .into_iter()
                .map(|(group, row)| (group, row.name))
                .collect()
        };
        let all: Vec<Change> = rows(&whole.window.app().0)
            .iter()
            .flat_map(|(_, row)| switches_in(&row.element))
            .collect();

        for change in all {
            let kept_from = |names: &[(String, String)], others: &[(String, String)]| {
                names
                    .iter()
                    .filter(|name| others.contains(name))
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let before = names(&whole.window.app().0);

            whole.window.says(Message::Change(change));

            let after = names(&whole.window.app().0);

            assert_eq!(
                kept_from(&before, &after),
                kept_from(&after, &before),
                "{page:?}"
            );

            turned += 1;
        }
    }

    assert!(turned > 40, "{turned}");
}

#[test]
fn nothing_on_a_page_stays_behind_while_it_is_scrolled() {
    const DOWN: f64 = 57.0;

    let drawn = |shapes: &[Shape]| -> Vec<Shape> {
        shapes
            .iter()
            .filter(|shape| !matches!(shape, Shape::Fill { .. } | Shape::ClipTo(_)))
            .cloned()
            .map(|mut shape| {
                if let Shape::Picture { opacity, .. } = &mut shape {
                    *opacity = 1.0;
                }

                shape
            })
            .collect()
    };
    let settings = with_everything_on();
    let mut whole = Whole::of(&settings, Measure::like(1.0, 8.0, 17.0), (1060, 500));
    let mut film = Film::of(&Motion::default());
    let mut scrolled = BTreeSet::new();
    let mut lag = BTreeSet::new();

    whole.window.points(Pointed::Moved { x: 252.0, y: 400.0 });

    for page in Page::all() {
        whole.turns(page);

        let parts = super::Part::of(page, &whole.window.app().0);
        let scenes: Vec<Option<super::Part>> = if parts.is_empty() {
            vec![None]
        } else {
            parts.into_iter().map(Some).collect()
        };

        for part in scenes {
            if let Some(part) = part {
                whole.window.says(Message::Part(part));
            }

            whole.window.rests(&mut film);

            let (before, _) = whole.window.goes_on(&mut film, Duration::ZERO);

            whole.window.points(Pointed::Scrolled {
                across: 0.0,
                down: DOWN,
                is_smooth: true,
            });

            let (first, _) = whole.window.goes_on(&mut film, Duration::ZERO);
            let (last, _) = whole.window.goes_on(&mut film, Duration::from_secs(1));

            if before != last {
                scrolled.insert(page.id());
            }

            if drawn(&first) != drawn(&last) {
                lag.insert(page.id());
            }
        }
    }

    assert!(scrolled.len() > 15, "{scrolled:?}");
    assert!(lag.is_empty(), "{lag:?}");
}

#[test]
#[ignore = "writes down what the search can find"]
fn what_can_be_found_is_listed() {
    let listed: Vec<String> = all_that_is_found().into_iter().collect();

    fs::create_dir_all(INTO).unwrap();
    fs::write(
        Path::new(INTO).join("settings-that-are-found.txt"),
        listed.join("\n"),
    )
    .unwrap();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_page_of_a_whole_computer_is_drawn() {
    let into = Path::new(INTO).join("whole");

    fs::create_dir_all(&into).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let wanted = env::var("PAGES").unwrap_or_default();
    let looks = env::var("LOOKS").unwrap_or_default();
    let tall = env::var("TALL").map_or(1400, |tall| tall.parse().unwrap());

    for (look, appearance, width, text) in [
        ("drawn", Appearance::Dark, 1060, 1.0),
        ("drawn-light", Appearance::Light, 1060, 1.0),
        ("dark", Appearance::Dark, 1060, 1.0),
        ("light", Appearance::Light, 1060, 1.0),
        ("narrow", Appearance::Dark, 640, 1.0),
        ("large", Appearance::Dark, 1060, 1.5),
        ("drawn-satin", Appearance::Dark, 1060, 1.0),
        ("drawn-satin-light", Appearance::Light, 1060, 1.0),
    ] {
        if !looks.is_empty() && !looks.split(',').any(|one| one == look) {
            continue;
        }

        let is_as_drawn = look.starts_with("drawn");
        let settings = if is_as_drawn {
            as_it_is_drawn(appearance)
        } else {
            settings_of(appearance, text)
        };
        let settings = Settings {
            is_satin: look.contains("satin"),
            ..settings
        };
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        let mut whole = Whole::of(&settings, measure, (width, tall));

        if is_as_drawn {
            thread::sleep(Duration::from_secs(2));
            whole.window.app_mut().0.screens.pick("DP-1".to_owned());
        }

        for page in Page::all() {
            let is_wanted = wanted.is_empty()
                || wanted
                    .split(',')
                    .any(|one| one.eq_ignore_ascii_case(page.id()));

            if !is_wanted {
                continue;
            }

            whole.turns(page);

            if is_as_drawn {
                whole.window.says(Message::Unfold(
                    [
                        "most used apps",
                        "do not disturb",
                        "animation of Windows",
                        "area in numbers",
                        "protection of the kernel",
                    ]
                    .map(str::to_owned)
                    .into(),
                ));
            }

            if is_as_drawn && page == Page::WindowRules {
                let first = whole.window.app().0.window_rules.first().unwrap();

                whole
                    .window
                    .says(Message::WindowRules(window_rules::Asked::Open(first)));
            }

            let parts = super::Part::of(page, &whole.window.app().0);
            let scenes: Vec<Option<super::Part>> = if parts.is_empty() {
                vec![None]
            } else {
                parts.into_iter().map(Some).collect()
            };

            for part in scenes {
                let name = match part {
                    Some(part) => {
                        whole.window.says(Message::Part(part));
                        format!("{}-{}", page.id(), part.key())
                    }

                    None => page.id().to_owned(),
                };

                whole.window.waits(Duration::from_secs(1));

                if page == Page::Appearance {
                    let _ = whole.window.pictured(&renderer).unwrap();

                    thread::sleep(Duration::from_millis(600));
                    whole.window.hears_what_is_posted();
                    whole.window.waits(Duration::from_secs(1));
                }

                let pixels = whole.window.pictured(&renderer).unwrap();
                let path = into.join(format!("{look}-{name}.png").to_lowercase());

                write_a_png(&pixels, File::create(path).unwrap()).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "times the first picture and every change of page: run with --release and --nocapture"]
fn what_the_first_picture_and_a_change_of_page_cost() {
    const ROUNDS: usize = 9;

    let renderer = Renderer::open_to_draw().unwrap();
    let settings = settings_of(Appearance::Dark, 1.0);
    let median = |took: &mut Vec<Duration>| {
        took.sort_unstable();
        took[took.len() / 2]
    };

    let mut first = Vec::new();

    for (what, has_icons) in [
        ("as it starts", false),
        ("with the icons of the apps", true),
    ] {
        first.clear();

        for _ in 0..ROUNDS {
            let mut app = known(&settings);

            if !has_icons {
                app.faces = Faces::default();
            }

            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
            let begun = Instant::now();

            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(1060, 800);
            window.pictured(&renderer).unwrap();
            first.push(begun.elapsed());
        }

        eprintln!("first picture {what}: median {:?}", median(&mut first));
    }

    let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

    let mut whole = Whole::of(&settings, measure, (1060, 800));
    let mut all = Vec::new();

    for page in Page::all() {
        let mut laid = Vec::new();
        let mut drawn = Vec::new();

        whole.turns(page);

        for _ in 0..ROUNDS {
            let other = if page == Page::About {
                Page::Language
            } else {
                Page::About
            };

            whole.window.says(Message::Turn(other));
            whole.window.pictured(&renderer).unwrap();

            let begun = Instant::now();

            whole.window.says(Message::Turn(page));
            laid.push(begun.elapsed());
            whole.window.pictured(&renderer).unwrap();
            drawn.push(begun.elapsed());
        }

        let (laid, drawn) = (median(&mut laid), median(&mut drawn));

        let shapes = whole.window.shapes().len();

        eprintln!(
            "{:<18} laid {laid:>9.2?}  drawn {drawn:>9.2?}  shapes {shapes}",
            page.id()
        );
        all.push(laid);
    }

    let usual = median(&mut all);

    eprintln!(
        "all pages: laid median {usual:?}, most {:?}",
        all.last().unwrap()
    );
}

#[test]
#[ignore]
fn draw_the_four_drawn_settings() {
    use std::path::PathBuf;

    use crate::pages::parts::Part;

    let out = env::var("VDE_DRAWN_SETTINGS_OUT").expect("set VDE_DRAWN_SETTINGS_OUT");
    let out = Path::new(&out);

    fs::create_dir_all(out).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let variants = [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("dark-large", Appearance::Dark, vde_config::Text::LARGEST),
    ];
    let places = [
        ("title-bars", Page::Windows, Some(Part::TitleBars)),
        ("rest", Page::Rest, None),
        ("notifications", Page::Notifications, None),
        ("recordings", Page::Pictures, Some(Part::ScreenRecording)),
    ];

    for (variant, appearance, text_size) in variants {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text_size;
        settings.rest.darkens_after = 10;
        settings.rest.darkens_after_on_battery = Some(5);
        settings.notifications.quiet_hours.is_on = true;
        settings.captures.recordings = Some(PathBuf::from("/home/user/Videos/Captures"));

        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        for (name, page, part) in places {
            let mut app = known(&settings);

            app.has_a_battery = true;
            app.page = page;

            if let Some(part) = part {
                app.parts.choose(part);
            }

            let mut window = Offscreen::of(Drawing(app), &settings, measure.clone());

            window.is_sized(1060, 860);

            let pixels = window.pictured(&renderer).unwrap();
            let path = out.join(format!("{name}-{variant}.png"));

            write_a_png(&pixels, File::create(&path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_list_of_apps_is_drawn() {
    const LOOKS: [(&str, Appearance, &str); 3] = [
        ("dark", Appearance::Dark, ""),
        ("light", Appearance::Light, ""),
        ("sought", Appearance::Dark, "f"),
    ];
    const KINDS: [vde_programs::Group; 5] = [
        vde_programs::Group::Internet,
        vde_programs::Group::Office,
        vde_programs::Group::Media,
        vde_programs::Group::Building,
        vde_programs::Group::Tools,
    ];

    let into = Path::new(INTO).join("whole");

    fs::create_dir_all(&into).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, sought) in LOOKS {
        let settings = as_it_is_drawn(appearance);
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        let mut whole = Whole::of(&settings, measure, (1060, 1400));

        whole.turns(Page::Start);

        for (place, app) in whole
            .window
            .app_mut()
            .0
            .shortcuts
            .programs
            .iter_mut()
            .enumerate()
        {
            app.group = KINDS[place % KINDS.len()];
        }

        whole.window.raises_what_opens();
        whole.window.raises(crate::pages::start::PROGRAM);
        whole.window.says(Message::SeekInTheLeaf(sought.to_owned()));
        thread::sleep(Duration::from_millis(400));

        let list = whole.window.pictured_raised(&renderer).unwrap().unwrap();

        let path = into.join(format!("apps-{look}.png"));

        write_a_png(&list, File::create(path).unwrap()).unwrap();
    }
}
