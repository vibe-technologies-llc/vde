mod uploads;
pub mod whole;

use std::{
    fs::{self, File},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use vde_config::{
    Codec, ColourRange, Depth, DeviceSound, DrawingTablet, Flash, MagnifierShape, OfDay, Page,
    PenButton, Power, ProgramSound, Resampling, Screen, ScreenWallpaper, SeenIcon, Settings, Shows,
    SideBySide, Sound as SoundSettings, Strangers, Tiles, TitleBars, Turns, Typing,
};
use vde_connections::{
    bluetooth,
    joining::{Field, Kind as Secured, Told},
    network::{Asked, Ending},
};
use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Point, Secret, Size};
use vde_dates::Place;
use vde_input::{Kind as InputKind, PluggedIn};
use vde_password::{FingerForPolkit, KeyForPolkit, People, SecurityKey, Ways as WaysIn};
use vde_picture::write_a_png;
use vde_programs::{Entry, Group, Kind};
use vde_status::{
    Address, Around, Band, Block, Bluetooth, BudPart, BudPlace, Buds, Card, Charge, Counts,
    Decided, Device, Enrolled, Family, Finger, HeadphoneControls, InUse, Jack, KeptOpenVpn,
    KeptPeer, KeptTunnel, KeyRack, LeftOver, Link, ListeningMode, Lock, Medium, Method, Nearby,
    Network, NotJoined, OpenVpn, Peer, PeerFault, Permission, Player, Profile, Proxy, Pulse,
    Radios, Saved, Scan, Security, Shape, SoftKey, SoftKeyMake, Sort::Headphones, Sound, Sounding,
    Taken, Through, Told as BluetoothTold, Tuned, Tunnel, TunnelAnswer, Values, Way, Ways,
    WireGuard, Wireless,
};
use vde_theme::{Appearance, Theme};
use vde_toolkit::{
    App, Desk, Dialog, Element, Film, Heeded, Input, Offscreen,
    render::Renderer,
    wayland::{ModeHere, Pointed, PointerButton, ScreenHere},
    widgets::{Measure, Rect, Shape as Laid},
};
use vde_words::Language;
use vde_work::{Lockdown, LockdownStance, LockedBy};

use crate::{
    Message, SettingsApp,
    colour_profiles::tests::{Folder, profile as measured},
    pages::{
        connections::Heard,
        fingers,
        gamepad::{
            Asked as AskedOfGamepad, Depth as GamepadDepth, StickTab as GamepadStickTab,
            stage::{
                Stage as GamepadStage, Window as GamepadWindow, axis_events as pad_axis_events,
                key_event as pad_key_event, nintendo_pad, other_pad, playstation_pad, xbox_pad,
            },
        },
        key_care,
        networks::{
            self, Networks, VpnFile, VpnLine, openvpn as openvpn_page,
            tunnel::{self, Changing},
        },
        panel::Remembered,
        parts::{Part, Parts},
        people::{Local as LocalPeople, Origin as PersonOrigin, People as PeoplePage},
        permitting::{Nameable, Permitting},
        phones::{
            Asked as AskedOfPhones, Phones,
            stage::{
                Stage as PhonesStage, Window as PhonesWindow, World as PhonesWorld, laptop_device,
                pc_device, phone_device, sample_code, sample_transfer,
            },
        },
        printers::{
            Asked as AskedOfPrinters, Printers,
            stage::{ATTIC, HALL, JOBS, STUDY, Stage, Window, World},
        },
        region::Regions,
        screens::{Known, Screens},
        security_keys,
        sound::Levels,
        sound_quality::{Quality, Unfolded},
        system_security::{self, SystemSecurity},
    },
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

fn square([red, green, blue]: [u8; 3]) -> Picture {
    const SIDE: i32 = 48;
    const CUT: i32 = 10;

    let bytes = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let is_inside = x.min(SIDE - 1 - x) + y.min(SIDE - 1 - y) >= CUT;

            if is_inside {
                [blue, green, red, 255]
            } else {
                [0; 4]
            }
        })
        .collect();

    Picture::from(Pixels {
        size: Size {
            width: SIDE,
            height: SIDE,
        },
        bytes,
    })
}

fn remembered() -> Vec<Remembered> {
    [
        ("chat", "Parley", [0x5b, 0x8d, 0xd9]),
        ("sync", "Cloud folder", [0x4c, 0xa8, 0x73]),
        (
            "music",
            "Jukebox with a very long name that goes on and on and on",
            [0xd9, 0x7a, 0x4a],
        ),
    ]
    .map(|(id, name, colour)| Remembered {
        seen: SeenIcon {
            id: id.to_owned(),
            name: name.to_owned(),
        },
        picture: Some(square(colour)),
    })
    .into()
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_tunnel_apps_on_the_page_of_vpn_are_drawn_in_dark_and_light() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
    let mut read = KeptTunnel::unknown(
        "Office",
        Address::read("10.8.0.2/32").into_iter().collect(),
        vec!["10.8.0.1".parse().unwrap()],
        vec![KeptPeer {
            public_key: "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=".to_owned(),
            endpoint: "vpn.example.com:51820".to_owned(),
            allowed: vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()],
            keepalive: 25,
            has_a_preshared_key: false,
        }],
    );

    read.uuid = uuid.to_owned();
    read.takes_everything = true;
    read.ways = Ways {
        by_itself: true,
        blocks: true,
        lets_the_house_through: true,
        apps_mode: vde_config::TunnelAppsMode::Only,
    };

    let programs = vec![
        Entry {
            id: "org.mozilla.firefox".to_owned(),
            name: "Firefox".to_owned(),
            about: "Web browser".to_owned(),
            icon: None,
            window: None,
            command: "/usr/bin/firefox".to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            group: Group::Internet,
            kind: Kind::Other,
            opens: Vec::new(),
            actions: Vec::new(),
        },
        Entry {
            id: "org.gnome.Geary".to_owned(),
            name: "Geary".to_owned(),
            about: "Send and receive email".to_owned(),
            icon: None,
            window: None,
            command: "/usr/bin/geary".to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            group: Group::Internet,
            kind: Kind::Other,
            opens: Vec::new(),
            actions: Vec::new(),
        },
    ];

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.vpn.tunnels.insert(
            uuid.to_owned(),
            vde_config::TunnelApps {
                mode: vde_config::TunnelAppsMode::Only,
                apps: vec![
                    "org.mozilla.firefox".to_owned(),
                    "org.gnome.Geary".to_owned(),
                    "org.old.RemovedApp".to_owned(),
                ],
            },
        );
        vde_words::settle(settings.language);

        let changing = Changing::showing(a_tunnel("Office"), read.clone())
            .with_programs(programs.clone())
            .with_apps_fault(tunnel::AppsFault::Dismissed);
        let app = SettingsApp {
            page: Page::Vpn,
            settings: settings.clone(),
            networks: Networks::changing(changing),
            ..SettingsApp::default()
        };

        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 1520);

        for said in stands(TunnelAnswer::Works, true) {
            window.says(said);
        }

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-settings-vpn-tunnel-apps.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_fingers_on_the_page_of_security_are_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        for is_taking in [false, true] {
            let settings = Settings {
                appearance,
                language: Some(language),
                ..Settings::default()
            };

            vde_words::settle(settings.language);

            let app = SettingsApp {
                page: Page::Security,
                settings: settings.clone(),
                ..SettingsApp::default()
            };
            let found = fingers::Found {
                reader: Some(Enrolled {
                    fingers: vec![Finger::RightIndex, Finger::LeftThumb],
                    scan: Scan::Press,
                }),
                polkit: FingerForPolkit::Off,
                signs_in: Some(true),
            };
            let mut said = vec![fingers::Asked::Looked(Box::new(found))];

            if is_taking {
                said.push(fingers::Asked::Add(Finger::RightThumb));
                said.push(fingers::Asked::Taking(
                    1,
                    Ok(Taken::Stage { done: 2, of: 5 }),
                ));
            }

            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(1060, 760);
            window.pictured(&renderer).unwrap();

            for asked in said {
                window.says(Message::Fingers(asked));
            }

            let pixels = window.pictured(&renderer).unwrap();
            let state = if is_taking { "adding" } else { "fingers" };
            let path = Path::new(INTO).join(format!("{look}-settings-security-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_security_keys_on_the_page_of_security_are_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let key = |which: u8, asks_who, name: &str| SecurityKey {
        credential: vec![which; 32],
        point: [4; 65],
        asks_who,
        count: 0,
        added: 1_800_000_000,
        name: name.to_owned(),
    };
    let asked = |window: &mut Offscreen<SettingsApp>, asked| {
        window.says(Message::SecurityKeys(asked));
        thread::sleep(Duration::from_millis(300));
        window.hears_what_is_posted();
    };

    for (look, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        for state in ["keys", "pin", "wrong-pin", "touch"] {
            let settings = Settings {
                appearance,
                language: Some(language),
                ..Settings::default()
            };

            vde_words::settle(settings.language);

            let soft = SoftKey::new(SoftKeyMake {
                pin: (state != "touch").then_some("2468"),
                ..SoftKeyMake::default()
            });
            let rack = KeyRack::default();

            rack.plugs_in("Maker Key 5 NFC", &soft);

            let app = SettingsApp {
                page: Page::Security,
                settings: settings.clone(),
                security_keys: security_keys::Keys::with_a_stand_in(rack.keyholes()),
                ..SettingsApp::default()
            };
            let person = People::read("ada:x:1000:1000::/home/ada:/bin/sh")
                .named("ada")
                .unwrap()
                .clone();
            let found = security_keys::Found {
                person,
                ways: WaysIn {
                    key_signs_in: true,
                    ..WaysIn::default()
                },
                may_sign_in: true,
                polkit: KeyForPolkit::Off,
                keys: vec![
                    key(1, true, "Maker Key 5 NFC"),
                    key(
                        2,
                        false,
                        "A security key with a very long name that goes on and on and on",
                    ),
                ],
            };

            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(1060, 760);
            window.pictured(&renderer).unwrap();
            thread::sleep(Duration::from_millis(300));
            window.hears_what_is_posted();
            asked(&mut window, security_keys::Asked::Looked(Box::new(found)));

            if state != "keys" {
                asked(&mut window, security_keys::Asked::Add);
            }

            if state == "wrong-pin" {
                asked(
                    &mut window,
                    security_keys::Asked::TypePin(Secret::of("0000")),
                );
                asked(&mut window, security_keys::Asked::EnterPin);
            }

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-settings-security-keys-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_lies_on_a_security_key_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let asked = |window: &mut Offscreen<SettingsApp>, asked| {
        window.says(Message::KeyCare(asked));
        thread::sleep(Duration::from_millis(300));
        window.hears_what_is_posted();
    };

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for state in [
            "none", "pin", "wrong", "open", "changing", "finger", "reset",
        ] {
            let settings = Settings {
                appearance,
                ..Settings::default()
            };
            let soft = SoftKey::new(SoftKeyMake {
                pin: Some("2468"),
                keeps_passkeys: true,
                has_a_reader: true,
                ..SoftKeyMake::default()
            });
            let rack = KeyRack::default();

            for (site, account) in [
                ("example.org", "nora@example.org"),
                (
                    "a-very-long-name-of-a-site-that-goes-on.example.net",
                    "nora",
                ),
            ] {
                soft.keeps(site, account);
            }

            if state != "none" {
                rack.plugs_in("Maker Key 5 NFC", &soft);
            }

            let app = SettingsApp {
                page: Page::Security,
                settings: settings.clone(),
                key_care: key_care::Care::through(rack.keyholes()),
                ..SettingsApp::default()
            };

            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(app, &settings, measure);

            window.is_sized(1060, 900);
            window.pictured(&renderer).unwrap();
            asked(&mut window, key_care::Asked::Deeper(true));

            let pin = match state {
                "wrong" => Some("0000"),
                "open" | "changing" | "finger" => Some("2468"),
                _ => None,
            };

            if let Some(pin) = pin {
                asked(&mut window, key_care::Asked::TypePin(Secret::of(pin)));
                asked(&mut window, key_care::Asked::Open);
            }

            match state {
                "changing" => asked(&mut window, key_care::Asked::ChangesThePin(true)),
                "finger" => asked(&mut window, key_care::Asked::AddAFinger),
                "reset" => asked(&mut window, key_care::Asked::Empty),
                _ => {}
            }

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-settings-key-care-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_taskbar_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language, width) in [
        ("dark", Appearance::Dark, Language::English, 1060),
        ("light", Appearance::Light, Language::English, 1060),
        ("right-to-left", Appearance::Dark, Language::Arabic, 1060),
        ("large", Appearance::Dark, Language::English, 1920),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        settings.panel.show("sync", Shows::BehindTheArrow);
        settings.panel.show("vde:bluetooth", Shows::Never);
        vde_words::settle(settings.language);

        let app = SettingsApp {
            page: Page::Panel,
            settings: settings.clone(),
            remembered: remembered(),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(width, 1800);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{name}-settings.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_accessibility_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large-text", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text;
        settings.ease.types_on_the_screen = true;
        settings.ease.clicks_by_resting = true;
        settings.ease.magnifier.shape = MagnifierShape::PartOfTheScreen;
        settings.ease.magnifier.turns_light_to_dark = true;
        settings.ease.hearing.is_mono = true;
        settings.ease.hearing.balance = -25;
        settings.ease.hearing.flash = Flash::Window;
        settings.ease.hearing.notices_stay = true;

        let app = SettingsApp {
            page: Page::Ease,
            settings: settings.clone(),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(1060, if text > 1.0 { 4200 } else { 3000 });

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-settings-accessibility.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_mouse_with_a_tablet_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let plugged = |name: &str, kind| PluggedIn {
        name: name.to_owned(),
        kind,
        feels_pressure: kind != InputKind::Touchscreen,
        pen_buttons: [true, true, true],
    };

    for (look, appearance, text, width) in [
        ("dark", Appearance::Dark, 1.0, 1060),
        ("light", Appearance::Light, 1.0, 1060),
        ("large-text", Appearance::Dark, 1.5, 1060),
        ("narrow", Appearance::Dark, 1.0, 640),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text;
        settings.tablets.insert(
            "Wacom Intuos Pro M Pen".to_owned(),
            DrawingTablet {
                keeps_its_proportions: true,
                lower_button: PenButton::MiddleClick,
                ..DrawingTablet::default()
            },
        );

        let app = SettingsApp {
            page: Page::Pointing,
            settings: settings.clone(),
            plugged_in: vec![
                plugged("SYNA30B4:00 Touchpad", InputKind::Touchpad),
                plugged("Wacom Intuos Pro M Pen", InputKind::PenTablet),
                plugged(
                    "HUION Huion Tablet with a very long name that goes on and on Pen",
                    InputKind::PenDisplay,
                ),
                plugged("ELAN2514:00 04F3:2BCE", InputKind::Touchscreen),
            ],
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(app, &settings, measure);

        window.is_sized(width, if text > 1.0 { 4200 } else { 3000 });

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-settings-pointing.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

fn over_the_air() -> InUse {
    let mut used = InUse::unknown(
        "Maple Street",
        Through::Air {
            strength: 82,
            security: Security::Wpa3,
            band: Some(Band::Five),
        },
    );

    used.kilobits_a_second = Some(866_000);
    used.v4 = "192.168.1.24".parse().ok();
    used.v6 = "fd00::24".parse().ok();
    used.dns = "192.168.1.1".parse().into_iter().collect();
    used
}

fn by_cable() -> InUse {
    let mut used = InUse::unknown("Ethernet", Through::Cable);

    used.kilobits_a_second = Some(1_000_000);
    used.v4 = "192.168.1.30".parse().ok();
    used
}

fn around() -> Around {
    let mut cable = by_cable();

    cable.reaches_the_internet = false;

    Around {
        has_an_antenna: true,
        is_on: true,
        takes_openvpn: true,
        networks: vec![
            Nearby::known("Attic", 88, Lock::Password),
            Nearby::known("Maple Street 2.4", 71, Lock::Password),
            Nearby::unknown("Birch and Sons", 62, Lock::Password),
            Nearby::unknown(
                "Guest of the café on the corner with a long name",
                44,
                Lock::Open,
            ),
            Nearby::unknown("eduroam", 31, Lock::Account),
            Nearby::unknown("Research lab", 24, Lock::StrongAccount),
            Nearby::unknown("Old printer", 20, Lock::Other),
        ],
        cabled: Vec::new(),
        tunnels: vec![a_tunnel("Office"), Tunnel::unknown("Home server")],
        saved: vec![
            Saved::unknown("Maple Street", Medium::Wireless, true),
            Saved::unknown("Wired connection 1", Medium::Wired, false),
            Saved::unknown("Station", Medium::Wireless, false),
        ],
        in_use: vec![over_the_air(), cable],
        ..Around::default()
    }
}

fn by_cable_only() -> Around {
    Around {
        in_use: vec![by_cable()],
        ..around()
    }
}

fn hears(around: Around) -> Vec<Message> {
    vec![Message::Network(Asked::Heard(Some(around)))]
}

fn a_tunnel(name: &str) -> Tunnel {
    let mut tunnel = Tunnel::unknown(name);

    tunnel.is_wireguard = true;
    tunnel
}

fn used(name: &str, change: impl FnOnce(&mut Tunnel)) -> Tunnel {
    let mut tunnel = a_tunnel(name);

    tunnel.takes_everything = true;
    change(&mut tunnel);
    tunnel
}

fn felt(name: &str, answer: TunnelAnswer) -> Message {
    let pulse = Pulse {
        answer,
        all: match answer {
            TunnelAnswer::NeverAnswered => Counts {
                received: 0,
                sent: 1_480,
            },
            _ => Counts {
                received: 1_284_000_000,
                sent: 96_300_000,
            },
        },
        a_second: match answer {
            TunnelAnswer::Works => Counts {
                received: 2_400_000,
                sent: 118_000,
            },
            _ => Counts::default(),
        },
        open_for: Some(Duration::from_secs(9_240)),
    };

    Message::Network(Asked::Felt([(name.to_owned(), pulse)].into()))
}

fn stands(answer: TunnelAnswer, blocks: bool) -> Vec<Message> {
    let office = used("Office", |tunnel| {
        tunnel.is_open = true;
        tunnel.by_itself = true;
        tunnel.block = blocks.then(|| Block::unknown(true, true));
    });
    let mut said = hears(Around {
        tunnels: vec![office],
        ..around()
    });

    said.push(felt("Office", answer));
    said
}

fn blocking_tunnel(blocks: bool) -> Networks {
    let mut read = KeptTunnel::unknown(
        "Office",
        Address::read("10.8.0.2/32").into_iter().collect(),
        vec!["10.8.0.1".parse().unwrap()],
        vec![KeptPeer {
            public_key: "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=".to_owned(),
            endpoint: "vpn.example.com:51820".to_owned(),
            allowed: vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()],
            keepalive: 0,
            has_a_preshared_key: false,
        }],
    );

    read.takes_everything = true;
    read.ways = Ways {
        by_itself: blocks,
        blocks,
        lets_the_house_through: true,
        ..Ways::default()
    };
    Networks::changing(Changing::showing(a_tunnel("Office"), read))
}

fn kept_tunnel() -> Networks {
    let peer = |public_key: &str, endpoint: &str, has_a_preshared_key| KeptPeer {
        public_key: public_key.to_owned(),
        endpoint: endpoint.to_owned(),
        allowed: vec!["10.8.0.0/24".to_owned()],
        keepalive: 25,
        has_a_preshared_key,
    };
    let read = KeptTunnel::unknown(
        "Office",
        Address::read("10.8.0.2/32").into_iter().collect(),
        vec!["10.8.0.1".parse().unwrap()],
        vec![
            peer(
                "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=",
                "vpn.example.com:51820",
                true,
            ),
            peer(
                "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=",
                "backup.example.com:51820",
                false,
            ),
        ],
    );

    Networks::changing(Changing::showing(a_tunnel("Office"), read))
}

fn kept_open_vpn() -> Networks {
    let mut tunnel = Tunnel::unknown("Studio Nordlicht");
    let mut read = KeptOpenVpn::unknown(
        "Studio Nordlicht",
        vec![
            "vpn.studio-nordlicht.example".to_owned(),
            "backup.studio-nordlicht.example".to_owned(),
        ],
    );

    tunnel.is_openvpn = true;
    read.port = 443;
    read.is_over_tcp = true;
    read.wants_a_name = true;
    read.username = "nora".to_owned();
    read.keeps_the_password = true;
    Networks::changing_open_vpn(openvpn_page::Changing::showing(tunnel, read))
}

fn of_the_tunnel(asked: tunnel::Asked) -> Message {
    Message::Networks(networks::Asked::Tunnel(asked))
}

fn of_the_open_vpn(asked: openvpn_page::Asked) -> Message {
    Message::Networks(networks::Asked::OpenVpnTunnel(asked))
}

fn profile() -> Profile {
    Profile {
        saved: Saved::unknown("Maple Street", Medium::Wireless, true),
        values: Values {
            joins_by_itself: true,
            proxy: Proxy::Pac("http://proxy.example/wpad.dat".to_owned()),
            v4: Family {
                method: Method::Fixed,
                address: Address::read("192.168.1.40/24"),
                gateway: "192.168.1.1".parse().ok(),
                other_addresses: Address::read("192.168.1.41/24").into_iter().collect(),
            },
            dns: vec!["9.9.9.9".to_owned(), "2620:fe::fe".to_owned()],
            ..Values::default()
        },
    }
}

fn as_it_comes() -> Profile {
    Profile {
        values: Values {
            joins_by_itself: true,
            ..Values::default()
        },
        ..profile()
    }
}

fn wireguard() -> WireGuard {
    let text = "[Interface]\n\
                PrivateKey = dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=\n\
                Address = 10.8.0.2/32\nDNS = 10.8.0.1, corp.example\nPostUp = iptables -A x\n\
                [Peer]\nPublicKey = 3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=\n\
                AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\n";

    WireGuard::parsed("Office", text).unwrap()
}

fn openvpn() -> OpenVpn {
    let text = "client\nproto tcp\nremote vpn.studio-nordlicht.example 443\n\
                remote backup.studio-nordlicht.example 443\nauth-user-pass\n\
                script-security 2\nup /etc/openvpn/update-resolv-conf\nsndbuf 393216\n\
                dhcp-option DNS 10.0.0.1\n<ca>\nCERTIFICATE\n</ca>\n";

    OpenVpn::parsed("Studio Nordlicht", text, Path::new("/nowhere")).unwrap()
}

fn typed(field: Field, text: &str) -> Message {
    Message::Network(Asked::Told(Told::Typed(field, text.to_owned())))
}

fn a_vpn_line(line: VpnLine, text: &str) -> Message {
    Message::Networks(networks::Asked::TypedVpn(line, text.to_owned()))
}

pub struct Drawing(pub SettingsApp);

impl App for Drawing {
    type Message = Message;

    fn title(&self) -> String {
        self.0.title()
    }

    fn icon(&self) -> Option<Picture> {
        self.0.icon()
    }

    fn appearance(&self) -> Option<Appearance> {
        self.0.appearance()
    }

    fn view(&self) -> Element<Message> {
        self.0.view()
    }

    fn leaf(&self, name: &str) -> Option<vde_toolkit::Leaf<Message>> {
        self.0.leaf(name)
    }

    fn is_a_list(&self, leaf: &str) -> bool {
        self.0.is_a_list(leaf)
    }

    fn theme(&self, desktop: Theme) -> Theme {
        self.0.theme(desktop)
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        self.0.is_fitted(width, height)
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        self.0.dialog()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.0.update(message, desk);
    }

    fn comes_into_sight(&mut self, is_in_sight: bool, desk: &mut Desk<Message>) {
        self.0.comes_into_sight(is_in_sight, desk);
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.0.asked_to_close(desk);
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        self.0.hears(input, whole, measure, desk)
    }
}

const HEADSET: &str = "AC:12:2F:6B:00:01";

fn a_device(index: u32, id: &str, name: &str, share: f32) -> Device {
    Device {
        index,
        id: id.to_owned(),
        name: name.to_owned(),
        share,
        ..Device::default()
    }
}

fn the_headset(battery: Option<u8>) -> Peer {
    let mut peer = Peer::unknown("Aurora headphones", Headphones, HEADSET);

    peer.battery = battery;
    peer.is_joined = battery.is_some();
    peer
}

fn heard_sound() -> Sound {
    let player = |index, program: &str, share| Player {
        index,
        program: program.to_owned(),
        output: 1,
        share,
        ..Player::default()
    };
    let way = |id: &str, name: &str, is_taken| Way {
        id: id.to_owned(),
        name: name.to_owned(),
        is_taken,
    };

    Sound {
        outputs: vec![
            Device {
                is_chosen: true,
                ..a_device(1, "usb", "Studio DAC", 0.6)
            },
            a_device(2, "screen", "Living room screen", 0.4),
        ],
        inputs: vec![
            Device {
                is_chosen: true,
                ..a_device(3, "microphone", "Podcast microphone", 0.72)
            },
            a_device(4, "camera", "Webcam", 0.5),
        ],
        players: vec![
            player(9, "jukebox", 0.62),
            player(10, "Films", 0.8),
            player(11, "Parley", 1.0),
            player(12, "Arcade with a very long name", 0.45),
        ],
        cards: vec![Card {
            index: 5,
            id: "alsa_card.dac".to_owned(),
            name: "Studio DAC".to_owned(),
            ways: vec![
                way("output:analog-stereo", "Analog Stereo Output", true),
                way("off", "Off", false),
            ],
        }],
        ..Sound::default()
    }
}

fn sound_of_the_headset() -> Sound {
    let mut sound = heard_sound();
    let way = |id: &str, is_taken| Way {
        id: id.to_owned(),
        name: id.to_owned(),
        is_taken,
    };

    sound.outputs[0].is_chosen = false;
    sound.outputs.insert(
        0,
        Device {
            is_chosen: true,
            wireless_at: Some(HEADSET.to_owned()),
            card: Some(6),
            ..a_device(7, "bluez_output.headset", "Aurora headphones", 0.45)
        },
    );
    sound.cards.push(Card {
        index: 6,
        id: "headphones".to_owned(),
        name: "Aurora headphones".to_owned(),
        ways: vec![
            way("a2dp-sink", true),
            way("headset-head-unit", false),
            way("off", false),
        ],
    });
    sound
}

fn quiet_sound() -> Sound {
    let mut sound = heard_sound();

    sound.outputs[0].is_muted = true;
    sound.inputs.clear();
    sound.players.clear();
    sound
}

fn with_a_long_name() -> Sound {
    let mut sound = heard_sound();

    sound.inputs[0].name =
        "Conference microphone with a rather long name from the office".to_owned();
    sound
}

fn tuned() -> Tuned {
    let shape = |depth, rate| {
        Some(Shape {
            depth: Some(depth),
            rate,
        })
    };
    let jack = |name: &str, title: &str, is_input, rate| Jack {
        name: name.to_owned(),
        title: title.to_owned(),
        is_input,
        depths: vec![Depth::Sixteen, Depth::TwentyFour, Depth::ThirtyTwo],
        rates: vec![44_100, 48_000, 88_200, 96_000],
        now: shape(Depth::ThirtyTwo, rate),
    };
    let sounding = |id, program: &str, now, played_at| Sounding {
        id,
        program: program.to_owned(),
        called: vec![program.to_owned()],
        now,
        played_at: Some(played_at),
        is_recording: false,
    };

    Tuned {
        rate: 48_000,
        usual_rates: vec![48_000],
        rates: SoundSettings::RATES.into(),
        jacks: vec![
            jack("usb", "Studio DAC", false, 48_000),
            jack(
                "microphone",
                "Microphone with a rather long name",
                true,
                48_000,
            ),
        ],
        wireless: vec![Wireless {
            usual: Some(Codec::Aac),
            name: "headphones".to_owned(),
            title: "Headphones".to_owned(),
            codecs: vec![Codec::Sbc, Codec::SbcXq, Codec::Aac, Codec::Ldac],
            now: Some(Codec::Aac),
        }],
        sounding: vec![
            sounding(1, "jukebox", shape(Depth::Sixteen, 44_100), 48_000),
            sounding(2, "Films", shape(Depth::Float, 48_000), 48_000),
        ],
    }
}

fn set_apart(settings: &mut Settings) {
    settings.sound.rates = vec![44_100, 48_000, 96_000];
    settings.sound.buffer = Some(128);
    settings.sound.resampling = Some(Resampling::Best);
    settings.sound.devices.insert(
        "usb".to_owned(),
        DeviceSound {
            pause_when_taken_out: None,
            bits: Some(Depth::TwentyFour),
            rate: None,
            codec: None,
        },
    );
    settings.sound.programs.insert(
        "org.example.Jukebox".to_owned(),
        ProgramSound {
            heard_as: vec!["jukebox".to_owned()],
            rate: Some(88_200),
            resampling: None,
            buffer: Some(1024),
        },
    );
}

struct SoundScene {
    name: &'static str,
    sound: Option<Sound>,
    headset: Peer,
    quality: fn() -> Quality,
}

fn sound_scenes() -> Vec<SoundScene> {
    let scene = |name, sound, headset, quality| SoundScene {
        name,
        sound,
        headset,
        quality,
    };
    let (away, here) = (the_headset(None), the_headset(Some(64)));

    vec![
        scene("page", Some(heard_sound()), away.clone(), Quality::default),
        scene("device", Some(with_a_long_name()), away.clone(), || {
            Quality::showing(tuned(), false, Some(Unfolded::Device("usb".to_owned())))
        }),
        scene("other-device", Some(heard_sound()), away.clone(), || {
            Quality::showing(tuned(), false, Some(Unfolded::Device("screen".to_owned())))
        }),
        scene("app", Some(heard_sound()), away.clone(), || {
            Quality::showing(tuned(), false, Some(Unfolded::Player(9)))
        }),
        scene(
            "changing-over",
            Some(heard_sound()),
            away.clone(),
            Quality::default,
        ),
        scene("bluetooth-off", Some(heard_sound()), away.clone(), || {
            Quality::showing(
                tuned(),
                false,
                Some(Unfolded::Peer("Aurora headphones".to_owned())),
            )
        }),
        scene("headset", Some(sound_of_the_headset()), here, || {
            Quality::showing(
                tuned(),
                false,
                Some(Unfolded::Device("bluez_output.headset".to_owned())),
            )
        }),
        scene("quiet", Some(quiet_sound()), away.clone(), Quality::default),
        scene("no-service", None, away.clone(), Quality::default),
        scene("quality", Some(heard_sound()), away, || {
            Quality::showing(
                tuned(),
                true,
                Some(Unfolded::Program("org.example.Jukebox".to_owned())),
            )
        }),
    ]
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_sound_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let jukebox = Entry {
        id: "org.example.Jukebox".to_owned(),
        name: "Jukebox".to_owned(),
        about: String::new(),
        kind: Kind::Other,
        group: Group::default(),
        icon: None,
        window: None,
        command: "jukebox".to_owned(),
        folder: None,
        needs: None,
        is_in_a_terminal: false,
        opens: Vec::new(),
        actions: Vec::new(),
    };

    for (look, appearance, language, width, text) in [
        ("dark", Appearance::Dark, Language::English, 1060, 1.0),
        ("light", Appearance::Light, Language::English, 1060, 1.0),
        (
            "right-to-left",
            Appearance::Dark,
            Language::Arabic,
            1060,
            1.0,
        ),
        ("narrow", Appearance::Dark, Language::English, 620, 1.0),
        ("large", Appearance::Dark, Language::English, 1060, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        settings.text.size = text;
        set_apart(&mut settings);
        vde_words::settle(settings.language);

        for scene in sound_scenes() {
            let mut app = SettingsApp {
                page: Page::Sound,
                settings: settings.clone(),
                quality: (scene.quality)(),
                levels: Levels::showing(0.48, 0.34),
                ..SettingsApp::default()
            };
            let peer = scene.headset;
            let mut bluetooth = Bluetooth::default();
            let wanted = (scene.name == "changing-over").then_some(&peer);

            bluetooth.is_on = scene.name != "bluetooth-off";
            bluetooth.peers = vec![peer.clone()];
            app.shortcuts.programs = vec![jukebox.clone()];
            app.connections.see_the_headphones(bluetooth, wanted);
            app.connections.hear(Heard::Sound(scene.sound));

            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(width, if scene.name == "quality" { 1500 } else { 1000 });
            window.waits(std::time::Duration::from_secs(2));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-sound-{}.png", scene.name));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_bluetooth_is_drawn_with_headphones_that_tell_of_themselves() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let charge = |part, share, is_charging, place| Charge {
        part,
        share,
        is_charging,
        place,
    };
    let mut worn = Peer::unknown("AirPods Pro", Headphones, HEADSET);
    let mut bluetooth = Bluetooth::default();

    worn.is_joined = true;
    worn.buds = Some(Buds {
        charges: vec![
            charge(BudPart::Left, 90, false, Some(BudPlace::InEar)),
            charge(BudPart::Right, 85, true, Some(BudPlace::InCase)),
            charge(BudPart::Case, 60, false, None),
        ],
        mode: Some(ListeningMode::Transparency),
        modes: ListeningMode::ALL.to_vec(),
        controls: HeadphoneControls {
            adaptive_strength: Some(60),
            conversation_awareness: Some(true),
            one_bud_cancelling: Some(false),
            off_allowed: Some(true),
            long_press: Some(vec![
                ListeningMode::NoiseCancellation,
                ListeningMode::Transparency,
            ]),
            adapting_volume: Some(false),
        },
        is_speaking: false,
    });
    bluetooth.is_on = true;
    bluetooth.peers = vec![worn, the_headset(None)];

    let away = the_headset(None);
    let fault = PeerFault::OutOfReach {
        name: away.name.clone(),
    };

    for (look, appearance, width, text) in [
        ("dark", Appearance::Dark, 1060, 1.0),
        ("light", Appearance::Light, 1060, 1.0),
        ("narrow", Appearance::Dark, 620, 1.0),
        ("large", Appearance::Dark, 760, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.text.size = text;
        vde_words::settle(settings.language);

        let mut app = SettingsApp {
            page: Page::Bluetooth,
            settings: settings.clone(),
            ..SettingsApp::default()
        };

        app.connections.see_the_headphones(bluetooth.clone(), None);
        app.connections
            .of_bluetooth(bluetooth::Asked::Heard(BluetoothTold::Ended(
                away.clone(),
                Some(fault.clone()),
            )));

        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(width, 1300);
        window.waits(std::time::Duration::from_secs(2));

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-bluetooth-headphones.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

fn refused(name: &str, lock: Lock, account: Option<&str>) -> Vec<Message> {
    let nearby = Nearby::unknown(name, 71, lock);
    let name = nearby.name.clone();
    let why = match account {
        Some(identity) => NotJoined::AccountTurnedAway {
            name,
            identity: identity.to_owned(),
        },
        None => NotJoined::TurnedAway { name },
    };

    vec![
        Message::Network(Asked::Ended(Ending::TurnedAway {
            nearby: Box::new(nearby),
            account: account.map(str::to_owned),
            why: why.to_string(),
        })),
        Message::Network(Asked::Typed(Secret::of("a password"))),
    ]
}

type Scene = (&'static str, fn() -> Vec<Message>, Option<fn() -> Networks>);

fn scenes() -> Vec<Scene> {
    vec![
        ("page", Vec::new, None),
        (
            "off",
            || {
                hears(Around {
                    is_on: false,
                    networks: Vec::new(),
                    ..by_cable_only()
                })
            },
            None,
        ),
        (
            "turning-on",
            || {
                hears(Around {
                    networks: Vec::new(),
                    ..by_cable_only()
                })
            },
            None,
        ),
        (
            "wished",
            || {
                hears(Around {
                    is_on: false,
                    networks: Vec::new(),
                    ..by_cable_only()
                })
            },
            None,
        ),
        (
            "wished-failed",
            || {
                let mut said = hears(Around {
                    is_on: false,
                    networks: Vec::new(),
                    ..by_cable_only()
                });

                said.push(Message::Network(Asked::NotTurned(
                    1,
                    "Wi-Fi is not responding. Try again.".to_owned(),
                )));
                said
            },
            None,
        ),
        (
            "no-adapter",
            || {
                hears(Around {
                    has_an_antenna: false,
                    is_on: false,
                    networks: Vec::new(),
                    ..by_cable_only()
                })
            },
            None,
        ),
        (
            "nothing",
            || {
                hears(Around {
                    has_an_antenna: false,
                    is_on: false,
                    networks: Vec::new(),
                    tunnels: Vec::new(),
                    saved: Vec::new(),
                    in_use: Vec::new(),
                    ..around()
                })
            },
            None,
        ),
        (
            "cable-waits",
            || {
                hears(Around {
                    cabled: vec![Nearby::by_cable("Desk")],
                    in_use: Vec::new(),
                    ..around()
                })
            },
            None,
        ),
        (
            "password",
            || {
                vec![Message::Network(Asked::Join(Box::new(Nearby::unknown(
                    "Birch and Sons",
                    62,
                    Lock::Password,
                ))))]
            },
            None,
        ),
        (
            "no-service",
            || vec![Message::Heard(Heard::Network(None))],
            None,
        ),
        (
            "saved-networks",
            || {
                vec![Message::Networks(networks::Asked::Go(
                    networks::Place::Saved,
                ))]
            },
            None,
        ),
        (
            "details",
            Vec::new,
            Some(|| Networks::showing(as_it_comes(), false)),
        ),
        (
            "password-again",
            || refused("Birch and Sons", Lock::Password, None),
            None,
        ),
        (
            "account-again",
            || refused("eduroam", Lock::Account, Some("a.person@example.edu")),
            None,
        ),
        (
            "hidden",
            || {
                vec![
                    Message::Network(Asked::JoinHidden),
                    typed(Field::Name, "Cellar"),
                    Message::Network(Asked::Told(Told::Password(Secret::of("a password")))),
                ]
            },
            None,
        ),
        (
            "hidden-long-keys",
            || {
                vec![
                    Message::Network(Asked::JoinHidden),
                    typed(Field::Name, "Vault"),
                    Message::Network(Asked::Told(Told::Kind(Secured::AccountWithLongKeys))),
                    typed(Field::Identity, "a.person@example.edu"),
                ]
            },
            None,
        ),
        (
            "connecting",
            || {
                let mut birch = Nearby::known("Birch and Sons", 62, Lock::Password);

                birch.is_joining = true;
                hears(Around {
                    networks: vec![birch],
                    ..by_cable_only()
                })
            },
            None,
        ),
        (
            "account",
            || {
                vec![
                    Message::Network(Asked::Join(Box::new(Nearby::unknown(
                        "eduroam",
                        71,
                        Lock::Account,
                    )))),
                    typed(Field::Identity, "a.person@example.edu"),
                    Message::Network(Asked::Told(Told::ShowMore(true))),
                ]
            },
            None,
        ),
        (
            "certificate",
            || {
                vec![
                    Message::Network(Asked::Join(Box::new(Nearby::unknown(
                        "Research lab",
                        62,
                        Lock::StrongAccount,
                    )))),
                    typed(Field::Identity, "a.person@example.edu"),
                    typed(Field::Certificate, "/home/nora/lab/nora.pem"),
                    Message::Network(Asked::Told(Told::ShowMore(true))),
                ]
            },
            None,
        ),
        (
            "account-unchecked",
            || {
                vec![
                    Message::Network(Asked::Join(Box::new(Nearby::unknown(
                        "eduroam",
                        71,
                        Lock::Account,
                    )))),
                    typed(Field::Identity, "person"),
                    Message::Network(Asked::Told(Told::ShowMore(true))),
                    Message::Network(Asked::Told(Told::Unchecked(true))),
                ]
            },
            None,
        ),
        (
            "saved",
            Vec::new,
            Some(|| Networks::showing(profile(), true)),
        ),
        (
            "saved-wrong",
            || {
                vec![
                    Message::Networks(networks::Asked::Typed(
                        networks::Line::Prefix(networks::Of::V4),
                        "40".to_owned(),
                    )),
                    Message::Networks(networks::Asked::Typed(
                        networks::Line::Dns,
                        "9.9.9.9, quad".to_owned(),
                    )),
                ]
            },
            Some(|| Networks::showing(profile(), false)),
        ),
    ]
}

fn scenes_of_the_vpn() -> Vec<Scene> {
    vec![
        ("wished-tunnel", Vec::new, None),
        (
            "wished-tunnel-failed",
            || {
                vec![Message::Network(Asked::TunnelNotTurned(
                    "Office".to_owned(),
                    1,
                ))]
            },
            None,
        ),
        ("tunnels", Vec::new, None),
        (
            "no-tunnels",
            || {
                hears(Around {
                    tunnels: Vec::new(),
                    ..around()
                })
            },
            None,
        ),
        (
            "tunnel-waits",
            || {
                let mut office = Tunnel::unknown("Office");

                office.is_opening = true;
                office.waits_for_the_person = true;

                hears(Around {
                    tunnels: vec![office],
                    ..around()
                })
            },
            None,
        ),
        ("tunnel", Vec::new, Some(kept_tunnel)),
        ("openvpn", Vec::new, Some(kept_open_vpn)),
        (
            "openvpn-wrong",
            || {
                vec![
                    of_the_open_vpn(openvpn_page::Asked::Typed(
                        openvpn_page::Line::Port,
                        "70000".to_owned(),
                    )),
                    of_the_open_vpn(openvpn_page::Asked::AskEachTime(true)),
                ]
            },
            Some(kept_open_vpn),
        ),
        (
            "tunnel-wrong",
            || {
                vec![
                    of_the_tunnel(tunnel::Asked::MakeAKey),
                    of_the_tunnel(tunnel::Asked::Typed(
                        tunnel::Line::Endpoint(0),
                        "vpn.example.com".to_owned(),
                    )),
                    of_the_tunnel(tunnel::Asked::TheKey(
                        0,
                        Err("Permission denied".to_owned()),
                    )),
                ]
            },
            Some(kept_tunnel),
        ),
        (
            "vpn-file",
            || {
                vec![Message::Networks(networks::Asked::ReadVpn(Box::new(Ok(
                    VpnFile::WireGuard(wireguard()),
                ))))]
            },
            None,
        ),
        (
            "vpn-openvpn",
            || {
                vec![
                    Message::Networks(networks::Asked::ReadVpn(Box::new(Ok(VpnFile::OpenVpn(
                        openvpn(),
                    ))))),
                    a_vpn_line(VpnLine::Username, "nora"),
                ]
            },
            None,
        ),
        (
            "vpn-by-hand",
            || {
                vec![
                    Message::Networks(networks::Asked::AddByHand),
                    a_vpn_line(VpnLine::Name, "Office"),
                    Message::Networks(networks::Asked::MakeAKey),
                    a_vpn_line(VpnLine::Addresses, "10.0.0.2/32"),
                    a_vpn_line(VpnLine::Endpoint, "vpn.example.com"),
                ]
            },
            None,
        ),
        (
            "many",
            || {
                let (name, in_arabic) = (
                    "Regional office of the harbour authority, warehouse 14",
                    "مكتب الميناء",
                );
                let mut all = vec![
                    used(name, |_| {}),
                    used("Home server", |tunnel| tunnel.by_itself = true),
                    used(in_arabic, |_| {}),
                    used("Lab", |_| {}),
                    used("Cabin", |_| {}),
                ];

                all[1].is_open = true;
                all[1].block = Some(Block::unknown(true, true));

                let mut studio = Tunnel::unknown("Studio Nordlicht, files and printers only");

                studio.is_openvpn = true;
                all.push(studio);

                let mut said = hears(Around {
                    tunnels: all,
                    ..around()
                });

                said.push(felt("Home server", TunnelAnswer::Works));
                said
            },
            None,
        ),
        (
            "silent",
            || stands(TunnelAnswer::StoppedAnswering, false),
            None,
        ),
        (
            "left-over",
            || {
                hears(Around {
                    left_over: vec![LeftOver::unknown("Office")],
                    ..around()
                })
            },
            None,
        ),
        (
            "open",
            || stands(TunnelAnswer::Works, true),
            Some(|| blocking_tunnel(true)),
        ),
        (
            "open-silent",
            || stands(TunnelAnswer::NeverAnswered, true),
            Some(|| blocking_tunnel(true)),
        ),
        (
            "open-off",
            || {
                hears(Around {
                    tunnels: vec![used("Office", |_| {})],
                    ..around()
                })
            },
            Some(|| blocking_tunnel(false)),
        ),
        (
            "open-code",
            || {
                let picture = vde_core::Secret::of(wireguard().written().reveal());

                vec![Message::Networks(networks::Asked::Shown(
                    0,
                    Ok(networks::qr::drawn(&picture)),
                ))]
            },
            Some(|| blocking_tunnel(true)),
        ),
    ]
}

fn is_drawn_in_every_look((page, called): (Page, &str), scenes: fn() -> Vec<Scene>) {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, language, width) in [
        ("dark", Appearance::Dark, Language::English, 1060),
        ("light", Appearance::Light, Language::English, 1060),
        ("right-to-left", Appearance::Dark, Language::Arabic, 1060),
        ("narrow", Appearance::Dark, Language::English, 620),
    ] {
        let settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        for (scene, messages, networks) in scenes() {
            let mut app = SettingsApp {
                page,
                settings: settings.clone(),
                networks: networks.map(|made| made()).unwrap_or_default(),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

            let waits_for_the_wifi = ["wished", "wished-failed"].contains(&scene);

            if scene.starts_with("wished") {
                app.connections.wish(true, "Office");
            }

            let mut window = Offscreen::of(Drawing(app), &settings, measure);
            let height = match scene {
                _ if scene.starts_with("vpn") => 900,
                _ if scene.starts_with("tunnel") || scene.starts_with("open") => 2000,
                _ => 1500,
            };

            window.is_sized(width, height);
            window.says(Message::Heard(Heard::Network(Some(Network {
                link: Link::Wireless { strength: 88 },
                name: "Maple Street".to_owned(),
                reaches_the_internet: true,
                radios: Radios {
                    wifi: Some(!waits_for_the_wifi),
                    broadband: None,
                },
            }))));

            if !waits_for_the_wifi {
                window.says(Message::Network(Asked::Heard(Some(around()))));
            }

            for message in messages() {
                window.says(message);
            }

            window.waits(Duration::from_secs(2));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-{called}-{scene}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_network_is_drawn_in_every_look() {
    is_drawn_in_every_look((Page::Network, "network"), scenes);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_vpn_is_drawn_in_every_look() {
    is_drawn_in_every_look((Page::Vpn, "vpn"), scenes_of_the_vpn);
}

fn a_city() -> Option<Place> {
    Place::of_the_zone("Europe/Lisbon")
}

fn appearance_of(settings: &Settings, part: Part) -> SettingsApp {
    let mut app = SettingsApp {
        page: Page::Appearance,
        parts: Parts::showing(part),
        place: a_city(),
        settings: settings.clone(),
        ..SettingsApp::default()
    };

    app.screens.here = Vec::new();
    app.choices.usual_font = "Inter".to_owned();
    app.choices.usual_fixed_font = "JetBrains Mono".to_owned();
    app.choices.usual_pointer = "VDE".to_owned();
    app.choices.icon_themes = ["Papirus", "Qogir", "breeze"].map(str::to_owned).into();

    for (theme, shades) in [
        (
            "Papirus",
            [[0x7e, 0x57, 0xc2], [0xf5, 0x7c, 0x00], [0x1a, 0x53, 0xa8]],
        ),
        (
            "Qogir",
            [[0x6c, 0xa4, 0xe8], [0xe6, 0x4a, 0x19], [0x45, 0x45, 0x48]],
        ),
        (
            "breeze",
            [[0x3d, 0xae, 0xe9], [0xf0, 0xf0, 0xf2], [0x1d, 0x99, 0xf3]],
        ),
    ] {
        let mut pictures: Vec<Picture> = shades.into_iter().map(square).collect();

        pictures.push(square([0xf2, 0xa9, 0x3b]));
        app.packs.learn(theme.to_owned(), pictures);
    }

    app
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_appearance_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, language, (width, height), text) in [
        (
            "dark",
            Appearance::Dark,
            Language::English,
            (1060, 760),
            1.0,
        ),
        (
            "light",
            Appearance::Light,
            Language::English,
            (1060, 760),
            1.0,
        ),
        (
            "right-to-left",
            Appearance::Dark,
            Language::Arabic,
            (1060, 760),
            1.0,
        ),
        (
            "narrow",
            Appearance::Dark,
            Language::English,
            (640, 1300),
            1.0,
        ),
        (
            "narrow-light",
            Appearance::Light,
            Language::English,
            (640, 1300),
            1.0,
        ),
        (
            "large",
            Appearance::Dark,
            Language::English,
            (1060, 1100),
            1.5,
        ),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        settings.text.size = text;
        vde_words::settle(settings.language);

        let now = jiff::ZonedDateTime::now();
        let is_light = appearance == Appearance::Light;

        let hours = |follows, when| {
            let mut settings = settings.clone();

            settings.day.follows = follows;
            settings.day.when = when;

            if follows && vde_dates::is_light_at(&settings.day, a_city().as_ref(), &now) != is_light
            {
                let this_hour = OfDay::at(now.hour().unsigned_abs().into(), 0);

                if is_light {
                    settings.day.light_from = this_hour;
                } else {
                    settings.day.dark_from = this_hour;
                }
            }

            settings
        };

        let mut two_screens = hours(true, Turns::Times);

        two_screens.wallpaper.screens = ["DP-1", "HDMI-A-1"]
            .map(|name| (name.to_owned(), ScreenWallpaper::default()))
            .into();

        for (scene, part, settings) in [
            ("chosen-hours", Part::Theme, hours(true, Turns::Times)),
            ("two-screens", Part::Wallpaper, two_screens),
            ("with-the-sun", Part::Theme, hours(true, Turns::Sun)),
            ("never", Part::Theme, hours(false, Turns::Times)),
            ("text", Part::Text, settings.clone()),
            ("glass", Part::Blur, settings.clone()),
            ("icons", Part::IconsAndPointer, settings.clone()),
        ] {
            let mut app = appearance_of(&settings, part);

            let takes_its_time = matches!(part, Part::Theme | Part::Wallpaper);

            if takes_its_time {
                app.walls.look(&settings, None, &Desk::default().post());
                thread::sleep(Duration::from_millis(1500));
            }

            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(width, height);
            window.says(Message::Ready);
            window.waits(Duration::from_millis(if takes_its_time {
                2000
            } else {
                400
            }));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-appearance-{scene}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
fn every_page_is_reached_by_keys_alone_and_nothing_on_it_is_without_words() {
    let mut settings = Settings::default();

    settings.day.follows = true;
    settings.notifications.quiet_hours.is_on = true;

    let parts = Page::all().flat_map(|page| {
        let parts = Part::of(page, &SettingsApp::default());

        if parts.is_empty() {
            vec![(page, None)]
        } else {
            parts.into_iter().map(|part| (page, Some(part))).collect()
        }
    });

    for (page, part) in parts {
        let app = SettingsApp {
            page,
            parts: part.map(Parts::showing).unwrap_or_default(),
            settings: settings.clone(),
            ..SettingsApp::default()
        };
        let measure = vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1100, 2400);

        let exceptions = [
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Backsp…",
                reason: "decorative miniature keyboard diagram keycap bounded by key width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Sup…",
                reason: "decorative miniature keyboard diagram keycap bounded by key width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Right-cli…",
                reason: "decorative miniature touchpad diagram caption bounded by pad width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::LowContrast,
                words: "Docu…",
                reason: "miniature Light/Dark theme preview cards intentionally render normal-theme colours even under High Contrast",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Docume…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Downlo…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Ferry to the …",
                reason: "decorative font-specimen preview text bounded by specimen card at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: " tide(hour: u8) ->…",
                reason: "decorative monospace font-specimen preview code bounded by specimen card at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: " hour { 4 |…",
                reason: "decorative monospace font-specimen preview code bounded by specimen card at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::SmallTarget,
                words: "Pinned",
                reason: "scaled-down Start menu model preview item; real Start menu uses 32px rows and full-size controls sit below",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::SmallTarget,
                words: "All apps",
                reason: "scaled-down Start menu model preview item; real Start menu uses 32px rows and full-size controls sit below",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::SmallTarget,
                words: "Recent files",
                reason: "scaled-down Start menu model preview item; real Start menu uses 32px rows and full-size controls sit below",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::SmallTarget,
                words: "Home",
                reason: "scaled-down Start menu model preview item; real Start menu uses 32px rows and full-size controls sit below",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::SmallTarget,
                words: "Documents",
                reason: "scaled-down Start menu model preview item; real Start menu uses 32px rows and full-size controls sit below",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::SmallTarget,
                words: "Downloads",
                reason: "scaled-down Start menu model preview item; real Start menu uses 32px rows and full-size controls sit below",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "H…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "D…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "P…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "M…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "V…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Ferry ti…",
                reason: "decorative miniature notification preview card bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Your crossing …",
                reason: "decorative miniature notification preview card bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Download…",
                reason: "decorative miniature notification preview card bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Recent fil…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Docu…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Down…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Pict…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
                words: "Vide…",
                reason: "decorative miniature desktop preview sidebar item bounded by preview width at 200% text size",
            },
            vde_toolkit::Exception {
                kind: vde_toolkit::ExceptionKind::ToldByColorAlone,
                words: "Warning indicator",
                reason: "colour-vision filter preview swatch on the Accessibility page intentionally displays raw colour bars",
            },
        ];

        let checked = window.check_with(&exceptions);
        let shown = format!("{} {part:?}", page.id());

        assert!(checked.stops > 20, "{shown}: {checked}");
        assert!(checked.is_clean(), "{shown}:\n{checked}");
    }
}

#[test]
fn phones_and_tunnel_apps_pages_pass_the_window_check() {
    let measure = vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0);
    let mut settings = Settings {
        language: Some(Language::English),
        ..Settings::default()
    };
    let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
    let mut read = KeptTunnel::unknown(
        "Office",
        Address::read("10.8.0.2/32").into_iter().collect(),
        vec!["10.8.0.1".parse().unwrap()],
        vec![KeptPeer {
            public_key: "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=".to_owned(),
            endpoint: "vpn.example.com:51820".to_owned(),
            allowed: vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()],
            keepalive: 25,
            has_a_preshared_key: false,
        }],
    );

    read.uuid = uuid.to_owned();
    read.takes_everything = true;
    read.ways = Ways {
        by_itself: true,
        blocks: true,
        lets_the_house_through: true,
        apps_mode: vde_config::TunnelAppsMode::Only,
    };

    let programs = vec![Entry {
        id: "org.mozilla.firefox".to_owned(),
        name: "Firefox".to_owned(),
        about: "Web browser".to_owned(),
        icon: None,
        window: None,
        command: "/usr/bin/firefox".to_owned(),
        folder: None,
        needs: None,
        is_in_a_terminal: false,
        group: Group::Internet,
        kind: Kind::Other,
        opens: Vec::new(),
        actions: Vec::new(),
    }];

    settings.vpn.tunnels.insert(
        uuid.to_owned(),
        vde_config::TunnelApps {
            mode: vde_config::TunnelAppsMode::Only,
            apps: vec![
                "org.mozilla.firefox".to_owned(),
                "org.old.RemovedApp".to_owned(),
            ],
        },
    );

    let changing = Changing::showing(a_tunnel("Office"), read)
        .with_programs(programs)
        .with_apps_fault(tunnel::AppsFault::Dismissed);
    let tunnel_app = SettingsApp {
        page: Page::Vpn,
        settings: settings.clone(),
        networks: Networks::changing(changing),
        ..SettingsApp::default()
    };
    let mut tunnel_window = Offscreen::of(Drawing(tunnel_app), &settings, measure.clone());

    tunnel_window.is_sized(1060, 1520);

    for said in stands(TunnelAnswer::Works, true) {
        tunnel_window.says(said);
    }

    tunnel_window.check().assert_clean();

    let phone = phone_device(1, "Fairphone 5", true);
    let list_state = vde_phones_client::State {
        devices: vec![phone.clone(), pc_device(2, "Studio Windows PC", true)],
        transfers: vec![sample_transfer(phone.key)],
        ..vde_phones_client::State::default()
    };

    for (scene, open) in [
        ("list", None),
        ("phone", Some(AskedOfPhones::Open(phone.key))),
    ] {
        let stage = PhonesStage::with(PhonesWorld::running(list_state.clone()));
        let mut window =
            PhonesWindow::sized(stage.door(), &settings, measure.clone(), (1060, 1450));

        window.until("loaded", Phones::has_read);

        if let Some(asked) = open {
            window.says(asked);
        }

        let checked = window.shown.check();

        assert!(checked.is_clean(), "phones {scene}:\n{checked}");
    }

    let mut ease_settings = settings;

    ease_settings.ease.types_on_the_screen = true;
    ease_settings.ease.clicks_by_resting = true;

    let ease_app = SettingsApp {
        page: Page::Ease,
        settings: ease_settings.clone(),
        ..SettingsApp::default()
    };
    let mut ease_window = Offscreen::of(Drawing(ease_app), &ease_settings, measure);

    ease_window.is_sized(1060, 1520);
    ease_window.check().assert_clean();
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_screens_is_drawn_with_colour_range() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let mode = ModeHere {
        width: 3840,
        height: 2160,
        millihertz: 60_000,
    };
    let hdmi = Known {
        here: ScreenHere {
            name: "HDMI-A-1".to_owned(),
            model: "Living Room TV".to_owned(),
            modes: vec![mode],
            current: Some(mode),
            is_on: true,
            scale: 1.0,
            ..ScreenHere::default()
        },
        takes_hdr: true,
    };
    let profiles = Folder::new("drawn");

    fs::write(
        profiles.0.join("tv.icc"),
        measured(2.4, Some("Living Room TV, measured in daylight")),
    )
    .unwrap();

    for (name, appearance, language, is_hdr) in [
        ("dark", Appearance::Dark, Language::English, false),
        ("light", Appearance::Light, Language::English, false),
        ("right-to-left", Appearance::Dark, Language::Arabic, false),
        ("light-hdr", Appearance::Light, Language::English, true),
        ("unset", Appearance::Light, Language::English, true),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        settings.screens.insert(
            "HDMI-A-1".to_owned(),
            Screen {
                range: ColourRange::Full,
                is_hdr,
                profile: (name != "unset").then(|| "tv.icc".to_owned()),
                white: (name != "unset").then_some(5000),
                ..Screen::default()
            },
        );
        vde_words::settle(settings.language);

        let mut screens = Screens::with_profiles_in(Some(profiles.0.clone()));

        screens.here = vec![hdmi.clone()];

        let app = SettingsApp {
            page: Page::Screens,
            settings: settings.clone(),
            screens,
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 1500);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{name}-screens-range.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

fn display(
    name: &str,
    model: &str,
    (x, y): (i32, i32),
    (width, height): (i32, i32),
    scale: f64,
) -> Known {
    let mode = ModeHere {
        width,
        height,
        millihertz: 60_000,
    };

    Known {
        here: ScreenHere {
            name: name.to_owned(),
            model: model.to_owned(),
            modes: vec![mode],
            current: Some(mode),
            is_on: true,
            at: Point { x, y },
            scale,
            ..ScreenHere::default()
        },
        takes_hdr: false,
    }
}

fn two_displays() -> Vec<Known> {
    vec![
        display("DP-1", "Desk display", (0, 0), (2560, 1440), 1.0),
        display("DP-2", "Side display", (2560, 360), (1920, 1080), 1.0),
    ]
}

fn three_displays() -> Vec<Known> {
    vec![
        display("eDP-1", "Built-in display", (0, 400), (2560, 1600), 1.5),
        display("DP-1", "Desk display", (1707, 0), (3840, 2160), 1.25),
        display("DP-2", "Side display", (4779, 648), (1920, 1080), 1.0),
    ]
}

fn with_displays(here: Vec<Known>, settings: &Settings, measure: Measure) -> Offscreen<Drawing> {
    let app = SettingsApp {
        page: Page::Screens,
        settings: settings.clone(),
        screens: Screens::showing(here),
        ..SettingsApp::default()
    };
    let mut window = Offscreen::of(Drawing(app), settings, measure);

    window.is_sized(1060, 900);
    window
}

fn number_at(shapes: &[Laid], number: &str) -> (f32, f32) {
    shapes
        .iter()
        .find_map(|shape| match shape {
            Laid::Text { x, y, text, .. } if text == number => Some((*x, *y)),
            _ => None,
        })
        .expect("a display of that number")
}

fn body_around(shapes: &[Laid], (x, y): (f32, f32)) -> Rect {
    shapes
        .iter()
        .rev()
        .find_map(|shape| match shape {
            Laid::Fill { rect, .. } if rect.holds(x, y) => Some(*rect),
            _ => None,
        })
        .expect("a display around its number")
}

fn point_to(window: &mut Offscreen<Drawing>, at: (f32, f32)) {
    let (x, y) = window.on_the_surface(at);

    window.points(Pointed::Moved { x, y });
}

fn press(window: &mut Offscreen<Drawing>) {
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
}

fn let_go(window: &mut Offscreen<Drawing>) {
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

#[test]
fn a_dragged_display_is_under_the_hand_at_once_and_glides_to_its_place_as_one() {
    const A_FRAME: Duration = Duration::from_millis(8);
    const HAND: (f32, f32) = (-30.0, 130.0);

    vde_words::settle(Some(Language::English));

    let settings = Settings::default();
    let mut film = Film::of(&settings.motion);
    let mut window = with_displays(three_displays(), &settings, Measure::like(1.0, 8.0, 17.0));

    window.rests(&mut film);

    let from = number_at(&window.shapes(), "2");
    let others = ["1", "3"].map(|number| number_at(&window.shapes(), number));

    point_to(&mut window, from);
    press(&mut window);
    point_to(&mut window, (from.0 + HAND.0, from.1 + HAND.1));

    let (shapes, _) = window.goes_on(&mut film, Duration::ZERO);
    let held = number_at(&shapes, "2");

    assert!((held.0 - from.0 - HAND.0).abs() <= 1.0, "{from:?} {held:?}");
    assert!((held.1 - from.1 - HAND.1).abs() <= 1.0, "{from:?} {held:?}");
    assert_eq!(["1", "3"].map(|number| number_at(&shapes, number)), others);

    let_go(&mut window);

    let lands = number_at(&window.shapes(), "2");
    let away = |at: (f32, f32)| (at.0 - lands.0).hypot(at.1 - lands.1);
    let mut before = away(held);
    let mut frames = 0;

    assert!(before > 20.0, "{held:?} {lands:?}");

    loop {
        let (shapes, is_moving) = window.goes_on(&mut film, A_FRAME);
        let number = number_at(&shapes, "2");

        let body = body_around(&shapes, number);
        let middle = body.x + body.width / 2.0;

        assert!(away(number) <= before + 1.0, "{number:?}");
        assert!((number.0 - middle).abs() < 12.0, "{number:?} {body:?}");

        before = away(number);
        frames += 1;

        if !is_moving {
            break;
        }

        assert!(frames < 100);
    }

    assert!(frames > 8, "{frames}");
    assert!(before < 1.0, "{before}");
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn displays_are_drawn_at_rest_while_dragged_and_before_they_are_applied() {
    const GLIDES: [Duration; 4] = [
        Duration::from_millis(8),
        Duration::from_millis(48),
        Duration::from_millis(96),
        Duration::from_millis(400),
    ];

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let kept = |name: String, pixels: &Pixels| {
        let path = Path::new(INTO).join(format!("displays-{name}.png"));

        write_a_png(pixels, File::create(path).unwrap()).unwrap();
    };

    vde_words::settle(Some(Language::English));

    for (look, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size *= text;

        for (count, here, strokes) in [
            ("two", two_displays(), [(-90.0, -75.0), (-235.0, 8.0)]),
            ("three", three_displays(), [(-50.0, -85.0), (245.0, 8.0)]),
        ] {
            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);
            let mut window = with_displays(here, &settings, measure);
            let mut film = Film::of(&settings.motion);

            let from = number_at(&window.shapes(), "2");

            kept(
                format!("{count}-{look}-1-rest"),
                &window.pictured(&renderer).unwrap(),
            );
            point_to(&mut window, from);
            press(&mut window);

            for (place, by) in (2..).zip(strokes) {
                point_to(
                    &mut window,
                    (from.0 + by.0 * text as f32, from.1 + by.1 * text as f32),
                );
                kept(
                    format!("{count}-{look}-{place}-dragged"),
                    &window.pictured(&renderer).unwrap(),
                );
            }

            window.rests(&mut film);
            let_go(&mut window);

            if look == "dark" {
                kept(
                    format!("{count}-{look}-4-gliding"),
                    &window
                        .filmed(&renderer, &mut film, &GLIDES, GLIDES.len() / 2)
                        .unwrap(),
                );
            }

            kept(
                format!("{count}-{look}-5-to-apply"),
                &window.pictured(&renderer).unwrap(),
            );
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_pages_of_windows_and_keys_are_drawn_while_windows_are_arranged() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open(None).unwrap();

    for (look, appearance, language, tiles) in [
        ("dark", Appearance::Dark, Language::English, Tiles::Cards),
        ("light", Appearance::Light, Language::English, Tiles::NoGaps),
        (
            "names",
            Appearance::Light,
            Language::English,
            Tiles::WithNames,
        ),
        (
            "right-to-left",
            Appearance::Dark,
            Language::Arabic,
            Tiles::Cards,
        ),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            side_by_side: SideBySide::of(tiles),
            ..Settings::default()
        };

        settings.windows.are_arranged = true;
        settings.windows.typing = Typing::Follows;
        vde_words::settle(settings.language);

        for (name, page, height) in [
            ("windows", Page::Windows, 1380),
            ("shortcuts", Page::Shortcuts, 2000),
        ] {
            let app = SettingsApp {
                page,
                settings: settings.clone(),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(1000, height);
            window.waits(std::time::Duration::from_secs(2));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-{name}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_security_is_drawn_with_a_program_chosen() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        settings.powers.unknown = Strangers::Asked;
        settings.powers.say("/usr/bin/bar", Power::Overlay, true);
        settings
            .powers
            .say("/usr/bin/mail", Power::Clipboard, false);
        vde_words::settle(settings.language);

        let mut permitting = Permitting::default();

        permitting.programs = vec![Nameable {
            key: "/usr/bin/mail".to_owned(),
            entry: Entry {
                id: "org.example.Mail".to_owned(),
                name: "Mail".to_owned(),
                about: String::new(),
                kind: Kind::Other,
                group: Group::default(),
                icon: None,
                window: None,
                command: "mail".to_owned(),
                folder: None,
                needs: None,
                is_in_a_terminal: false,
                opens: Vec::new(),
                actions: Vec::new(),
            },
        }];
        permitting.chosen = Some("/usr/bin/mail".to_owned());
        permitting.decided = Some(vec![
            Decided {
                permission: Permission::Camera,
                app: "org.example.Talk".to_owned(),
                is_allowed: true,
            },
            Decided {
                permission: Permission::Microphone,
                app: String::new(),
                is_allowed: false,
            },
        ]);

        let app = SettingsApp {
            page: Page::Security,
            settings: settings.clone(),
            permitting,
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 2000);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{name}-security.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_system_security_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, grown, width) in [
        ("dark", Appearance::Dark, 1.0, 1060),
        ("light", Appearance::Light, 1.0, 1060),
        ("large", Appearance::Dark, 1.5, 1060),
        ("narrow", Appearance::Dark, 1.0, 640),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size *= grown;

        let app = SettingsApp {
            page: Page::SystemSecurity,
            settings: settings.clone(),
            system_security: SystemSecurity::having(system_security::tests::found()),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(width, 2500);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-system-security.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_people_with_directory_accounts_is_drawn_in_every_look() {
    use std::collections::HashMap;

    use vde_status::Account;

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let account = |number: u32, name: &str, called: &str, is_administrator: bool| Account {
        number,
        name: name.to_owned(),
        called: called.to_owned(),
        is_administrator,
    };

    for (look, appearance, grown) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size *= grown;

        let local = LocalPeople {
            me: Some(1000),
            people: vec![
                account(1000, "ada", "Ada Lovelace", true),
                account(1001, "zoe", "Zoe Adams", false),
                account(60_123, "nora", "Nora Lind", true),
                account(60_124, "finn", "Finn Holm", false),
                account(1_234_567_890, "carl@nordlicht.example", "Carl Meyer", false),
                account(1_234_567_891, "dana@nordlicht.example", "Dana Novak", true),
            ],
            origins: HashMap::from([
                (1000, PersonOrigin::Local),
                (1001, PersonOrigin::Local),
                (60_123, PersonOrigin::Homed),
                (60_124, PersonOrigin::Homed),
                (1_234_567_890, PersonOrigin::Directory),
                (1_234_567_891, PersonOrigin::Directory),
            ]),
            is_loaded: true,
            directory_cut_short: Some(100),
            by_itself: None,
        };
        let service = vec![
            account(1000, "ada", "Ada Lovelace", true),
            account(1001, "zoe", "Zoe Adams", false),
        ];

        let app = SettingsApp {
            page: Page::People,
            settings: settings.clone(),
            people: PeoplePage::for_picture(local, Some(service), Some(1001)),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 1200);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-people-directory.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();

        let own_homed = LocalPeople {
            me: Some(60_123),
            people: vec![
                account(60_123, "nora", "Nora Lind", true),
                account(1000, "ada", "Ada Lovelace", true),
            ],
            origins: HashMap::from([(60_123, PersonOrigin::Homed), (1000, PersonOrigin::Local)]),
            is_loaded: true,
            directory_cut_short: None,
            by_itself: None,
        };
        let app = SettingsApp {
            page: Page::People,
            settings: settings.clone(),
            people: PeoplePage::for_picture(
                own_homed,
                Some(vec![account(1000, "ada", "Ada Lovelace", true)]),
                None,
            ),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 800);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-people-own-homed.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn lockdown_is_drawn_in_each_state_with_what_is_asked_before_it() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let off = system_security::tests::without_signatures(Lockdown::Off, &[]);
    let with_graphics = system_security::tests::without_signatures(
        Lockdown::Off,
        &["nvidia", "nvidia_modeset", "nvidia_drm"],
    );
    let on = system_security::tests::locked(Lockdown::Integrity);
    let lowered = LockdownStance {
        after_a_restart: Some(Lockdown::Off),
        is_changed: false,
        ..on.clone()
    };
    let told = LockdownStance {
        locked_by: Some(LockedBy::CommandLine),
        offered: vec![Lockdown::Integrity, Lockdown::Confidentiality],
        is_changed: false,
        ..on.clone()
    };

    let states = [
        ("off", off.clone(), None),
        ("on", on, None),
        ("lowered", lowered, None),
        ("command-line", told, None),
        ("question", off, Some(Lockdown::Confidentiality)),
        ("graphics", with_graphics, Some(Lockdown::Confidentiality)),
    ];

    for (look, appearance, grown, width) in [
        ("dark", Appearance::Dark, 1.0, 1060),
        ("light", Appearance::Light, 1.0, 1060),
        ("large", Appearance::Dark, 1.5, 1060),
        ("narrow", Appearance::Light, 1.0, 640),
    ] {
        for (state, stance, chosen) in &states {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size *= grown;

            let found = system_security::Found {
                lockdown: stance.clone(),
                ..system_security::tests::found()
            };
            let app = SettingsApp {
                page: Page::SystemSecurity,
                settings: settings.clone(),
                can_hibernate: true,
                system_security: SystemSecurity::having(found),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(width, 620);
            window.pictured(&renderer).unwrap();

            if let Some(level) = chosen {
                let chooses = system_security::Asked::Lock(*level);

                window.says(Message::SystemSecurity(chooses));
                window.waits(Duration::from_millis(400));
            }

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-lockdown-{state}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn a_change_of_page_is_filmed_and_the_top_of_the_sidebar_is_drawn_under_every_title_bar() {
    const MOMENTS: [u64; 6] = [0, 24, 64, 96, 128, 240];
    const PAGING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/paging");

    fs::create_dir_all(PAGING).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let moments = MOMENTS.map(Duration::from_millis);
    let kept = |name: &str, pixels: &Pixels| {
        let path = Path::new(PAGING).join(format!("{name}.png"));

        write_a_png(pixels, File::create(path).unwrap()).unwrap();
    };

    for (bar, title_bars) in [
        ("small", TitleBars::Small),
        ("usual", TitleBars::Usual),
        ("large", TitleBars::Large),
    ] {
        let mut settings = Settings::default();

        settings.windows.title_bars = title_bars;

        let app = SettingsApp {
            page: Page::Pointing,
            settings: settings.clone(),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);
        let mut film = Film::of(&settings.motion);

        window.is_sized(860, 520);
        kept(
            &format!("top-settings-{bar}"),
            &window.pictured(&renderer).unwrap(),
        );
        window.rests(&mut film);

        for (name, said) in [
            ("page", Message::Turn(Page::Keyboard)),
            ("page-far", Message::Turn(Page::Appearance)),
            ("part", Message::Part(Part::IconsAndPointer)),
        ] {
            window.says(said);
            kept(
                &format!("settings-{bar}-{name}"),
                &window.filmed(&renderer, &mut film, &moments, 3).unwrap(),
            );
            window.rests(&mut film);
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn every_page_is_drawn_to_look_at() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, width, text) in [
        ("dark", Appearance::Dark, 1060, 1.0),
        ("light", Appearance::Light, 1060, 1.0),
        ("narrow", Appearance::Dark, 640, 1.0),
        ("large", Appearance::Dark, 1060, 1.5),
    ] {
        for page in Page::all() {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.day.follows = true;
            settings.text.size = text;

            let app = SettingsApp {
                page,
                place: a_city(),
                settings: settings.clone(),
                remembered: remembered(),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(width, 1500);
            window.waits(Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-page-{}.png", page.id()));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn room_to_read_pages_in_dark_and_light() {
    let out = Path::new(INTO);

    fs::create_dir_all(out).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = vde_config::Text::LARGEST;
        settings.text.letter_spacing = vde_config::LetterSpacing::Widest;
        settings.text.line_spacing = vde_config::LineSpacing::Widest;
        settings.ease.focus_ring = vde_config::FocusRing::Heavier;

        for (name, page, part) in [
            ("appearance", Page::Appearance, Some(Part::Text)),
            ("ease", Page::Ease, None),
        ] {
            let mut app = SettingsApp {
                page,
                place: a_city(),
                settings: settings.clone(),
                remembered: remembered(),
                ..SettingsApp::default()
            };

            if let Some(part) = part {
                app.parts = Parts::showing(part);
            }

            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(1100, 1200);
            window.waits(Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = out.join(format!("settings-{name}-{look}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

type Prepared = fn(&mut Window, &mut Stage);

fn opened(window: &mut Window, name: &str) {
    window.until("the printers", Printers::has_read);
    window.says(AskedOfPrinters::Open(name.to_owned()));
}

fn scenes_of_the_printers() -> Vec<(&'static str, World, Prepared)> {
    const USB: &str = "[printer]\ndevice-class keyword direct\n\
                       device-info text Example LaserJet 1100\n\
                       device-make-and-model text Example LaserJet 1100\n\
                       device-uri uri usb://Example/LaserJet?serial=1\n";

    let long = format!(
        "[printer]\nprinter-name name Long\nprinter-info text {}\nprinter-location text {}\n\
         printer-state enum 3\nprinter-is-accepting-jobs boolean true\n\
         [printer]\nprinter-name name Arabic\nprinter-info text طابعة المكتب\n\
         printer-location text الطابق الأول\nprinter-state enum 3\n\
         printer-is-accepting-jobs boolean true\n",
        "Printer of a long name ".repeat(9).trim_end(),
        "at the far end of the corridor ".repeat(5).trim_end(),
    );
    let many = || World {
        jobs: JOBS.to_owned(),
        ..World::having(&[STUDY, HALL, ATTIC])
    };
    vec![
        (
            "many",
            World {
                devices: USB.to_owned(),
                ..many()
            },
            |window, stage| {
                window.until("the looking", Printers::is_looking);
                stage.finds(&["Study Printer", "Example USB", "App"]);
                window.until("what is found", |page| page.offers() == 4);
            },
        ),
        ("long", World::having(&[&long]), |window, stage| {
            window.until("the looking", Printers::is_looking);
            stage.has_found_all();
            window.until("the end", |page| !page.is_looking());
        }),
        ("one", many(), |window, stage| {
            stage.cups.folder.write(
                "home/.cups/lpoptions",
                "Dest Study sides=two-sided-long-edge\n",
            );
            window.says(AskedOfPrinters::ReadAgain);
            window.until("the own choice", Printers::has_an_own_choice);
            opened(window, "Study");
        }),
        ("one-in-trouble", many(), |window, _| opened(window, "Hall")),
        ("for-everyone", many(), |window, _| {
            opened(window, "Study");
            window.says(AskedOfPrinters::UnfoldForEveryone);
        }),
        ("removing", many(), |window, _| {
            opened(window, "Study");
            window.says(AskedOfPrinters::AskToRemove);
        }),
        ("none", World::default(), |window, stage| {
            window.until("the looking", Printers::is_looking);
            stage.has_found_all();
            window.until("the end", |page| !page.is_looking());
        }),
        ("none-yet", World::default(), |window, _| {
            window.until("the looking", Printers::is_looking);
        }),
        ("by-address", World::default(), |window, _| {
            window.until("the looking", Printers::is_looking);
            window.says(AskedOfPrinters::UnfoldTheAddress);
            window.says(AskedOfPrinters::TypeAddress("not an address".to_owned()));
            window.says(AskedOfPrinters::AddByAddress);
        }),
        ("not-looked", World::default(), |window, stage| {
            window.until("the looking", Printers::is_looking);
            stage.network.goes_away();
            window.until("the end", |page| !page.is_looking());
        }),
        ("not-running", World::default(), |_, _| {}),
        ("not-installed", World::default(), |_, _| {}),
    ]
}

fn the_printers_are_drawn(look: &str, appearance: Appearance, text: f64) {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.text.size = text;

    for (scene, world, prepares) in scenes_of_the_printers() {
        let mut stage = Stage::with(world);
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        if scene.starts_with("not-running") {
            stage.cups.folder.write("bin/cupsd", "");
        }

        if scene.starts_with("not-running") || scene.starts_with("not-installed") {
            stage.cups.go_away();
        }

        let tall = if scene == "for-everyone" { 1500 } else { 1000 };
        let mut window = Window::sized(stage.door(), &settings, measure, (1060, tall));

        window.until("the first look", Printers::has_read);
        prepares(&mut window, &mut stage);
        window.shown.waits(Duration::from_secs(2));

        let pixels = window.shown.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-printers-{scene}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_printers_is_drawn_in_the_dark() {
    the_printers_are_drawn("dark", Appearance::Dark, 1.0);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_printers_is_drawn_in_the_light() {
    the_printers_are_drawn("light", Appearance::Light, 1.0);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_printers_is_drawn_with_large_text() {
    the_printers_are_drawn("large", Appearance::Dark, 1.5);
}

fn the_phones_are_drawn(look: &str, appearance: Appearance, text: f64) {
    use vde_phones_client::{CodeEnd, State};

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.text.size = text;

    let phone = phone_device(1, "Fairphone 5", true);
    let pc = pc_device(2, "Studio Windows PC", true);
    let laptop = laptop_device(3, "Travel Laptop", false);
    let rtl_phone = phone_device(4, "هاتف العمل", false);

    let list_state = State {
        devices: vec![phone.clone(), pc.clone(), laptop, rtl_phone],
        transfers: vec![sample_transfer(phone.key)],
        ..State::default()
    };

    let scenes: Vec<(&str, PhonesWorld, Option<AskedOfPhones>)> = vec![
        ("none", PhonesWorld::running(State::default()), None),
        (
            "code",
            PhonesWorld::running(State {
                code: Some(sample_code()),
                ..State::default()
            }),
            None,
        ),
        (
            "ended",
            PhonesWorld::running(State {
                last_code_ended: Some(CodeEnd::TooOld),
                ..State::default()
            }),
            None,
        ),
        ("list", PhonesWorld::running(list_state.clone()), None),
        (
            "phone",
            PhonesWorld::running(list_state.clone()),
            Some(AskedOfPhones::Open(phone.key)),
        ),
        (
            "pc",
            PhonesWorld::running(list_state),
            Some(AskedOfPhones::Open(pc.key)),
        ),
    ];

    for (scene, world, open) in scenes {
        let stage = PhonesStage::with(world);
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);
        let tall = if text > 1.0 { 1450 } else { 1050 };

        let mut window = PhonesWindow::sized(stage.door(), &settings, measure, (1060, tall));

        window.until("loaded", Phones::has_read);

        if let Some(asked) = open {
            window.says(asked);
        }

        window.shown.waits(Duration::from_secs(1));

        let pixels = window.shown.pictured(&renderer).unwrap();
        let path = Path::new(INTO).join(format!("{look}-phones-{scene}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_phones_is_drawn_in_the_dark() {
    the_phones_are_drawn("dark", Appearance::Dark, 1.0);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_phones_is_drawn_in_the_light() {
    the_phones_are_drawn("light", Appearance::Light, 1.0);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_phones_is_drawn_with_large_text() {
    the_phones_are_drawn("large", Appearance::Dark, 1.5);
}

fn the_gamepad_is_drawn(
    look: &str,
    appearance: Appearance,
    text: f64,
    (wide, tall): (u32, u32),
    only: Option<&[&str]>,
) {
    use evdev::{AbsoluteAxisCode, KeyCode};
    use vde_config::{Gamepad, GamepadButton, StickSettings, TriggerSettings};
    use vde_pads::Access;

    let out_dir = std::env::var("VDE_GAMEPAD_PICTURES_DIR").unwrap_or_else(|_| INTO.to_owned());

    fs::create_dir_all(&out_dir).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.text.size = text;

    let xbox = xbox_pad("xb-pic", "Wireless Controller");
    let ps = playstation_pad("ps-pic", "DualSense Wireless Controller");
    let nintendo = nintendo_pad("nin-pic", "Pro Controller");
    let other = other_pad("oth-pic", "USB Gamepad");
    let mut denied = xbox_pad("xb-denied", "Locked Controller");

    denied.access = Access::PermissionDenied;

    let mut tuned_settings = settings.clone();

    tuned_settings.gamepads.insert(
        xbox.id.as_str().to_owned(),
        Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.12,
                outer_dead_zone: 0.05,
                ..StickSettings::default()
            },
            right_stick: StickSettings {
                inner_dead_zone: 0.10,
                ..StickSettings::default()
            },
            left_trigger: TriggerSettings {
                inner_dead_zone: 0.10,
                outer_dead_zone: 0.05,
                ..TriggerSettings::default()
            },
            buttons: [(GamepadButton::RightStick, GamepadButton::South)]
                .into_iter()
                .collect(),
            ..Gamepad::default()
        },
    );

    let scenes = [
        "rest-xbox",
        "active-xbox",
        "two-playstation",
        "nintendo",
        "other",
        "empty",
        "denied",
        "sticks",
        "triggers",
        "calibrate",
        "buttons",
    ];

    for scene in scenes {
        if let Some(allowed) = only
            && !allowed.contains(&scene)
        {
            continue;
        }

        let (pads, cfg) = match scene {
            "empty" => (Vec::new(), &settings),
            "denied" => (vec![denied.clone()], &settings),
            "two-playstation" => (vec![xbox.clone(), ps.clone()], &settings),
            "nintendo" => (vec![nintendo.clone()], &settings),
            "other" => (vec![other.clone()], &settings),
            _ => (vec![xbox.clone()], &tuned_settings),
        };

        let stage = GamepadStage::with(pads);
        let measure = Offscreen::<Drawing>::measure_of(&renderer, cfg);

        let mut window = GamepadWindow::sized(stage.door(), cfg, measure, (wide, tall));

        if scene == "empty" {
            window.until("empty", |page| page.pads.is_empty());
        } else if scene == "denied" {
            window.until("denied", |page| !page.pads.is_empty());
        } else {
            window.until("opened", |page| page.is_open());
        }

        match scene {
            "active-xbox" => {
                let ctrl = stage.control(&xbox.id).unwrap();

                ctrl.push(pad_key_event(KeyCode::BTN_SOUTH, true));
                ctrl.push(pad_key_event(KeyCode::BTN_TR, true));
                ctrl.push(pad_axis_events(&[
                    (AbsoluteAxisCode::ABS_X, 15000),
                    (AbsoluteAxisCode::ABS_Y, 12000),
                    (AbsoluteAxisCode::ABS_RX, -11000),
                    (AbsoluteAxisCode::ABS_RY, -9000),
                    (AbsoluteAxisCode::ABS_Z, 145),
                    (AbsoluteAxisCode::ABS_RZ, 42),
                ]));
                window.until("active", |page| {
                    page.state.buttons.contains(&GamepadButton::South)
                        && page.state.buttons.contains(&GamepadButton::RightBumper)
                        && page.state.left_trigger.raw > 0.5
                });
            }

            "two-playstation" => {
                window.says(AskedOfGamepad::Select(ps.connection_key.clone()));
                window.until("ps opened", |page| {
                    page.is_open() && page.selected_pad().is_some_and(|pad| pad.id == ps.id)
                });
            }

            "sticks" => {
                window.says(AskedOfGamepad::Open(GamepadDepth::Sticks));

                let ctrl = stage.control(&xbox.id).unwrap();

                for (x, y) in [
                    (4000, 1000),
                    (12000, -6000),
                    (20000, -14000),
                    (22000, -16000),
                    (19500, -14500),
                ] {
                    ctrl.push(pad_axis_events(&[
                        (AbsoluteAxisCode::ABS_X, x),
                        (AbsoluteAxisCode::ABS_Y, y),
                    ]));
                    window.until("step", |page| page.state.left_stick.raw_x == x);
                }
            }

            "triggers" => {
                window.says(AskedOfGamepad::Open(GamepadDepth::Sticks));
                window.says(AskedOfGamepad::StickTab(GamepadStickTab::Triggers));

                let ctrl = stage.control(&xbox.id).unwrap();

                ctrl.push(pad_axis_events(&[
                    (AbsoluteAxisCode::ABS_Z, 165),
                    (AbsoluteAxisCode::ABS_RZ, 85),
                ]));
                window.until("triggers", |page| page.state.left_trigger.raw > 0.6);
            }

            "calibrate" => {
                window.says(AskedOfGamepad::Open(GamepadDepth::Sticks));
                window.says(AskedOfGamepad::StartCalibration);
                window.says(AskedOfGamepad::AdvanceCalibration);
            }

            "buttons" => {
                window.says(AskedOfGamepad::Open(GamepadDepth::Buttons));
                window.says(AskedOfGamepad::StartListen(GamepadButton::LeftBumper));
            }

            _ => {}
        }

        window.shown.waits(Duration::from_secs(1));

        let pixels = window.shown.pictured(&renderer).unwrap();
        let path = Path::new(&out_dir).join(format!("{look}-gamepad-{scene}.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_gamepad_is_drawn_in_the_dark() {
    the_gamepad_is_drawn("dark", Appearance::Dark, 1.0, (1060, 820), None);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_gamepad_is_drawn_in_the_light() {
    the_gamepad_is_drawn(
        "light",
        Appearance::Light,
        1.0,
        (1060, 820),
        Some(&[
            "rest-xbox",
            "active-xbox",
            "two-playstation",
            "sticks",
            "buttons",
            "empty",
            "denied",
        ]),
    );
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_gamepad_is_drawn_narrow_and_large() {
    the_gamepad_is_drawn(
        "narrow",
        Appearance::Dark,
        1.0,
        (680, 920),
        Some(&[
            "active-xbox",
            "two-playstation",
            "sticks",
            "buttons",
            "empty",
        ]),
    );
    the_gamepad_is_drawn(
        "large",
        Appearance::Dark,
        1.5,
        (1060, 1120),
        Some(&["active-xbox", "sticks", "buttons", "empty"]),
    );
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_pages_for_narrow_and_largest_text_are_drawn() {
    use evdev::AbsoluteAxisCode;
    use vde_config::{Gamepad, GamepadButton, StickSettings, TriggerSettings};

    let out = std::env::var("VDE_PICTURES_DIR").unwrap_or_else(|_| INTO.to_owned());

    fs::create_dir_all(&out).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let looks = [
        ("usual-dark", Appearance::Dark, 1.0, 1060u32),
        ("usual-light", Appearance::Light, 1.0, 1060),
        ("narrow-dark", Appearance::Dark, 1.0, 640),
        ("narrow-light", Appearance::Light, 1.0, 640),
        (
            "largest-dark",
            Appearance::Dark,
            vde_config::Text::LARGEST,
            1060,
        ),
        (
            "largest-light",
            Appearance::Light,
            vde_config::Text::LARGEST,
            1060,
        ),
        (
            "narrow-largest-dark",
            Appearance::Dark,
            vde_config::Text::LARGEST,
            640,
        ),
        (
            "narrow-largest-light",
            Appearance::Light,
            vde_config::Text::LARGEST,
            640,
        ),
    ];

    for (look, appearance, text, width) in looks {
        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.text.size = text;

        let tall = if text > 1.0 { 1600 } else { 1100 };

        {
            let world = World {
                jobs: JOBS.to_owned(),
                ..World::having(&[STUDY, HALL, ATTIC])
            };
            let stage = Stage::with(world);
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

            stage.cups.folder.write(
                "home/.cups/lpoptions",
                "Dest Study sides=two-sided-long-edge\n",
            );

            let mut window = Window::sized(stage.door(), &settings, measure, (width, tall));

            window.until("the first look", Printers::has_read);
            window.says(AskedOfPrinters::ReadAgain);
            window.until("the own choice", Printers::has_an_own_choice);
            opened(&mut window, "Study");
            window.shown.waits(Duration::from_secs(1));

            let pixels = window.shown.pictured(&renderer).unwrap();
            let path = Path::new(&out).join(format!("{look}-printer-one.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }

        {
            let xbox = xbox_pad("xb-pic", "Wireless Controller");
            let mut tuned = settings.clone();

            tuned.gamepads.insert(
                xbox.id.as_str().to_owned(),
                Gamepad {
                    left_stick: StickSettings {
                        inner_dead_zone: 0.12,
                        outer_dead_zone: 0.05,
                        ..StickSettings::default()
                    },
                    right_stick: StickSettings {
                        inner_dead_zone: 0.10,
                        ..StickSettings::default()
                    },
                    left_trigger: TriggerSettings {
                        inner_dead_zone: 0.10,
                        outer_dead_zone: 0.05,
                        ..TriggerSettings::default()
                    },
                    buttons: [(GamepadButton::RightStick, GamepadButton::South)]
                        .into_iter()
                        .collect(),
                    ..Gamepad::default()
                },
            );

            let stage = GamepadStage::with(vec![xbox.clone()]);
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &tuned);

            let mut window = GamepadWindow::sized(stage.door(), &tuned, measure, (width, tall));

            window.until("opened", |page| page.is_open());
            window.says(AskedOfGamepad::Open(GamepadDepth::Sticks));

            let ctrl = stage.control(&xbox.id).unwrap();

            ctrl.push(pad_axis_events(&[
                (AbsoluteAxisCode::ABS_X, 19500),
                (AbsoluteAxisCode::ABS_Y, -14500),
            ]));
            window.until("step", |page| page.state.left_stick.raw_x == 19500);
            window.shown.waits(Duration::from_secs(1));

            let pixels = window.shown.pictured(&renderer).unwrap();
            let path = Path::new(&out).join(format!("{look}-gamepad-sticks.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }

        {
            let app = SettingsApp {
                page: Page::Pointing,
                settings: settings.clone(),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(width, tall);
            window.waits(Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(&out).join(format!("{look}-pointing.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }

        {
            let mut ease = settings.clone();

            ease.ease.magnifier.shape = MagnifierShape::PartOfTheScreen;
            ease.ease.hearing.is_mono = true;
            ease.ease.hearing.balance = -25;
            ease.ease.hearing.flash = Flash::Window;

            let app = SettingsApp {
                page: Page::Ease,
                settings: ease.clone(),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &ease);

            let mut window = Offscreen::of(Drawing(app), &ease, measure);

            window.is_sized(width, tall);
            window.waits(Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(&out).join(format!("{look}-accessibility.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_the_search_finds_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, width, text) in [
        ("dark", Appearance::Dark, 1060, 1.0),
        ("light", Appearance::Light, 1060, 1.0),
        ("narrow", Appearance::Dark, 640, 1.0),
        ("large", Appearance::Dark, 1060, 1.5),
    ] {
        for sought in ["scroll", "sound", "display", "on", "gramophone"] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size = text;

            let app = SettingsApp {
                page: Page::Sound,
                place: a_city(),
                settings: settings.clone(),
                remembered: remembered(),
                screens: Screens::showing(three_displays()),
                ..SettingsApp::default()
            };
            let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(Drawing(app), &settings, measure);

            window.is_sized(width, 800);
            window.says(Message::Heard(Heard::Sound(Some(heard_sound()))));
            window.says(Message::Seek(sought.to_owned()));
            window.waits(Duration::from_secs(1));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-search-{sought}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "times what a key in the search costs: run with --release and --nocapture"]
fn what_a_key_in_the_search_costs() {
    const PAIRS: usize = 40;

    let renderer = Renderer::open_to_draw().unwrap();
    let settings = Settings::default();

    for (name, page) in [("taskbar", Page::Panel), ("displays", Page::Screens)] {
        let app = SettingsApp {
            page,
            place: a_city(),
            settings: settings.clone(),
            remembered: remembered(),
            screens: Screens::showing(three_displays()),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 760);

        for letter in ['e', 'z'] {
            let typed = KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            };
            let erased = KeyEvent::pressed(Key::Backspace, Modifiers::NONE);

            let mut took = [Vec::new(), Vec::new()];

            for _ in 0..PAIRS {
                for (event, took) in [&typed, &erased].into_iter().zip(&mut took) {
                    let begun = Instant::now();

                    window.types(event);
                    took.push(begun.elapsed());
                }
            }

            for (what, mut took) in ["typed", "erased"].into_iter().zip(took) {
                let first = took[0];

                took.sort_unstable();
                eprintln!(
                    "{name} {letter} {what}: first {first:?}, median {:?}, worst {:?}, shapes {}",
                    took[PAIRS / 2],
                    took[PAIRS - 1],
                    window.shapes().len(),
                );
            }
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_first_day_of_the_week_is_drawn_closed_and_open() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.time.hours = vde_config::Hours::TwentyFour;
        vde_words::settle(settings.language);

        let app = SettingsApp {
            page: Page::Language,
            settings: settings.clone(),
            regions: Regions::showing(
                &["LANG=en_GB.UTF-8"],
                &["en_GB.UTF-8", "en_US.UTF-8", "de_DE.UTF-8"],
            ),
            ..SettingsApp::default()
        };
        let measure = Offscreen::<Drawing>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(Drawing(app), &settings, measure);

        window.is_sized(1060, 760);

        let closed = window.pictured(&renderer).unwrap();
        let closed_path = Path::new(INTO).join(format!("{look}-region-first-day-closed.png"));

        write_a_png(&closed, File::create(closed_path).unwrap()).unwrap();

        let at = window
            .shapes()
            .iter()
            .find_map(|shape| match shape {
                Laid::Text { x, y, text, .. } if text == "System default: Monday" => {
                    Some((*x + 20.0, *y + 8.0))
                }

                _ => None,
            })
            .unwrap();

        point_to(&mut window, at);
        press(&mut window);
        let_go(&mut window);
        window.waits(Duration::from_secs(2));

        let open = window.pictured(&renderer).unwrap();
        let open_path = Path::new(INTO).join(format!("{look}-region-first-day-open.png"));

        write_a_png(&open, File::create(open_path).unwrap()).unwrap();
    }
}
