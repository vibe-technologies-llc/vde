use std::{fs, time::Duration};

use vde_connections::{bluetooth, network};
use vde_core::{Pixels, Secret, Size};
use vde_status::{
    Around, Battery, Bluetooth, BudPart, Buds, Charge, Device, Light, Link, ListeningMode, Lock,
    Missed, Nearby, Network, Notice, Of, Peer, PeerFault, Player, Playing, Power, PowerProfiles,
    Radios, Sort, Sound, Timeline, Told, Tunnel,
};
use vde_toolkit::{
    Offscreen,
    config::{self, QuickTile, TileSize},
    render::Renderer,
    theme::Appearance,
    wayland::PointerButton,
};

use crate::{
    Message, Panel,
    faces::Drawing,
    missed,
    quick::{self, Page},
    scenes::{INTO, Scene, points_at, settings_of},
    status::News,
};

const NOON_OF_THE_DRAWING: &str = "2027-01-02T14:36[UTC]";

fn evening() -> Pixels {
    const SIDE: i32 = 160;

    let size = Size {
        width: SIDE,
        height: SIDE,
    };
    let row = |y: i32| -> [u8; 4] {
        match y * 100 / SIDE {
            0..25 => [0xa8, 0x84, 0x7a, 0xff],
            25..40 => [0xa4, 0x98, 0xb4, 0xff],
            40..54 => [0x82, 0xb4, 0xee, 0xff],
            54..58 => [0x4a, 0x36, 0x34, 0xff],
            _ => [0x98, 0x86, 0x8a, 0xff],
        }
    };

    Pixels {
        size,
        bytes: (0..SIDE)
            .flat_map(|y| row(y).repeat(SIDE as usize))
            .collect(),
    }
}

fn wireless(name: &str) -> News {
    News::Network(Some(Network {
        link: if name.is_empty() {
            Link::Cut
        } else {
            Link::Wireless { strength: 90 }
        },
        name: name.to_owned(),
        reaches_the_internet: !name.is_empty(),
        radios: Radios {
            wifi: Some(!name.is_empty()),
            broadband: None,
        },
    }))
}

fn around(is_very_full: bool) -> Around {
    let of = |name: &str, strength, lock| Nearby::unknown(name, strength, lock);
    let mut joined = of("Lighthouse", 90, Lock::Password);

    joined.is_joined = true;

    let rest = if is_very_full {
        vec![
            of("Attic", 88, Lock::Password),
            of("Lighthouse 2.4", 86, Lock::Password),
            of(
                "Guest network of the café on the corner of Harbour Street and the old pier",
                84,
                Lock::Open,
            ),
            of("Birch and Sons", 60, Lock::Password),
            of("Ferry terminal", 58, Lock::Open),
            of("港の図書館", 56, Lock::Password),
            of("Маяк и музей", 54, Lock::Password),
            of("Boat house", 20, Lock::Password),
            of("campus", 18, Lock::Password),
            of("Harbour Office", 16, Lock::Password),
        ]
    } else {
        vec![
            of("Attic", 88, Lock::Password),
            of("Lighthouse 2.4", 86, Lock::Password),
            of("Birch and Sons", 60, Lock::Password),
            of("Café on the corner", 58, Lock::Open),
            of("campus", 20, Lock::Password),
        ]
    };

    Around {
        has_an_antenna: true,
        is_on: true,
        networks: std::iter::once(joined).chain(rest).collect(),
        tunnels: vec![Tunnel::unknown("Office")],
        takes_openvpn: true,
        ..Around::default()
    }
}

fn devices() -> Bluetooth {
    let mut worn = Peer::unknown("Aurora", Sort::Headphones, "AC:12:2F:6B:00:01");
    let mut keyboard = Peer::unknown("Desk keyboard", Sort::Keyboard, "AC:12:2F:6B:00:02");
    let mut mouse = Peer::unknown("Travel mouse", Sort::Mouse, "AC:12:2F:6B:00:03");
    let mut phone = Peer::unknown("Phone of Ines", Sort::Phone, "AC:12:2F:6B:00:04");
    let charge = |part, share| Charge {
        part,
        share,
        is_charging: false,
        place: None,
    };
    let mut all = Bluetooth::default();

    worn.is_joined = true;
    worn.is_known = true;
    worn.buds = Some(Buds {
        charges: vec![charge(BudPart::Left, 90), charge(BudPart::Right, 85)],
        mode: Some(ListeningMode::Transparency),
        modes: ListeningMode::ALL.to_vec(),
        ..Buds::default()
    });
    keyboard.is_known = true;
    mouse.is_known = true;
    phone.is_known = false;
    all.is_on = true;
    all.peers = vec![worn, keyboard, mouse, phone];
    all
}

fn sound(is_muted: bool) -> Sound {
    let device = |index, name: &str, share| Device {
        index,
        name: name.to_owned(),
        share,
        ..Device::default()
    };
    let player = |index, program: &str, icon: &str, share| Player {
        index,
        program: program.to_owned(),
        icon: Some(icon.to_owned()),
        share,
        ..Player::default()
    };

    Sound {
        outputs: vec![
            Device {
                is_chosen: true,
                is_muted,
                ..device(1, "Studio DAC", 0.62)
            },
            device(2, "Aurora headset", 0.4),
            device(3, "Living room screen", 0.4),
        ],
        inputs: vec![Device {
            is_chosen: true,
            ..device(4, "Podcast microphone", 0.72)
        }],
        players: vec![
            player(5, "Tidepool", "tidepool", 0.8),
            player(6, "Films", "vlc", 0.46),
            player(7, "Parley", "parley", 1.0),
        ],
        ..Sound::default()
    }
}

fn song(now: std::time::Instant) -> Playing {
    Playing {
        player: "tidepool".to_owned(),
        program: "Tidepool".to_owned(),
        title: "Evening on the Harbour".to_owned(),
        by: "The Lantern Keepers".to_owned(),
        icon: Some("tidepool".to_owned()),
        cover: Some("evening".to_owned()),
        is_playing: true,
        has_a_next: true,
        has_a_previous: true,
        timeline: Some(Timeline::of(
            Duration::from_secs(240),
            Duration::from_secs(91),
            now,
            Some("/track/1"),
        )),
    }
}

fn film() -> Playing {
    Playing {
        player: "vlc".to_owned(),
        program: "Films".to_owned(),
        title: "How boats are built, part two".to_owned(),
        icon: Some("vlc".to_owned()),
        ..Playing::default()
    }
}

fn missed(is_very_full: bool) -> Missed {
    let at = |hour: u64, minute: u64| {
        const MIDNIGHT: u64 = 1_798_844_400;

        MIDNIGHT + hour * 3600 + minute * 60
    };
    let badge_of = |id: &str| {
        let picture = crate::scenes::faces()
            .drawn(&Drawing {
                name: id.to_owned(),
                folder: None,
            })?
            .drawn_at(36)?;

        Some(vde_status::Image {
            width: picture.size.width,
            height: picture.size.height,
            bytes: picture.bytes,
        })
    };
    let notice = |id, icon: &str, program: &str, (summary, body): (&str, &str), came| Notice {
        id,
        program: program.to_owned(),
        summary: summary.to_owned(),
        body: body.to_owned(),
        badge: badge_of(icon),
        came,
        ..Notice::default()
    };

    let mut notices = vec![
        notice(
            1,
            "fetch",
            "Downloads",
            ("Flyer fonts.zip", "Saved to Downloads"),
            at(10, 42),
        ),
        notice(
            2,
            "mail",
            "Mailbox",
            (
                "Ferry tickets",
                "Your crossing leaves at 18:04 from pier 3.",
            ),
            at(11, 20),
        ),
    ];

    if is_very_full {
        notices.insert(
            0,
            notice(
                5,
                "driftsync",
                "Backups",
                ("Backup finished", "Skagerrak can be removed"),
                at(9, 10),
            ),
        );
        notices.push(notice(
            6,
            "ledger",
            "Calendar",
            (
                "Sound check with the brass band and everybody who carries something",
                "17:00, Small stage behind the old customs house",
            ),
            at(12, 0),
        ));
    }

    notices.extend([
        notice(
            3,
            "parley",
            "Parley",
            ("Festival crew", "Jonas: the lamps are up on the west pier"),
            at(13, 58),
        ),
        Notice {
            reply: Some("Reply to Ines".to_owned()),
            ..notice(
                4,
                "parley",
                "Parley",
                ("Ines", "Are you still coming to the harbour tonight?"),
                at(14, 31),
            )
        },
    ]);

    Missed {
        count: notices.len(),
        notices,
        quiet_suppressed_until: 0,
    }
}

fn connected(bar: &mut Offscreen<Panel>, is_very_full: bool) {
    let now = std::time::Instant::now();

    bar.app_mut().now = NOON_OF_THE_DRAWING.parse().unwrap();
    bar.app_mut().look_at_the_night();

    if let Some(faces) = &mut bar.app_mut().faces {
        faces.learn_a_drawing(
            Drawing {
                name: "evening".to_owned(),
                folder: None,
            },
            Some(evening().into()),
        );
    }

    for news in [
        wireless("Lighthouse"),
        News::Sound(Some(sound(false))),
        News::Battery(Some(Battery {
            share: 0.7,
            power: Power::Drains,
            lasts: Some(Duration::from_secs(220 * 60)),
        })),
        News::Profiles(Some(PowerProfiles {
            active: "balanced".to_owned(),
            offered: ["power-saver", "balanced", "performance"]
                .map(str::to_owned)
                .into(),
        })),
    ] {
        bar.says(Message::Heard(news));
    }

    bar.raises(quick::NAME);
    bar.says(Message::Network(network::Asked::Heard(Some(around(
        is_very_full,
    )))));
    bar.says(Message::Bluetooth(bluetooth::Asked::Heard(Told::State(
        Some(devices()),
    ))));
    bar.says(Message::Playing(vec![song(now)]));
    bar.says(Message::Quick(quick::Asked::Lit(vec![Light::of(
        "eDP-1", 0.8,
    )])));
}

fn disconnected(bar: &mut Offscreen<Panel>) {
    let mut off = Bluetooth::default();

    off.is_on = false;
    bar.says(Message::Playing(Vec::new()));
    bar.says(Message::Heard(wireless("")));
    bar.says(Message::Heard(News::Sound(Some(sound(true)))));
    bar.says(Message::Bluetooth(bluetooth::Asked::Heard(Told::State(
        Some(off),
    ))));
}

fn goes_to(bar: &mut Offscreen<Panel>, page: Page) {
    bar.says(Message::Quick(quick::Asked::Go(page)));
}

fn is_drawn(look: &str, appearance: Appearance, scale: f32, text: f64) {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    let mut settings = settings_of(appearance);

    settings.text.size = text;
    settings.night_light.is_on = true;
    settings.night_light.from = config::OfDay::at(14, 0);

    let scene = Scene {
        renderer: &renderer,
        settings,
        scale: scale * text as f32,
        length: 1600,
    };
    let drawn = |name: &str, is_very_full: bool, does: &dyn Fn(&mut Offscreen<Panel>)| {
        let mut bar = scene.bar(Vec::new(), false);

        connected(&mut bar, is_very_full);
        does(&mut bar);
        scene.takes(&format!("{look}{name}"), &mut bar);
    };

    drawn("quick", false, &|_| {});
    drawn("quick-players", false, &|bar| {
        let now = std::time::Instant::now();

        bar.says(Message::Playing(vec![song(now), film()]));
    });
    drawn("quick-bare", false, &disconnected);
    drawn("quick-wifi", false, &|bar| goes_to(bar, Page::Wifi));
    drawn("quick-wifi-full", true, &|bar| goes_to(bar, Page::Wifi));
    drawn("quick-wifi-asks", false, &|bar| {
        goes_to(bar, Page::Wifi);
        bar.says(Message::Network(network::Asked::Join(Box::new(
            Nearby::unknown("Birch and Sons", 60, Lock::Password),
        ))));
        bar.says(Message::Network(network::Asked::Typed(Secret::default())));
    });
    drawn("quick-bluetooth", false, &|bar| {
        goes_to(bar, Page::Bluetooth);
    });
    drawn("quick-bluetooth-failed", false, &|bar| {
        let keyboard = devices().peers.remove(1);
        let name = keyboard.name.clone();

        goes_to(bar, Page::Bluetooth);
        bar.says(Message::Bluetooth(bluetooth::Asked::Heard(Told::Ended(
            keyboard,
            Some(PeerFault::OutOfReach { name }),
        ))));
    });
    drawn("quick-sound", false, &|bar| goes_to(bar, Page::Sound));
    drawn("quick-battery", false, &|bar| goes_to(bar, Page::Power));
    drawn("quick-held", false, &|bar| {
        points_at(bar, crate::words::mute());

        let card = bar.raised().unwrap();
        let y = f64::from(bar.lies_at(crate::words::mute()).unwrap().y) + 14.0;
        let x = f64::from(card.x + card.width * 0.55);

        bar.points(vde_toolkit::wayland::Pointed::Moved { x, y });
        bar.points(vde_toolkit::wayland::Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
    });

    let centre = |name: &str, missed: Missed, is_quiet: bool| {
        let mut bar = scene.bar(Vec::new(), false);

        bar.app_mut().now = NOON_OF_THE_DRAWING.parse().unwrap();
        bar.raises(missed::NAME);
        bar.says(Message::Missed(missed::Asked::Heard(Some(missed))));

        if is_quiet {
            bar.app_mut().settings.notifications.is_quiet = true;
            bar.says(Message::TurnTheCalendar(0));
        }

        scene.takes(&format!("{look}{name}"), &mut bar);
    };

    centre("centre", missed(false), false);
    centre("centre-full", missed(true), true);
    centre("centre-empty", Missed::default(), false);
}

#[test]
#[ignore = "draws quick settings and the notification centre, to be held beside their drawing"]
fn the_panels_are_drawn_in_dark() {
    is_drawn("", Appearance::Dark, 2.0, 1.0);
}

#[test]
#[ignore = "draws quick settings and the notification centre, to be held beside their drawing"]
fn the_panels_are_drawn_in_light() {
    is_drawn("", Appearance::Light, 2.0, 1.0);
}

#[test]
#[ignore = "draws quick settings and the notification centre, to be held beside their drawing"]
fn the_panels_are_drawn_at_100_percent() {
    is_drawn("at-100-", Appearance::Dark, 1.0, 1.0);
}

#[test]
#[ignore = "draws quick settings and the notification centre, to be held beside their drawing"]
fn the_panels_are_drawn_at_125_percent() {
    is_drawn("at-125-", Appearance::Dark, 1.25, 1.0);
}

#[test]
#[ignore = "draws quick settings and the notification centre, to be held beside their drawing"]
fn the_panels_are_drawn_with_large_text() {
    is_drawn("large-", Appearance::Dark, 2.0, 1.5);
}

#[test]
#[ignore = "draws quick settings with tiles of every size, to be looked at"]
fn the_panels_are_drawn_with_tiles_of_every_size() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = settings_of(Appearance::Dark);

    settings
        .quick_menu
        .size(QuickTile::Network, TileSize::Large);

    for tile in [
        QuickTile::NightLight,
        QuickTile::Quiet,
        QuickTile::StaysLit,
        QuickTile::Tunnels,
    ] {
        settings.quick_menu.size(tile, TileSize::Small);
    }

    let scene = Scene {
        renderer: &renderer,
        settings,
        scale: 2.0,
        length: 1600,
    };
    let mut bar = scene.bar(Vec::new(), false);

    connected(&mut bar, false);
    bar.says(Message::Sound(vde_connections::sound::Asked::Mute(
        Of::Output(1),
    )));
    scene.takes("quick-sizes", &mut bar);
}

#[test]
#[ignore = "draws the phone tile and page in quick settings, to be looked at"]
fn the_phone_tile_and_page_are_drawn() {
    use vde_phones_client::{
        Battery as PhoneBattery, Device as PhoneDevice, DeviceKey, DeviceKind, Powers, State,
    };

    let out_dir = std::env::var("VDE_PHONE_SCENES_DIR").unwrap_or_else(|_| INTO.to_owned());

    fs::create_dir_all(&out_dir).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let sample_phones = State {
        devices: vec![
            PhoneDevice {
                key: DeviceKey([1; 32]),
                name: "Pixel 9".to_owned(),
                remote_name: "Pixel 9".to_owned(),
                kind: DeviceKind::Phone,
                system: "Android 15".to_owned(),
                version: "0.1.0".to_owned(),
                is_near: true,
                has_introduced: true,
                battery: Some(PhoneBattery {
                    percent: 72,
                    is_charging: true,
                }),
                may: Powers::DEFAULT_MAY,
                can: Powers::ALL,
                allows: Powers::ALL,
                sends_clipboard: false,
                last_used_secs: 200,
            },
            PhoneDevice {
                key: DeviceKey([2; 32]),
                name: "Harbour Tablet".to_owned(),
                remote_name: "Harbour Tablet".to_owned(),
                kind: DeviceKind::Tablet,
                system: "Android 15".to_owned(),
                version: "0.1.0".to_owned(),
                is_near: false,
                has_introduced: true,
                battery: None,
                may: Powers::DEFAULT_MAY,
                can: Powers::ALL,
                allows: Powers::ALL,
                sends_clipboard: false,
                last_used_secs: 100,
            },
        ],
        ..State::default()
    };

    for (name, appearance, scale, text, size, open_page) in [
        (
            "phone-dark-medium",
            Appearance::Dark,
            2.0,
            1.0,
            TileSize::Medium,
            false,
        ),
        (
            "phone-light-medium",
            Appearance::Light,
            2.0,
            1.0,
            TileSize::Medium,
            false,
        ),
        (
            "phone-dark-small",
            Appearance::Dark,
            2.0,
            1.0,
            TileSize::Small,
            false,
        ),
        (
            "phone-dark-large",
            Appearance::Dark,
            2.0,
            1.0,
            TileSize::Large,
            false,
        ),
        (
            "phone-light-large",
            Appearance::Light,
            2.0,
            1.0,
            TileSize::Large,
            false,
        ),
        (
            "phone-dark-text-15",
            Appearance::Dark,
            2.0,
            1.5,
            TileSize::Medium,
            false,
        ),
        (
            "phone-page-dark",
            Appearance::Dark,
            2.0,
            1.0,
            TileSize::Medium,
            true,
        ),
        (
            "phone-page-light",
            Appearance::Light,
            2.0,
            1.0,
            TileSize::Medium,
            true,
        ),
        (
            "phone-page-text-15",
            Appearance::Dark,
            2.0,
            1.5,
            TileSize::Medium,
            true,
        ),
    ] {
        let mut settings = settings_of(appearance);

        settings.text.size = text;
        settings.night_light.is_on = true;
        settings.night_light.from = config::OfDay::at(14, 0);
        settings.quick_menu.size(QuickTile::Phone, size);

        let scene = Scene {
            renderer: &renderer,
            settings,
            scale: scale * text as f32,
            length: 1600,
        };
        let mut bar = scene.bar(Vec::new(), false);

        connected(&mut bar, false);
        bar.says(Message::Phones(crate::phones::Asked::Heard(Some(
            sample_phones.clone(),
        ))));

        if open_page {
            goes_to(&mut bar, Page::Phone);
        }

        bar.waits(Duration::from_secs(2));

        let pixels = bar.pictured_raised(&renderer).unwrap().unwrap();
        let path = std::path::Path::new(&out_dir).join(format!("{name}.png"));

        vde_picture::write_a_png(&pixels, fs::File::create(path).unwrap()).unwrap();
    }
}
