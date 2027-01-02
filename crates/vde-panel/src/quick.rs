use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use vde_connections::{
    bluetooth::{self, Teeth},
    network::{self, Air},
    sound::{self, Fold},
};
use vde_dates::{Dates, Place, is_warm_at, warmth_changes_after};
use vde_status::{Battery, Light, LightsShown, Link, Network, Of, Playing, PowerProfiles, Sound};
use vde_taskbar::{icon_of_a_tile, name_of_a_tile};
use vde_toolkit::{
    Area, Awaited, Chip, Element, Ground, Heed, Lead, Leaf, Menus, Post, Quick as Part, Room,
    Slider, Square, Switch,
    config::{self, Aeroplane, NightLight, QuickPart, QuickTile, Settings},
    sheet::Change,
    theme::Appearance,
    wayland::Knob,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    Message,
    faces::Faces,
    flight::{Antennas, Flight},
    menus::entry,
    phones::{self, Phones},
    playing::{Block, Sought},
    power, words,
};

pub const NAME: &str = "quick";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Night {
    #[default]
    Off,
    Warm {
        until: Option<String>,
    },
    Later {
        from: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    Wifi,
    Tunnels,
    Bluetooth,
    Phone,
    Sound,
    Power,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Go(Page),
    Unfold(Option<Fold>),
    ChoosePlayer(String),
    Seek(String, Duration),
    Brighten(String, f32),
    Lit(Vec<Light>),
    Fly(bool),
    NotFlown(u64),
    NotLetFly(String),
    Warm(bool),
    Takes(Knob),
    PicksAColor,
    Stands(Option<Place>),
    Remembered(Option<Aeroplane>),
    Tick,
}

pub struct Seen<'a> {
    pub sound: Option<&'a Sound>,
    pub network: Option<&'a Network>,
    pub battery: Option<Battery>,
    pub profiles: Option<&'a PowerProfiles>,
    pub air: &'a Air,
    pub teeth: &'a Teeth,
    pub phones: &'a Phones,
    pub playing: &'a [Playing],
    pub faces: Option<&'a Faces>,
    pub is_quiet: bool,
    pub quiet_about: String,
    pub stays_lit: bool,
    pub night: Night,
    pub now: Instant,
    pub settings: &'a Settings,
}

#[derive(Debug, Default)]
pub struct Quick {
    pub page: Page,
    pub flight: Flight,
    unfolded: Option<Fold>,
    chosen: Option<String>,
    paused_here: Option<String>,
    sought: Option<Sought>,
    lights: LightsShown,
    ticks: Option<Arc<AtomicBool>>,
}

impl Night {
    pub fn of(
        night_light: &NightLight,
        place: Option<&Place>,
        dates: &Dates,
        now: &ZonedDateTime,
    ) -> Self {
        let turns = warmth_changes_after(night_light, place, now)
            .map(|turns| dates.time(turns.to_zoned_datetime(now.time_zone().clone()).time()));

        if !night_light.is_on {
            Self::Off
        } else if is_warm_at(night_light, place, now) {
            Self::Warm { until: turns }
        } else {
            Self::Later { from: turns }
        }
    }

    fn about(&self) -> String {
        match self {
            Self::Off => String::new(),
            Self::Warm { until: Some(until) } => words::until(until),
            Self::Later { from: Some(from) } => words::from_then(from),
            Self::Warm { until: None } | Self::Later { from: None } => common::on().to_owned(),
        }
    }
}

impl Page {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Wifi => "wifi",
            Self::Tunnels => "tunnels",
            Self::Bluetooth => "bluetooth",
            Self::Phone => "phone",
            Self::Sound => "sound",
            Self::Power => "power",
        }
    }
}

impl Quick {
    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.unfolded = None;
    }

    pub fn close(&mut self) {
        self.go(Page::Home);
        self.sought = None;
        self.keep_time_for(false, |_| {});
    }

    pub fn unfold(&mut self, fold: Option<Fold>) {
        self.unfolded = fold;
    }

    pub fn choose(&mut self, player: String) {
        self.chosen = Some(player);
    }

    pub fn paused_here(&mut self, player: String) {
        self.paused_here = Some(player);
    }

    pub fn sought(&mut self, player: String, to: Duration, now: Instant) {
        self.sought = Some(Sought {
            player,
            to,
            at: now,
        });
    }

    pub fn lit(&mut self, lights: Vec<Light>) {
        self.lights.become_known(lights);
    }

    pub fn brighten(&mut self, screen: &str, share: f32) {
        self.lights.put(screen, share);
    }

    pub fn current<'a>(&self, playing: &'a [Playing]) -> Option<&'a Playing> {
        self.chosen
            .as_ref()
            .and_then(|chosen| playing.iter().find(|playing| playing.player == *chosen))
            .or_else(|| playing.first())
    }

    pub fn in_the_bar<'a>(&self, playing: &'a [Playing]) -> Option<&'a Playing> {
        let current = self.current(playing).filter(|current| current.is_playing);
        let paused_here = || {
            let paused = self.paused_here.as_ref()?;

            playing.iter().find(|playing| playing.player == *paused)
        };

        current
            .or_else(|| playing.iter().find(|playing| playing.is_playing))
            .or_else(paused_here)
    }

    pub fn moves(&self, playing: &[Playing]) -> bool {
        self.page == Page::Home
            && self
                .current(playing)
                .is_some_and(|current| current.is_playing && current.timeline.is_some())
    }

    pub fn keep_time_for(&mut self, moves: bool, tick: impl Fn(Arc<AtomicBool>)) {
        match (&self.ticks, moves) {
            (None, true) => {
                let goes_on = Arc::new(AtomicBool::new(true));

                tick(Arc::clone(&goes_on));
                self.ticks = Some(goes_on);
            }

            (Some(goes_on), false) => {
                goes_on.store(false, Ordering::Relaxed);
                self.ticks = None;
            }

            _ => {}
        }
    }

    pub fn leaf(&self, seen: &Seen<'_>) -> Leaf<Message> {
        const WIDE: f32 = 372.0;
        const TALLEST: f32 = 720.0;
        const GROWS_TO: f32 = 1.3;

        let back = || Message::Quick(Asked::Go(Page::Home));
        let network_settings = || Message::OpenTheSettings("Network");

        let view = match self.page {
            Page::Home => Element::stacked(vec![Part::Arriving("home", 0, self.home(seen)).into()]),

            Page::Wifi => Element::stacked(vec![arriving(
                "wifi",
                seen.air.page(seen.network, back(), network_settings()),
            )]),

            Page::Tunnels => {
                let is_of_the_cable_too =
                    antennas(seen).wifi.is_none() || seen.air.has_a_cable_waiting();
                let settings = if is_of_the_cable_too {
                    network_settings()
                } else {
                    Message::OpenTheSettings("VPN")
                };

                Element::stacked(vec![arriving(
                    "tunnels",
                    seen.air
                        .tunnels_page(seen.network, is_of_the_cable_too, back(), settings),
                )])
            }

            Page::Bluetooth => Element::stacked(vec![arriving(
                "bluetooth",
                seen.teeth
                    .page(back(), Message::OpenTheSettings("Bluetooth")),
            )]),

            Page::Phone => Element::stacked(vec![arriving(
                "phone",
                phones::page(
                    seen.phones.devices(),
                    back(),
                    Message::OpenTheSettings(config::Page::Phones.id()),
                ),
            )]),

            Page::Sound => {
                let page = sound::Page {
                    sound: seen.sound,
                    unfolded: self.unfolded,
                    unfold: |fold| Message::Quick(Asked::Unfold(fold)),
                    picture_of: |player: &vde_status::Player| {
                        seen.faces?.of(player.icon.as_deref()?)?.picture.clone()
                    },
                    back: back(),
                    settings: Message::OpenTheSettings("Sound"),
                };

                Element::stacked(vec![arriving("sound", page.view())])
            }

            Page::Power => Element::stacked(vec![arriving(
                "power",
                power::page(
                    seen.battery,
                    seen.profiles,
                    back(),
                    Message::OpenTheSettings("Power and lock"),
                ),
            )]),
        };

        Leaf {
            view,
            wide: WIDE * (seen.settings.text.share() as f32).clamp(1.0, GROWS_TO),
            tallest: TALLEST,
        }
    }

    fn home(&self, seen: &Seen<'_>) -> Element<Message> {
        const BETWEEN: f32 = 10.0;
        const AROUND: Room = Room {
            before: 10.0,
            after: 10.0,
            above: 12.0,
            below: 8.0,
        };

        let block = self.current(seen.playing).map(|current| {
            Block {
                current,
                all: seen.playing,
                sought: self.sought.as_ref(),
                faces: seen.faces,
                now: seen.now,
            }
            .view()
        });
        let tiles = self.tiles(seen);

        let is_wanted = |part| seen.settings.quick_menu.parts.contains(&part);
        let volume = volume(seen.sound).filter(|_| is_wanted(QuickPart::Volume));

        let mut made = [
            (QuickPart::Player, block),
            (
                QuickPart::Tiles,
                (!tiles.is_empty()).then(|| Part::Pairs(tiles).into()),
            ),
            (QuickPart::Volume, volume),
            (QuickPart::Brightness, self.brightness()),
        ];

        let parts = in_runs(&seen.settings.quick_menu.parts)
            .map(|run| {
                let shown: Vec<Element<Message>> = run
                    .iter()
                    .filter_map(|part| {
                        let shown = made.iter_mut().find(|(known, _)| known == part)?.1.take()?;

                        Some(Element::gliding(format!("{part:?}"), shown))
                    })
                    .collect();

                (!shown.is_empty()).then(|| Element::stacked(shown))
            })
            .chain([listening(seen.sound).map(|row| Element::gliding("listening", row))])
            .collect::<Vec<_>>();
        let body = parts
            .into_iter()
            .flatten()
            .flat_map(|part| [Element::gap(BETWEEN), part])
            .skip(1)
            .collect();
        let body = Area {
            menu: Some(menu_of_the_page()),
            ground: Ground::Backdrop,
            ..Area::of("quick settings", Element::stacked(body))
        };

        Element::stacked(vec![
            Element::with_room(AROUND, body.into()),
            Part::Footed(foot(seen)).into(),
        ])
    }

    fn tiles(&self, seen: &Seen<'_>) -> Vec<Element<Message>> {
        let chosen = &seen.settings.quick_menu.tiles;

        chosen
            .iter()
            .flat_map(|tile| self.tiles_of(*tile, seen))
            .collect()
    }

    fn tiles_of(&self, tile: QuickTile, seen: &Seen<'_>) -> Vec<Element<Message>> {
        let antennas = antennas(seen);
        let size = seen.settings.quick_menu.size_of(tile);
        let plain = |name: &str| Switch {
            size,
            icon: icon_of_a_tile(tile),
            name: name.to_owned(),
            about: String::new(),
            is_on: false,
            is_working: false,
            failed: None,
            means: None,
            deeper: None,
            menu: Some(menu_of_a_tile(tile)),
        };
        let named = || plain(name_of_a_tile(tile));
        let switched = |is_on: bool, means| Switch {
            is_on,
            means: Some(means),
            ..named()
        };
        let pressed = |knob| Switch {
            about: words::quick_take_one().to_owned(),
            means: Some(Message::Quick(Asked::Takes(knob))),
            ..named()
        };

        let tile = match tile {
            QuickTile::Network => {
                let cable = || Switch {
                    icon: Icon::Cable,
                    ..plain(common::network())
                };
                let network = match antennas.wifi {
                    Some(is_on) => Some(wifi_tile(is_on, seen, named())),
                    None => seen.network.map(|network| cable_tile(network, cable())),
                };
                let waiting_cable = seen
                    .network
                    .filter(|_| antennas.wifi.is_some() && seen.air.has_a_cable_waiting())
                    .map(|network| cable_tile(network, cable()));

                return network
                    .into_iter()
                    .chain(waiting_cable)
                    .map(Element::from)
                    .collect();
            }

            QuickTile::Bluetooth => seen
                .teeth
                .state()
                .map(|_| bluetooth_tile(seen.teeth, named())),
            QuickTile::Tunnels => antennas.wifi.and_then(|_| tunnels_tile(seen.air, named())),
            QuickTile::Phone => phones::tile(seen.phones.devices(), named()),

            QuickTile::Airplane => antennas.are_any().then(|| {
                let is_on = self.flight.is_on(antennas);

                awaited_tile(named(), (is_on, self.flight.awaited()), |is_on| {
                    Message::Quick(Asked::Fly(is_on))
                })
            }),

            QuickTile::NightLight => {
                let is_warmed = seen.night != Night::Off;

                Some(Part::Switch(Switch {
                    about: seen.night.about(),
                    ..switched(is_warmed, Message::Quick(Asked::Warm(!is_warmed)))
                }))
            }

            QuickTile::Quiet => Some(Part::Switch(Switch {
                about: seen.quiet_about.clone(),
                ..switched(seen.is_quiet, Message::Quiet(!seen.is_quiet))
            })),

            QuickTile::StaysLit => Some(Part::Switch(switched(
                seen.stays_lit,
                Message::StayLit(!seen.stays_lit),
            ))),

            QuickTile::Dark => {
                let is_dark = seen.settings.appearance == Appearance::Dark;

                Some(Part::Switch(switched(
                    is_dark,
                    turned_dark(!is_dark).into(),
                )))
            }

            QuickTile::Screenshot => Some(Part::Switch(pressed(Knob::Picture))),
            QuickTile::Recording => Some(Part::Switch(pressed(Knob::Film))),
            QuickTile::ColorPicker => Some(Part::Switch(Switch {
                about: words::quick_pick_a_color().to_owned(),
                means: Some(Message::Quick(Asked::PicksAColor)),
                ..named()
            })),
        };

        tile.map(Element::from).into_iter().collect()
    }

    fn brightness(&self) -> Option<Element<Message>> {
        let are_several = self.lights.all().len() > 1;

        let brightness: Vec<Element<Message>> = self
            .lights
            .all()
            .iter()
            .map(|light| {
                let share = light.share();
                let screen = light.screen.clone();
                let key = format!("brightness {screen}");
                let lead = if are_several {
                    Lead::Named {
                        icon: Icon::Sun,
                        picture: None,
                        name: name_of(light),
                        is_long: true,
                    }
                } else {
                    Lead::Press {
                        icon: Icon::Sun,
                        means: None,
                        told: String::new(),
                    }
                };

                let slider = Part::Slider(Slider {
                    key: key.clone(),
                    lead,
                    number: sound::number_of(share),
                    said: sound::percent(share),
                    is_muted: false,
                    slid: Rc::new(move |share| {
                        Message::Quick(Asked::Brighten(screen.clone(), share as f32))
                    }),
                    end: None,
                    keeps_room: true,
                });

                Element::gliding(key, slider.into())
            })
            .collect();

        (!brightness.is_empty()).then(|| Element::stacked(brightness))
    }
}

fn volume(sound: Option<&Sound>) -> Option<Element<Message>> {
    sound.and_then(Sound::output).map(|output| {
        let of = Of::Output(output.index);
        let told = if output.is_muted {
            words::make_it_heard()
        } else {
            words::mute()
        };

        Part::Slider(Slider {
            key: "volume".to_owned(),
            lead: Lead::Press {
                icon: sound::icon_of(output.share, output.is_muted),
                means: Some(Message::Sound(sound::Asked::Mute(of))),
                told: told.to_owned(),
            },
            number: sound::number_of(output.share),
            said: sound::percent(output.share),
            is_muted: output.is_muted,
            slid: Rc::new(move |share| Message::Sound(sound::Asked::Put(of, share as f32))),
            end: Some((
                Icon::Right,
                Message::Quick(Asked::Go(Page::Sound)),
                common::sound().to_owned(),
            )),
            keeps_room: true,
        })
        .into()
    })
}

fn in_runs(parts: &[QuickPart]) -> impl Iterator<Item = &[QuickPart]> {
    let is_slid = |part: &QuickPart| matches!(part, QuickPart::Volume | QuickPart::Brightness);

    parts.chunk_by(move |one, next| is_slid(one) && is_slid(next))
}

fn turned_dark(is_dark: bool) -> Change {
    Change::by(move |settings| {
        settings.day.follows = false;
        settings.appearance = if is_dark {
            Appearance::Dark
        } else {
            Appearance::Light
        };
    })
}

fn customize(tile: Option<QuickTile>) -> Entry<Message> {
    entry(
        Icon::Sliders,
        words::customize_in_settings().to_owned(),
        Message::ArrangeTheQuickSettings(tile),
    )
}

fn menu_of_the_page() -> Menus<Message> {
    Rc::new(|| vec![vec![customize(None)]])
}

fn menu_of_a_tile(tile: QuickTile) -> Menus<Message> {
    const fn page_of(tile: QuickTile) -> Option<config::Page> {
        match tile {
            QuickTile::Network => Some(config::Page::Network),
            QuickTile::Bluetooth => Some(config::Page::Bluetooth),
            QuickTile::Tunnels => Some(config::Page::Vpn),
            QuickTile::Phone => Some(config::Page::Phones),
            QuickTile::NightLight => Some(config::Page::Screens),
            QuickTile::Quiet => Some(config::Page::Notifications),
            QuickTile::StaysLit => Some(config::Page::Rest),
            QuickTile::Dark => Some(config::Page::Appearance),

            QuickTile::Screenshot | QuickTile::Recording | QuickTile::ColorPicker => {
                Some(config::Page::Pictures)
            }

            QuickTile::Airplane => None,
        }
    }

    Rc::new(move || {
        let settings = page_of(tile).map(|page| {
            entry(
                Icon::Settings,
                words::item_settings(name_of_a_tile(tile)),
                Message::OpenTheSettings(page.id()),
            )
        });

        vec![settings.into_iter().collect(), vec![customize(Some(tile))]]
            .into_iter()
            .filter(|group: &Vec<Entry<Message>>| !group.is_empty())
            .collect()
    })
}

pub fn antennas(seen: &Seen<'_>) -> Antennas {
    let radios = seen
        .network
        .map(|network| network.radios)
        .unwrap_or_default();

    Antennas {
        wifi: radios.wifi,
        bluetooth: seen.teeth.state().map(|state| state.is_on),
        broadband: radios.broadband,
    }
}

fn arriving(name: &'static str, page: Element<Message>) -> Element<Message> {
    Part::Arriving(name, 1, page).into()
}

fn wifi_tile(is_on: bool, seen: &Seen<'_>, tile: Switch<Message>) -> Part<Message> {
    let about = match (is_on, seen.network) {
        (false, _) => String::new(),
        (true, Some(network)) => about_the_wifi(network),
        (true, None) => common::on().to_owned(),
    };
    let is_to_be_on = seen.air.wifi().is_on(is_on);

    let tile = Switch {
        icon: if is_to_be_on { Icon::Strong } else { Icon::Cut },
        about,
        deeper: Some(Message::Quick(Asked::Go(Page::Wifi))),
        ..tile
    };

    awaited_tile(tile, (is_on, seen.air.wifi()), |is_on| {
        Message::Network(network::Asked::Turn(is_on))
    })
}

fn awaited_tile(
    tile: Switch<Message>,
    (is_on, awaited): (bool, &Awaited),
    turned: impl FnOnce(bool) -> Message,
) -> Part<Message> {
    let is_on = awaited.is_on(is_on);
    let about = awaited
        .word_or_what_failed()
        .map_or_else(|| tile.about.clone(), str::to_owned);

    Part::Switch(Switch {
        about,
        is_on,
        is_working: awaited.is_working(),
        failed: awaited.failed().map(str::to_owned),
        means: Some(turned(!is_on)),
        ..tile
    })
}

fn about_the_wifi(network: &Network) -> String {
    match network.link {
        Link::Wireless { .. } if !network.name.is_empty() => network.name.clone(),
        Link::Joining => words::connecting().to_owned(),
        _ => words::not_connected().to_owned(),
    }
}

fn cable_tile(network: &Network, tile: Switch<Message>) -> Part<Message> {
    let is_wired = network.link == Link::Wired;
    let about = match network.link {
        Link::Wired => words::by_cable().to_owned(),
        Link::Joining => words::connecting().to_owned(),
        Link::Cut | Link::Wireless { .. } => words::not_connected().to_owned(),
    };
    let go = Message::Quick(Asked::Go(Page::Tunnels));

    Part::Switch(Switch {
        about,
        is_on: is_wired,
        means: Some(go.clone()),
        deeper: Some(go),
        ..tile
    })
}

fn bluetooth_tile(teeth: &Teeth, tile: Switch<Message>) -> Part<Message> {
    let is_on = teeth.state().is_some_and(|state| state.is_on);
    let joined = teeth
        .state()
        .and_then(|state| state.peers.iter().find(|peer| peer.is_joined))
        .filter(|_| is_on);
    let is_to_be_on = teeth.turning().is_on(is_on);

    let tile = Switch {
        icon: if is_to_be_on {
            Icon::Bluetooth
        } else {
            Icon::NoBluetooth
        },
        about: joined.map_or_else(String::new, |peer| peer.name.clone()),
        deeper: Some(Message::Quick(Asked::Go(Page::Bluetooth))),
        ..tile
    };

    awaited_tile(tile, (is_on, teeth.turning()), |is_on| {
        Message::Bluetooth(bluetooth::Asked::Turn(is_on))
    })
}

fn tunnels_tile(air: &Air, tile: Switch<Message>) -> Option<Part<Message>> {
    let go = Message::Quick(Asked::Go(Page::Tunnels));

    if air.around()?.tunnels.is_empty() {
        return None;
    }

    let Some(tunnel) = air.tunnel_of_the_tile() else {
        return Some(Part::Switch(Switch {
            means: Some(go.clone()),
            deeper: Some(go),
            ..tile
        }));
    };
    let about = match air.standing(tunnel) {
        Some(standing) if !matches!(standing.tone, vde_toolkit::Tone::Accent) => {
            standing.first.to_owned()
        }

        _ if tunnel.is_on() => tunnel.name.clone(),
        _ => String::new(),
    };
    let turned = Message::Network(network::Asked::Turned(Box::new(tunnel.clone())));

    let tile = Switch {
        icon: if tunnel.is_on() {
            Icon::Shield
        } else {
            Icon::Unshielded
        },
        about,
        deeper: Some(go),
        ..tile
    };

    Some(awaited_tile(
        tile,
        (tunnel.is_on(), &air.tunnel(&tunnel.name)),
        |_| turned,
    ))
}

fn listening(sound: Option<&Sound>) -> Option<Element<Message>> {
    let sound = sound?;
    let first = sound.listeners.first()?;

    let input = sound
        .inputs
        .iter()
        .find(|input| input.index == first.input)?;
    let others = sound.listeners.len() - 1;

    let (icon, text, press) = if input.is_muted {
        let text = if others == 0 {
            words::cannot_hear_you(&first.program)
        } else {
            words::more_cannot_hear_you(others, &first.program)
        };

        (Icon::MicrophoneOff, text, words::unmute())
    } else {
        let text = if others == 0 {
            words::using_microphone(&first.program)
        } else {
            words::more_using_microphone(others, &first.program)
        };

        (Icon::Microphone, text, words::mute())
    };

    Some(
        Part::Heed(Heed {
            icon,
            text,
            press: Some((
                press.to_owned(),
                Message::Sound(sound::Asked::Mute(Of::Input(input.index))),
            )),
        })
        .into(),
    )
}

fn foot(seen: &Seen<'_>) -> Element<Message> {
    let power = || Message::Quick(Asked::Go(Page::Power));
    let charge = seen.battery.map(|battery| {
        let (icon, tone) = power::sign_in_the_foot(battery);
        let (share, aside) = power::told_in_the_foot(battery);

        Chip {
            icon: Some(icon),
            is_flat: true,
            tone,
            aside,
            ..Chip::of(share, power())
        }
    });
    let profile = || {
        let profiles = seen
            .profiles
            .filter(|profiles| !profiles.offered.is_empty())?;

        Some(Chip {
            icon: Some(power::icon_of_a_profile(&profiles.active)),
            is_flat: true,
            ..Chip::of(PowerProfiles::label_of(&profiles.active), power())
        })
    };

    let first = charge
        .or_else(profile)
        .map(|chip| Element::from(Part::Chip(chip)));
    let signs = Part::Signs(vec![
        Square {
            icon: Icon::Pencil,
            means: Some(Message::ArrangeTheQuickSettings(None)),
            told: words::customize_in_settings().to_owned(),
        },
        Square {
            icon: Icon::Settings,
            means: Some(Message::OpenTheSettings("")),
            told: common::settings().to_owned(),
        },
    ]);

    Element::row(
        first
            .into_iter()
            .chain([Element::Spread, signs.into()])
            .collect(),
    )
}

fn name_of(light: &Light) -> String {
    match &light.name {
        Some(name) => name.clone(),
        None if light.is_built_in() => words::built_in_screen().to_owned(),
        None => light.screen.clone(),
    }
}

pub fn tick_every_second(post: Post<Message>, goes_on: Arc<AtomicBool>) {
    const A_SECOND: Duration = Duration::from_secs(1);

    thread::spawn(move || {
        while goes_on.load(Ordering::Relaxed) {
            thread::sleep(A_SECOND);

            let is_wanted = goes_on.load(Ordering::Relaxed);

            if !is_wanted || !post.send(Message::Quick(Asked::Tick)) {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use jiff::civil::date;
    use vde_connections::{
        bluetooth::{self, Teeth},
        network::{self, Air},
        sound,
    };
    use vde_dates::Dates;
    use vde_status::{
        Around, Bluetooth, Device, Light, Link, Listener, Nearby, Network, Of, Playing, Radios,
        Sound, Timeline, Told, Tunnel,
    };
    use vde_toolkit::{
        Desk, Element, Menus, Quick as Part,
        config::{Hours, NightLight, QuickTile, Settings, When},
        widgets::Icon,
    };

    use super::{
        Asked, Night, Page, Phones, Quick, Seen, listening, menu_of_a_tile, menu_of_the_page,
        volume,
    };
    use crate::Message;

    struct Computer {
        sound: Option<Sound>,
        network: Option<Network>,
        air: Air,
        teeth: Teeth,
        phones: Phones,
        playing: Vec<Playing>,
        now: Instant,
        settings: Settings,
    }

    impl Computer {
        fn bare() -> Self {
            Self {
                sound: None,
                network: None,
                air: Air::default(),
                teeth: Teeth::default(),
                phones: Phones::default(),
                playing: Vec::new(),
                now: Instant::now(),
                settings: Settings::default(),
            }
        }

        fn seen(&self) -> Seen<'_> {
            Seen {
                sound: self.sound.as_ref(),
                network: self.network.as_ref(),
                battery: None,
                profiles: None,
                air: &self.air,
                teeth: &self.teeth,
                phones: &self.phones,
                playing: &self.playing,
                faces: None,
                is_quiet: false,
                quiet_about: String::new(),
                stays_lit: false,
                night: Night::Off,
                now: self.now,
                settings: &self.settings,
            }
        }
    }

    fn network(link: Link, name: &str, wifi: Option<bool>) -> Network {
        Network {
            link,
            name: name.to_owned(),
            reaches_the_internet: true,
            radios: Radios {
                wifi,
                broadband: None,
            },
        }
    }

    fn microphone(is_muted: bool, listeners: &[&str]) -> Sound {
        Sound {
            inputs: vec![Device {
                index: 10,
                name: "Built-in microphone".to_owned(),
                is_muted,
                ..Device::default()
            }],
            listeners: listeners
                .iter()
                .map(|program| Listener {
                    program: (*program).to_owned(),
                    input: 10,
                    ..Listener::default()
                })
                .collect(),
            ..Sound::default()
        }
    }

    fn tiles(quick: &Quick, computer: &Computer) -> Vec<(String, String, bool)> {
        quick
            .tiles(&computer.seen())
            .iter()
            .filter_map(|tile| match tile {
                Element::Quick(part) => match &**part {
                    Part::Switch(toggle) => Some((
                        toggle.name.clone(),
                        toggle.about.clone(),
                        toggle.deeper.is_some(),
                    )),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn parts<'a>(element: &'a Element<Message>, into: &mut Vec<&'a Part<Message>>) {
        match element {
            Element::Quick(part) => {
                into.push(part);

                match &**part {
                    Part::Boxed(inner) | Part::Footed(inner) | Part::Arriving(.., inner) => {
                        parts(inner, into);
                    }

                    _ => {}
                }
            }

            Element::Several(_, inner) => {
                for element in inner {
                    parts(element, into);
                }
            }

            Element::Area(area) => parts(&area.inner, into),

            Element::Around(_, inner)
            | Element::Middle(inner)
            | Element::AtMost(_, inner)
            | Element::Gliding(_, inner) => {
                parts(inner, into);
            }

            _ => {}
        }
    }

    fn position(quick: &Quick, computer: &Computer) -> (String, String, Option<Message>) {
        let leaf = quick.leaf(&computer.seen());
        let mut found = Vec::new();

        parts(&leaf.view, &mut found);

        found
            .iter()
            .find_map(|part| match part {
                Part::Seek(seek) => Some((
                    seek.gone.clone(),
                    seek.whole.clone(),
                    seek.sought.as_ref().map(|sought| sought(0.5)),
                )),
                _ => None,
            })
            .unwrap()
    }

    fn paused_song(now: Instant) -> Playing {
        Playing {
            player: "org.mpris.MediaPlayer2.music".to_owned(),
            program: "Music".to_owned(),
            title: "Volare".to_owned(),
            timeline: Some(Timeline::of(
                Duration::from_secs(240),
                Duration::from_secs(30),
                now,
                Some("/track/1"),
            )),
            ..Playing::default()
        }
    }

    #[test]
    fn a_tile_is_shown_only_for_what_the_computer_has() {
        let quick = Quick::default();
        let mut computer = Computer::bare();

        assert_eq!(
            tiles(&quick, &computer),
            [
                ("Night light".to_owned(), String::new(), false),
                ("Do not disturb".to_owned(), String::new(), false),
                ("Keep screen on".to_owned(), String::new(), false)
            ]
        );

        computer.network = Some(network(Link::Wired, "Office", None));

        let names = |computer: &Computer| -> Vec<String> {
            tiles(&quick, computer)
                .into_iter()
                .map(|(name, ..)| name)
                .collect()
        };

        assert_eq!(
            names(&computer),
            ["Network", "Night light", "Do not disturb", "Keep screen on"]
        );

        computer.network = Some(network(Link::Cut, "", Some(true)));

        assert_eq!(
            names(&computer),
            ["Wi-Fi", "Night light", "Do not disturb", "Keep screen on"]
        );

        let mut bluetooth = Bluetooth::default();

        bluetooth.is_on = true;
        computer
            .teeth
            .take(bluetooth::Asked::Heard(Told::State(Some(bluetooth))));

        assert_eq!(
            names(&computer),
            [
                "Wi-Fi",
                "Bluetooth",
                "Night light",
                "Do not disturb",
                "Keep screen on"
            ]
        );
    }

    #[test]
    fn a_right_click_leads_to_the_page_in_settings_and_from_a_tile_to_that_tile() {
        let means = |menu: Menus<Message>| -> Vec<Message> {
            menu()
                .into_iter()
                .flatten()
                .map(|entry| entry.means)
                .collect()
        };

        assert!(matches!(
            means(menu_of_the_page()).as_slice(),
            [Message::ArrangeTheQuickSettings(None)]
        ));
        assert!(matches!(
            means(menu_of_a_tile(QuickTile::Bluetooth)).as_slice(),
            [
                Message::OpenTheSettings("Bluetooth"),
                Message::ArrangeTheQuickSettings(Some(QuickTile::Bluetooth))
            ]
        ));
    }

    #[test]
    fn a_tile_that_is_switched_keeps_its_place() {
        let quick = Quick::default();
        let mut computer = Computer::bare();
        let names = |computer: &Computer| -> Vec<String> {
            tiles(&quick, computer)
                .into_iter()
                .map(|(name, ..)| name)
                .collect()
        };

        computer.network = Some(network(Link::Cut, "", Some(false)));

        let before = names(&computer);

        computer.network = Some(network(
            Link::Wireless { strength: 80 },
            "Cabin",
            Some(true),
        ));

        assert_eq!(names(&computer), before);
    }

    #[test]
    fn a_cable_that_waits_has_a_tile_of_its_own_beside_the_one_of_wifi() {
        let mut computer = Computer::bare();
        let waiting = Around {
            has_an_antenna: true,
            cabled: vec![Nearby::by_cable("Desk")],
            ..Around::default()
        };

        computer.network = Some(network(Link::Cut, "", Some(true)));
        computer.air.take(
            network::Asked::Heard(Some(waiting)),
            &Desk::<network::Asked>::default().post(),
        );

        let names: Vec<String> = tiles(&Quick::default(), &computer)
            .into_iter()
            .map(|(name, ..)| name)
            .collect();

        assert_eq!(names[..2], ["Wi-Fi", "Network"]);
    }

    #[test]
    fn the_tile_of_the_tunnels_turns_the_one_that_is_on_or_else_the_one_used_last() {
        let tunnel = |name: &str, last_used, is_open| {
            let mut tunnel = Tunnel::unknown(name);

            tunnel.last_used = last_used;
            tunnel.is_open = is_open;
            tunnel
        };
        let about = |tunnels: Vec<Tunnel>| {
            let mut computer = Computer::bare();
            let around = Around {
                has_an_antenna: true,
                tunnels,
                ..Around::default()
            };

            computer.network = Some(network(Link::Cut, "", Some(true)));
            computer.air.take(
                network::Asked::Heard(Some(around)),
                &Desk::<network::Asked>::default().post(),
            );

            computer
                .air
                .tunnel_of_the_tile()
                .map(|tunnel| tunnel.name.clone())
        };
        let named = |name: &str| Some(name.to_owned());

        assert_eq!(
            about(vec![
                tunnel("Home", 7, false),
                tunnel("Office", 9, false),
                tunnel("Lab", 0, false),
            ]),
            named("Office")
        );
        assert_eq!(
            about(vec![tunnel("Home", 7, true), tunnel("Office", 9, false)]),
            named("Home")
        );
        assert_eq!(about(vec![tunnel("Home", 0, false)]), named("Home"));
        assert_eq!(
            about(vec![tunnel("Home", 0, false), tunnel("Lab", 0, false)]),
            None
        );
    }

    #[test]
    fn the_night_light_says_when_the_screens_turn_warm_and_when_they_stop() {
        let night_light = NightLight {
            is_on: true,
            ..NightLight::default()
        };
        let dates = Dates::of_the_person(Hours::TwentyFour);
        let about_at = |night_light: &NightLight, hour| {
            let now = date(2026, 3, 2).at(hour, 30, 0, 0).in_tz("UTC").unwrap();

            Night::of(night_light, None, &dates, &now).about()
        };
        let always = NightLight {
            when: When::Always,
            ..night_light
        };

        assert_eq!(about_at(&night_light, 12), "From 20:00");
        assert_eq!(about_at(&night_light, 23), "Until 07:00");
        assert_eq!(about_at(&always, 12), "On");
        assert_eq!(about_at(&NightLight::default(), 23), "");
    }

    #[test]
    fn sliders_are_left_out_where_there_is_no_sound_and_no_backlight() {
        let mut quick = Quick::default();
        let computer = Computer::bare();

        assert!(volume(computer.seen().sound).is_none() && quick.brightness().is_none());

        quick.lit(vec![Light::of("DP-1", 0.4)]);

        assert!(quick.brightness().is_some());
    }

    #[test]
    fn a_slider_in_hand_is_not_pulled_back_by_what_was_told_before() {
        let mut quick = Quick::default();
        let two = |share| vec![Light::of("DP-1", share), Light::of("DP-2", 1.0)];
        let shares =
            |quick: &Quick| -> Vec<f32> { quick.lights.all().iter().map(Light::share).collect() };

        quick.lit(two(0.4));
        quick.brighten("DP-1", 0.7);
        quick.lit(two(0.6));

        assert_eq!(shares(&quick), [0.7, 1.0]);

        quick.lit(vec![Light::of("DP-2", 0.2)]);

        assert_eq!(shares(&quick), [0.2]);
    }

    #[test]
    fn a_program_using_the_microphone_is_named_and_can_be_muted() {
        let told = |sound: &Sound| {
            let Some(Element::Quick(part)) = listening(Some(sound)) else {
                return None;
            };
            let Part::Heed(heed) = *part else {
                return None;
            };
            let (press, means) = heed.press?;
            let mutes_it = matches!(means, Message::Sound(sound::Asked::Mute(Of::Input(10))));

            mutes_it.then_some((heed.icon, heed.text, press))
        };

        assert!(listening(Some(&microphone(false, &[]))).is_none());
        assert_eq!(
            told(&microphone(false, &["Chat"])),
            Some((
                Icon::Microphone,
                "Chat is using the microphone".to_owned(),
                "Mute".to_owned()
            ))
        );
        assert_eq!(
            told(&microphone(true, &["Chat", "Recorder"])),
            Some((
                Icon::MicrophoneOff,
                "Chat and 1 other app are muted".to_owned(),
                "Unmute".to_owned()
            ))
        );
    }

    #[test]
    fn the_position_dragged_to_is_shown_before_the_player_answers() {
        let mut quick = Quick::default();
        let mut computer = Computer::bare();

        computer.playing = vec![paused_song(computer.now)];

        let (gone, whole, asked) = position(&quick, &computer);

        assert_eq!((gone.as_str(), whole.as_str()), ("0:30", "4:00"));

        let Some(Message::Quick(Asked::Seek(player, to))) = asked else {
            panic!("dragging asks for nothing");
        };

        assert_eq!(player, "org.mpris.MediaPlayer2.music");
        assert_eq!(to, Duration::from_secs(120));

        computer.now += Duration::from_secs(1);
        quick.sought(player, to, computer.now);

        assert_eq!(position(&quick, &computer).0, "2:00");
    }

    #[test]
    fn closing_goes_back_to_the_first_page_and_folds_everything_up() {
        let mut quick = Quick::default();

        quick.go(Page::Sound);
        quick.unfold(Some(sound::Fold::Through(Of::Output(1))));
        quick.close();

        assert_eq!(quick.page, Page::Home);
        assert_eq!(quick.unfolded, None);
    }
}
