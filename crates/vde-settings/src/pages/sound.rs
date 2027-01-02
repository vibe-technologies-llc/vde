use std::{cell::Cell, rc::Rc};

use vde_connections::{
    icon_of_a_device, icon_of_an_input,
    sound::{self, number_of, percent},
};
use vde_status::{Card, Device, Measured, Meter, Of, Peer, Player, Sort, Sound, Way, Wireless};
use vde_toolkit::{
    Area, Drawn, Drops, Element, Ground, Menus, Post, Room, Setting, Tone, Wide, Words,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon, Rect, track_at_rest},
};

use super::sound_quality::{
    self, Asked as Quality, Unfolded, drop_of_ways, entry_of, heard_as, line_of, row_of_the_codec,
    rows_of_a_jack, rows_of_its_quality, told_of_a_jack, told_of_the_codec,
};
use crate::{
    Message, SettingsApp,
    sheet::{Row, Sheet},
    words,
};

const HEAD: f32 = 38.0;
const AFTER_THE_HEAD: f32 = 2.0;
const NUMBER: f32 = 46.0;
const UNFOLDS: f32 = 28.0;
const AFTER_THE_NUMBER: f32 = 31.0;
const BETWEEN: f32 = 4.0;
const BELOW_THE_NAME: (f32, f32) = (70.0, 44.0);
const WHERE_IT_IS_NARROW: (f32, f32) = (16.0, 12.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub now: f32,
    pub loudest: f32,
    rests: u8,
}

#[derive(Default)]
pub struct Levels {
    meters: [Option<Meter>; 2],
    shown: [Level; 2],
}

struct Shown<'a> {
    device: &'a Device,
    side: Side,
    sign: Icon,
    beside: String,
    level: Level,
    is_unfolded: bool,
    is_narrow: bool,
    text: f32,
}

impl Shown<'_> {
    const fn beside_what_is_unfolded(&self) -> (f32, f32) {
        if self.is_narrow {
            WHERE_IT_IS_NARROW
        } else {
            BELOW_THE_NAME
        }
    }
}

impl Side {
    const fn place(self) -> usize {
        match self {
            Self::Output => 0,
            Self::Input => 1,
        }
    }

    const fn of(self, index: u32) -> Of {
        match self {
            Self::Output => Of::Output(index),
            Self::Input => Of::Input(index),
        }
    }

    const fn sign(self, is_muted: bool) -> Icon {
        match (self, is_muted) {
            (Self::Output, false) => Icon::Loud,
            (Self::Output, true) => Icon::Silent,
            (Self::Input, false) => Icon::Microphone,
            (Self::Input, true) => Icon::MicrophoneOff,
        }
    }
}

impl Level {
    #[must_use]
    fn after(self, peak: f32) -> Self {
        const FALLS: f32 = 0.06;
        const LOUDEST_FALLS: f32 = 0.03;
        const RESTS: u8 = 20;

        let heard = share_of_a_peak(peak);
        let now = heard.max(self.now - FALLS).max(0.0);

        let (loudest, rests) = if now >= self.loudest {
            (now, RESTS)
        } else if self.rests > 0 {
            (self.loudest, self.rests - 1)
        } else {
            ((self.loudest - LOUDEST_FALLS).max(now), 0)
        };

        Self {
            now: in_steps(now),
            loudest: in_steps(loudest),
            rests,
        }
    }

    fn looks_like(self, other: Self) -> bool {
        (self.now, self.loudest) == (other.now, other.loudest)
    }
}

impl Levels {
    pub fn measure(&mut self, wanted: [Option<Measured>; 2], post: &Post<Message>) {
        for (side, wanted) in [Side::Output, Side::Input].into_iter().zip(wanted) {
            let place = side.place();
            let now = self.meters[place].as_ref().map(Meter::of);

            if now == wanted.as_ref() {
                continue;
            }

            self.shown[place] = Level::default();
            self.meters[place] = wanted.map(|of| metered(of, side, post.clone()));
        }
    }

    pub fn hear(&mut self, side: Side, level: Level) {
        if self.meters[side.place()].is_some() {
            self.shown[side.place()] = level;
        }
    }

    #[cfg(test)]
    pub fn showing(output: f32, input: f32) -> Self {
        let level = |now: f32| Level {
            now,
            loudest: now + 0.18,
            rests: 0,
        };

        Self {
            meters: [None, None],
            shown: [level(output), level(input)],
        }
    }

    #[cfg(test)]
    pub fn measures(&self) -> [Option<&Measured>; 2] {
        self.meters
            .each_ref()
            .map(|meter| meter.as_ref().map(Meter::of))
    }
}

pub fn to_measure(sound: Option<&Sound>) -> [Option<Measured>; 2] {
    let heard = |device: Option<&Device>| {
        device
            .filter(|device| !device.is_muted && !device.id.is_empty())
            .map(|device| device.id.clone())
    };
    let output = heard(sound.and_then(Sound::output)).map(Measured::Output);
    let input = heard(sound.and_then(Sound::input)).map(Measured::Input);

    [output, input]
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    if app.quality.is_deeper() {
        sound_quality::fill(sheet, app);
        return;
    }

    let Some(sound) = app.connections.sound() else {
        if app.connections.is_sound_known() {
            sheet.free("", no_service());
        }

        return;
    };

    sheet.card(
        words::sound_output(),
        None,
        outputs(sheet_of(app), app, sound),
    );

    sheet.card(
        words::sound_input(),
        None,
        inputs(sheet_of(app), app, sound),
    );
    sheet.card(
        words::sound_apps(),
        None,
        players(sheet_of(app), app, sound),
    );
    sheet.card("", None, vec![for_all_devices()]);
}

fn sheet_of(app: &SettingsApp) -> Sheet {
    Sheet::of(&app.settings)
}

fn text_of(app: &SettingsApp) -> f32 {
    app.settings.text.share().max(1.0) as f32
}

fn no_service() -> Element<Message> {
    in_a_card::hollow(
        "no sound service",
        (Ground::Clear, 240.0),
        in_a_card::sign_of(32.0, Icon::Silent, Tone::Faint),
        (words::no_sound_server(), words::no_sound_server_about()),
    )
}

fn outputs(mut sheet: Sheet, app: &SettingsApp, sound: &Sound) -> Vec<Row> {
    let peers = app
        .connections
        .bluetooth()
        .map_or(&[][..], |bluetooth| &bluetooth.peers);
    let is_on = app
        .connections
        .bluetooth()
        .is_some_and(|bluetooth| bluetooth.is_on);
    let peer_of = |device: &Device| {
        let at = device.wireless_at.as_ref()?;

        peers
            .iter()
            .find(|peer| peer.address().as_ref() == Some(at))
    };

    let mut rows: Vec<Row> = sound
        .outputs
        .iter()
        .map(|device| {
            let beside = match (&device.wireless_at, peer_of(device)) {
                (None, _) => String::new(),

                (
                    Some(_),
                    Some(Peer {
                        battery: Some(battery),
                        ..
                    }),
                ) => words::sound_bluetooth_charged(u32::from(*battery)),

                (Some(_), _) => words::sound_bluetooth().to_owned(),
            };
            let shown = Shown {
                device,
                side: Side::Output,
                sign: icon_of_a_device(&format!("{} {}", device.name, device.form)),
                beside,
                level: app.levels.shown[Side::Output.place()],
                is_unfolded: app
                    .quality
                    .is_unfolded(&Unfolded::Device(device.id.clone())),
                is_narrow: app.is_narrow(),
                text: text_of(app),
            };

            row_of_a_device(&mut sheet, app, sound, &shown)
        })
        .collect();

    let has_come = |peer: &Peer| {
        let at = peer.address();

        sound
            .outputs
            .iter()
            .any(|device| device.wireless_at.is_some() && device.wireless_at == at)
    };
    let away = peers
        .iter()
        .filter(|peer| peer.is_known && peer.sort == Sort::Headphones && !has_come(peer));

    rows.extend(away.map(|peer| row_of_what_is_away(app, peer, is_on)));
    rows
}

fn inputs(mut sheet: Sheet, app: &SettingsApp, sound: &Sound) -> Vec<Row> {
    if sound.inputs.is_empty() {
        let (name, about) = (words::sound_no_input(), words::sound_no_input_about());

        let row = CardRow {
            least: 44.0,
            ..CardRow::of(
                "no microphone",
                vec![
                    in_a_card::sign(Icon::MicrophoneOff, Tone::Faint),
                    in_a_card::words(name, about),
                ],
            )
        };

        return vec![Row::of(name, about, row.view())];
    }

    sound
        .inputs
        .iter()
        .map(|device| {
            let shown = Shown {
                device,
                side: Side::Input,
                sign: icon_of_an_input(&format!("{} {}", device.name, device.form)),
                beside: if device.wireless_at.is_some() {
                    words::sound_bluetooth().to_owned()
                } else {
                    String::new()
                },
                level: app.levels.shown[Side::Input.place()],
                is_unfolded: app
                    .quality
                    .is_unfolded(&Unfolded::Device(device.id.clone())),
                is_narrow: app.is_narrow(),
                text: text_of(app),
            };

            row_of_a_device(&mut sheet, app, sound, &shown)
        })
        .collect()
}

fn players(mut sheet: Sheet, app: &SettingsApp, sound: &Sound) -> Vec<Row> {
    if sound.players.is_empty() {
        let told = words::sound_quiet();
        let row = CardRow {
            least: CardRow::<Message>::ONE_LINE,
            ..CardRow::of("no apps", vec![Element::toned(told, Tone::Faint)])
        };

        return vec![Row::of("", "", row.view())];
    }

    sound
        .players
        .iter()
        .map(|player| row_of_a_player(&mut sheet, app, sound, player))
        .collect()
}

fn for_all_devices() -> Row {
    let (name, about) = (words::quality_for_all(), words::quality_for_all_about());

    let row = CardRow {
        least: 44.0,
        after: 14.0,
        named: Some(name.to_owned()),
        means: Some(Quality::Deeper(true).into()),
        ..CardRow::of(
            "quality for all",
            vec![
                in_a_card::sign(Icon::Sliders, Tone::Faint),
                in_a_card::words(name, about),
                in_a_card::small_sign(Icon::Right, Tone::Faint),
            ],
        )
    };

    Row::of(name, about, row.view())
}

fn row_of_a_device(sheet: &mut Sheet, app: &SettingsApp, sound: &Sound, shown: &Shown<'_>) -> Row {
    let device = shown.device;
    let itself = Unfolded::Device(device.id.clone());

    let head = head_of_a_device(
        in_a_card::radio(device.is_chosen),
        (shown.sign, device.is_chosen),
        (&device.name, &shown.beside),
        unfolds(&device.name, itself, shown.is_unfolded),
    );
    let mut parts = vec![head];

    if device.is_chosen {
        parts.push(volume_of(shown));
    }

    if shown.is_unfolded {
        parts.push(what_hangs_below(
            (
                shown.beside_what_is_unfolded(),
                if device.is_chosen { 12.0 } else { 2.0 },
            ),
            quality_of(sheet, app, sound, device),
        ));
    }

    let (above, below) = if device.is_chosen {
        (0.0, 8.0)
    } else {
        (0.0, if shown.is_unfolded { 10.0 } else { 0.0 })
    };

    let room = Room {
        above,
        below,
        ..Room::default()
    };
    let of = shown.side.of(device.index);

    let row = Element::from(Area {
        ground: if device.is_chosen || shown.is_unfolded {
            Ground::Opened
        } else {
            Ground::Clear
        },
        means: (!device.is_chosen).then(|| Message::Sound(sound::Asked::Choose(of))),
        ..Area::of(
            format!("device {}", device.id),
            Element::with_room(room, Element::stacked(parts)),
        )
    });
    let row = if device.is_chosen {
        row
    } else {
        row.called(&device.name)
    };

    Row::of(&device.name, &shown.beside, row)
}

fn row_of_what_is_away(app: &SettingsApp, peer: &Peer, is_on: bool) -> Row {
    let itself = Unfolded::Peer(peer.name.clone());
    let is_unfolded = app.quality.is_unfolded(&itself);
    let is_connecting = app.connections.is_connecting(peer);

    let beside = if is_connecting {
        words::sound_connecting()
    } else if !is_on {
        words::sound_bluetooth_off()
    } else if peer.is_joined {
        words::sound_bluetooth()
    } else {
        words::sound_bluetooth_away()
    };
    let lead = if is_connecting {
        in_a_card::working(16.0)
    } else {
        in_a_card::radio(false)
    };

    let mut parts = vec![head_of_a_device(
        lead,
        (Icon::Headphones, false),
        (&peer.name, beside),
        unfolds(&peer.name, itself, is_unfolded),
    )];

    let fault = app.connections.fault_of(peer);
    let has_more_below = is_unfolded || fault.is_some();

    if let Some(why) = fault {
        parts.push(what_hangs_below(
            (BELOW_THE_NAME, 2.0),
            vec![Element::prose(why, Tone::Danger)],
        ));
    }

    if is_unfolded {
        parts.push(what_hangs_below(
            (BELOW_THE_NAME, 2.0),
            vec![in_a_card::small(
                words::sound_connect_to_change(),
                Tone::Faint,
            )],
        ));
    }

    let can_be_connected = is_on && !is_connecting;
    let row = Element::from(Area {
        ground: if is_unfolded {
            Ground::Opened
        } else {
            Ground::Clear
        },
        means: can_be_connected.then(|| Message::Headphones(Box::new(peer.clone()))),
        ..Area::of(
            format!("headphones {}", peer.name),
            Element::with_room(
                Room {
                    below: if has_more_below { 10.0 } else { 0.0 },
                    ..Room::default()
                },
                Element::stacked(parts),
            ),
        )
    })
    .called(&peer.name);

    Row::of(&peer.name, beside, row)
}

fn head_of_a_device(
    lead: Element<Message>,
    (sign, is_chosen): (Icon, bool),
    (name, beside): (&str, &str),
    unfolds: Element<Message>,
) -> Element<Message> {
    let tone = if is_chosen { Tone::Accent } else { Tone::Faint };
    let words = Element::Words(Words {
        name: name.to_owned(),
        beside: beside.to_owned(),
        is_bold: is_chosen,
        ..Words::default()
    });

    Element::from(Area {
        least: HEAD,
        ..Area::of(
            format!("head of {name}"),
            Element::with_room(
                Room {
                    before: 12.0,
                    after: AFTER_THE_HEAD,
                    ..Room::default()
                },
                Element::apart(12, vec![lead, in_a_card::sign(sign, tone), words, unfolds]),
            ),
        )
    })
}

fn volume_of(shown: &Shown<'_>) -> Element<Message> {
    const BEFORE: f32 = 35.0;
    const TALL: f32 = 28.0;

    let device = shown.device;
    let of = shown.side.of(device.index);
    let level = if device.is_muted {
        Level::default()
    } else {
        shown.level
    };

    let track = Element::stacked(vec![
        Element::as_tall_as(20.0, slider(of, device.share, device.is_muted)),
        Element::gap(2.0),
        meter(level),
        Element::gap(1.0),
    ]);

    let parts = vec![
        mute(
            format!("mute {}", device.id),
            shown.side.sign(device.is_muted),
            of,
            device.is_muted,
        ),
        track,
        number(device.share, device.is_muted, shown.text),
    ];

    Element::from(Area {
        least: TALL,
        ..Area::of(
            format!("volume of {}", device.id),
            Element::with_room(
                Room {
                    before: BEFORE,
                    after: in_a_card::BESIDE,
                    ..Room::default()
                },
                Element::apart(7, parts),
            ),
        )
    })
}

fn slider(of: Of, share: f32, is_muted: bool) -> Element<Message> {
    let slid = Rc::new(move |share| Message::Sound(sound::Asked::Put(of, share as f32)));

    if is_muted {
        Element::MutedTrack(number_of(share), slid)
    } else {
        Element::Track(number_of(share), slid)
    }
}

fn meter(level: Level) -> Element<Message> {
    const TALL: f32 = 3.0;
    const MARK: f32 = 2.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let round = rect.height / 2.0;
            let heard = Rect {
                width: (rect.width * level.now).round(),
                ..rect
            };

            on.fill(rect, track_at_rest(wear.raised, &wear), round);

            if level.now > 0.0 {
                on.fill(heard, wear.success, round);
            }

            if level.loudest > 0.0 {
                let wide = on.of(MARK);
                let mark = Rect {
                    x: (rect.x + (rect.width - wide) * level.loudest).round(),
                    width: wide,
                    ..rect
                };

                on.fill(mark, wear.text, 0.0);
            }
        }),
    })
}

fn mute(key: String, sign: Icon, of: Of, is_muted: bool) -> Element<Message> {
    let told = if is_muted {
        words::sound_unmute()
    } else {
        words::sound_mute()
    };

    press(
        key,
        (sign, 16.0),
        told,
        Message::Sound(sound::Asked::Mute(of)),
    )
}

fn unfolds(name: &str, itself: Unfolded, is_unfolded: bool) -> Element<Message> {
    let sign = if is_unfolded { Icon::Down } else { Icon::Right };
    let told = words::sound_settings_of(name);

    press(
        format!("unfold {itself:?}"),
        (sign, 13.0),
        &told,
        Quality::Unfold((!is_unfolded).then_some(itself)).into(),
    )
}

fn press(key: String, (sign, side): (Icon, f32), told: &str, means: Message) -> Element<Message> {
    Area {
        wide: Wide::Fixed(UNFOLDS),
        least: UNFOLDS,
        around: ((UNFOLDS - side) / 2.0, 0.0),
        means: Some(means),
        told: Some(told.to_owned()),
        ..Area::of(key, in_a_card::sign_of(side, sign, Tone::Faint))
    }
    .into()
}

fn number(share: f32, is_muted: bool, text: f32) -> Element<Message> {
    let told = if is_muted {
        Element::toned(words::sound_muted(), Tone::Faint)
    } else {
        Element::text(percent(share))
    };

    Element::at_most(
        NUMBER * text,
        Element::apart(0, vec![Element::Spread, told]),
    )
}

fn nothing(wide: f32) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(wide),
        tall: 1.0,
        draw: Rc::new(|_, _| {}),
    })
}

fn what_hangs_below(
    ((before, after), above): ((f32, f32), f32),
    parts: Vec<Element<Message>>,
) -> Element<Message> {
    let mut parted = Vec::with_capacity(parts.len() * 2);

    for (place, part) in parts.into_iter().enumerate() {
        if place > 0 {
            parted.push(Element::gap(BETWEEN));
        }

        parted.push(part);
    }

    Element::with_room(
        Room {
            before,
            after,
            above,
            below: 0.0,
        },
        Element::stacked(parted),
    )
}

fn quality_of(
    sheet: &mut Sheet,
    app: &SettingsApp,
    sound: &Sound,
    device: &Device,
) -> Vec<Element<Message>> {
    let card = device
        .card
        .and_then(|index| sound.cards.iter().find(|card| card.index == index));
    let tuned = app.quality.tuned();
    let jack = tuned.and_then(|tuned| tuned.jacks.iter().find(|jack| jack.name == device.id));
    let wireless = card.zip(tuned).and_then(|(card, tuned)| {
        tuned
            .wireless
            .iter()
            .find(|wireless| wireless.name == card.id)
    });

    let mut rows = Vec::new();
    let mut told = Vec::new();

    if device.ways.len() > 1 {
        let of = match device.wireless_at {
            _ if sound.inputs.iter().any(|input| input.id == device.id) => Of::Input(device.index),
            _ => Of::Output(device.index),
        };
        let chosen = drop_of_ways(&device.ways, move |way| sound::Asked::Lead(of, way));

        rows.push(Element::setting(words::sound_port(), "", chosen, None));
    }

    if device.wireless_at.is_some() {
        let modes = card.and_then(modes_of);

        if modes.is_some() {
            told.push(words::sound_calls_about().to_owned());
        }

        rows.extend(modes);
        quality_of_the_air(sheet, app, wireless, (&mut rows, &mut told));
    }

    if let Some(jack) = jack {
        let of_the_jack = rows_of_a_jack(sheet, &app.settings, jack);

        rows.extend(of_the_jack.into_iter().map(|row| row.element));
        told.extend(told_of_a_jack(&app.settings, jack));
    }

    if tuned.is_none() {
        told.push(words::quality_waiting().to_owned());
    } else if rows.is_empty() && told.is_empty() {
        told.push(words::sound_nothing_to_change().to_owned());
    }

    let told = told.into_iter().map(|told| in_small_lines(&told));

    rows.into_iter().chain(told).collect()
}

fn quality_of_the_air(
    sheet: &mut Sheet,
    app: &SettingsApp,
    wireless: Option<&Wireless>,
    (rows, told): (&mut Vec<Element<Message>>, &mut Vec<String>),
) {
    if let Some(wireless) = wireless {
        rows.push(row_of_the_codec(sheet, &app.settings, wireless).element);
        told.push(told_of_the_codec(wireless));
    }
}

fn modes_of(card: &Card) -> Option<Element<Message>> {
    const FOR_MUSIC: [&str; 1] = ["a2dp-sink"];
    const FOR_CALLS: [&str; 2] = ["headset-head-unit", "bap-duplex"];

    let first = |starts: &[&str]| -> Option<&Way> {
        card.ways
            .iter()
            .filter(|way| starts.iter().any(|start| way.id.starts_with(start)))
            .min_by_key(|way| way.id.len())
    };
    let (music, calls) = (first(&FOR_MUSIC)?, first(&FOR_CALLS)?);
    let taken = card.ways.iter().find(|way| way.is_taken)?;
    let is_for = |starts: &[&str]| starts.iter().any(|start| taken.id.starts_with(start));

    let chosen = if is_for(&FOR_MUSIC) {
        Some(0)
    } else {
        is_for(&FOR_CALLS).then_some(1)
    };
    let index = card.index;
    let set = |way: &Way| Message::Sound(sound::Asked::Set(index, way.id.clone()));

    let control = Setting::Choice {
        options: vec![
            (words::sound_for_music().to_owned(), set(music)),
            (words::sound_for_calls().to_owned(), set(calls)),
        ],
        chosen,
    };

    Some(Element::setting(words::sound_mode(), "", control, None))
}

fn in_small_lines(text: &str) -> Element<Message> {
    Element::Prose(vde_toolkit::Text {
        text: text.to_owned(),
        size: vde_toolkit::widgets::Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    })
}

fn row_of_a_player(sheet: &mut Sheet, app: &SettingsApp, sound: &Sound, player: &Player) -> Row {
    const PICTURE: f32 = 22.0;
    const NAME: f32 = 140.0;
    const ROW: f32 = 38.0;

    let is_one_of_several = sound
        .players
        .iter()
        .filter(|other| other.program == player.program)
        .count()
        > 1;
    let called: Vec<String> = [Some(player.program.clone()), player.icon.clone()]
        .into_iter()
        .flatten()
        .collect();
    let entry = entry_of(&app.shortcuts.programs, &called);
    let name = if is_one_of_several && !player.about.is_empty() {
        player.about.as_str()
    } else {
        entry.map_or(player.program.as_str(), |entry| entry.name.as_str())
    };

    let of = Of::Player(player.index);
    let itself = Unfolded::Player(player.index);
    let is_unfolded = app.quality.is_unfolded(&itself);
    let (is_narrow, text) = (app.is_narrow(), text_of(app));
    let picture = in_a_card::pictured(app.faces.of(entry), Icon::Music, PICTURE);

    let volume = vec![
        mute(
            format!("mute player {}", player.index),
            Side::Output.sign(player.is_muted),
            of,
            player.is_muted,
        ),
        slider(of, player.share, player.is_muted),
        number(player.share, player.is_muted, text),
    ];
    let unfolds = unfolds(name, itself, is_unfolded);
    let named = in_a_card::words(name, "");
    let line = |key: &str, (least, before, gap), parts| {
        let room = Room {
            before,
            after: AFTER_THE_HEAD,
            ..Room::default()
        };

        Element::from(Area {
            least,
            ..Area::of(
                format!("{key} of player {}", player.index),
                Element::with_room(room, Element::apart(gap, parts)),
            )
        })
    };

    let head = if is_narrow {
        let below = volume
            .into_iter()
            .chain([nothing(AFTER_THE_NUMBER)])
            .collect();

        Element::stacked(vec![
            line("head", (HEAD, 12.0, 10), vec![picture, named, unfolds]),
            line("volume", (UNFOLDS, 9.0, 7), below),
            Element::gap(BETWEEN),
        ])
    } else {
        let parts = [picture, Element::at_most(NAME * text, named)]
            .into_iter()
            .chain(volume)
            .chain([unfolds])
            .collect();

        line("head", (ROW, 12.0, 10), parts)
    };
    let key = format!("player {}", player.index);

    if !is_unfolded {
        let alone = Area::of(key, Element::with_room(Room::default(), head));

        return Row::of(name, "", alone.into());
    }

    let mut rows = vec![output_of(sound, player)];
    let mut told = words::quality_waiting().to_owned();

    if let Some(tuned) = app.quality.tuned() {
        let sounding = tuned
            .sounding
            .iter()
            .filter(|sounding| {
                sounding.program == player.program
                    || sounding.called.iter().any(|name| called.contains(name))
            })
            .min_by_key(|sounding| (sounding.now.is_none(), sounding.is_recording));

        if let Some(entry) = entry {
            let names = sounding.map_or(&called[..], |sounding| &sounding.called);
            let program = app
                .settings
                .sound
                .programs
                .get(&entry.id)
                .cloned()
                .unwrap_or_default();

            let of_the_program = rows_of_its_quality(
                sheet,
                tuned,
                (&entry.id, &heard_as(entry, names)),
                &program,
                "",
            );

            rows.extend(of_the_program.map(|row| row.element));
        }

        told = sounding.map_or_else(|| words::quality_program_quiet().to_owned(), line_of);
    }

    rows.push(in_small_lines(&told));

    let beside = if is_narrow {
        WHERE_IT_IS_NARROW
    } else {
        (44.0, 44.0)
    };
    let whole = Element::stacked(vec![head, what_hangs_below((beside, 2.0), rows)]);
    let room = Room {
        below: 8.0,
        ..Room::default()
    };

    let row = Area {
        ground: Ground::Opened,
        ..Area::of(key, Element::with_room(room, whole))
    };

    Row::of(name, "", row.into())
}

fn output_of(sound: &Sound, player: &Player) -> Element<Message> {
    let text = sound
        .outputs
        .iter()
        .find(|output| output.index == player.output)
        .map_or_else(String::new, |output| output.name.clone());
    let outputs: Vec<(u32, String)> = sound
        .outputs
        .iter()
        .map(|output| (output.index, output.name.clone()))
        .collect();
    let (player, taken) = (player.index, player.output);

    let menu: Menus<Message> = Rc::new(move || {
        let entry = |(output, name): &(u32, String)| Entry {
            means: Message::Sound(sound::Asked::Move {
                player,
                output: *output,
            }),
            icon: if *output == taken {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: name.clone(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        vec![outputs.iter().map(entry).collect()]
    });
    let control = Setting::Drops {
        text,
        drops: Drops::Menu(menu),
    };

    Element::setting(words::sound_output(), "", control, None)
}

fn metered(of: Measured, side: Side, post: Post<Message>) -> Meter {
    let level = Cell::new(Level::default());

    Meter::watching(of, move |peak| {
        let before = level.get();
        let now = before.after(peak);

        level.set(now);
        now.looks_like(before) || post.send(Message::Level(side, now))
    })
}

fn share_of_a_peak(peak: f32) -> f32 {
    const QUIETEST: f32 = 60.0;

    if peak <= 0.0 {
        return 0.0;
    }

    ((20.0 * peak.log10() + QUIETEST) / QUIETEST).clamp(0.0, 1.0)
}

fn in_steps(share: f32) -> f32 {
    const STEPS: f32 = 200.0;

    (share * STEPS).round() / STEPS
}

#[cfg(test)]
mod tests {
    use vde_connections::bluetooth;
    use vde_status::{
        Bluetooth, Card, Device, Measured, Peer, PeerFault, Player, Sort, Sound, Told, Way,
    };
    use vde_toolkit::{App, Desk, Element, Setting};

    use super::{Level, Side, fill, modes_of, share_of_a_peak, to_measure};
    use crate::{
        Message, Page, SettingsApp,
        pages::{
            connections::Heard,
            sound_quality::{Asked, Quality, Unfolded},
        },
        sheet::{Body, Sheet},
    };

    const ADDRESS: &str = "AC:12:2F:6B:00:01";

    fn device(index: u32, id: &str, is_chosen: bool) -> Device {
        Device {
            index,
            id: id.to_owned(),
            name: id.to_owned(),
            is_chosen,
            share: 0.5,
            ..Device::default()
        }
    }

    fn sound() -> Sound {
        Sound {
            outputs: vec![device(1, "Speakers", true), device(2, "Screen", false)],
            inputs: vec![device(3, "Microphone", true)],
            ..Sound::default()
        }
    }

    fn headphones() -> Peer {
        Peer::unknown("Headphones", Sort::Headphones, ADDRESS)
    }

    fn open(sound: Option<Sound>, wanted: Option<&Peer>) -> SettingsApp {
        let mut app = SettingsApp {
            page: Page::Sound,
            ..SettingsApp::default()
        };
        let mut bluetooth = Bluetooth::default();

        bluetooth.is_on = true;
        bluetooth.peers = vec![headphones()];
        app.connections.see_the_headphones(bluetooth, wanted);
        app.connections.hear(Heard::Sound(sound));
        app
    }

    fn rows(app: &SettingsApp) -> Vec<(String, Vec<(String, String)>)> {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app);
        sheet
            .groups
            .into_iter()
            .map(|group| match group.body {
                Body::Rows(rows) => {
                    let told = rows.into_iter().map(|row| (row.name, row.about)).collect();

                    (group.name, told)
                }

                Body::Free(_) => (group.name, Vec::new()),
            })
            .collect()
    }

    fn named(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter()
            .map(|(name, about)| ((*name).to_owned(), (*about).to_owned()))
            .collect()
    }

    #[test]
    fn every_device_is_listed_and_known_headphones_that_are_away_stand_with_the_outputs() {
        let app = open(Some(sound()), None);
        let shown = rows(&app);

        assert_eq!(shown[0].0, "Output");
        assert_eq!(
            shown[0].1,
            named(&[
                ("Speakers", ""),
                ("Screen", ""),
                ("Headphones", "Bluetooth, not connected"),
            ])
        );
        assert_eq!(shown[1].1, named(&[("Microphone", "")]));

        let connecting = open(Some(sound()), Some(&headphones()));

        assert_eq!(
            rows(&connecting)[0].1[2],
            ("Headphones".to_owned(), "Connecting…".to_owned())
        );
    }

    #[test]
    fn headphones_that_could_not_be_reached_are_waited_for_no_longer_and_say_why() {
        let mut app = open(Some(sound()), Some(&headphones()));

        assert!(app.connections.is_connecting(&headphones()));

        app.connections
            .of_bluetooth(bluetooth::Asked::Heard(Told::Ended(
                headphones(),
                Some(PeerFault::OutOfReach {
                    name: "Headphones".to_owned(),
                }),
            )));

        assert!(!app.connections.is_connecting(&headphones()));
        assert!(app.connections.fault_of(&headphones()).is_some());
        assert_eq!(rows(&app)[1].0, "Input");
    }

    #[test]
    fn headphones_that_came_are_listed_once() {
        let mut with_them = sound();

        with_them.outputs.push(Device {
            wireless_at: Some(ADDRESS.to_owned()),
            ..device(7, "Headphones", false)
        });

        let app = open(Some(with_them), None);

        assert_eq!(rows(&app)[0].1[2..], named(&[("Headphones", "Bluetooth")]));
    }

    #[test]
    fn without_a_microphone_or_a_service_the_page_says_so() {
        let mut deaf = sound();

        deaf.inputs.clear();

        assert_eq!(
            rows(&open(Some(deaf), None))[1].1,
            named(&[("No microphone found", "Plug one in or connect a headset.")])
        );
        assert_eq!(rows(&open(None, None)), [(String::new(), Vec::new())]);
        assert!(rows(&SettingsApp::default()).is_empty());
    }

    #[test]
    fn only_what_is_in_use_and_not_muted_is_measured() {
        let mut heard = sound();

        assert_eq!(
            to_measure(Some(&heard)),
            [
                Some(Measured::Output("Speakers".to_owned())),
                Some(Measured::Input("Microphone".to_owned())),
            ]
        );

        heard.inputs[0].is_muted = true;

        assert_eq!(
            to_measure(Some(&heard)),
            [Some(Measured::Output("Speakers".to_owned())), None]
        );
        assert_eq!(to_measure(None), [None, None]);
    }

    #[test]
    fn a_level_rises_at_once_falls_slowly_and_its_loudest_mark_rests() {
        let loud = Level::default().after(1.0);
        let after = loud.after(0.0);

        assert_eq!((loud.now, loud.loudest), (1.0, 1.0));
        assert!(after.now < loud.now && after.now > 0.9);
        assert!((after.loudest - 1.0).abs() < f32::EPSILON);

        let mut level = loud;

        for _ in 0..100 {
            level = level.after(0.0);
        }

        assert!(level.looks_like(Level::default()));
        assert!(level.after(0.0).looks_like(level));
    }

    #[test]
    fn a_peak_is_shown_by_how_loud_it_sounds() {
        for (peak, share) in [(0.0, 0.0), (1.0, 1.0), (0.001, 0.0), (0.1, 2.0 / 3.0)] {
            assert!((share_of_a_peak(peak) - share).abs() < 0.001, "{peak}");
        }
    }

    #[test]
    fn nothing_is_measured_before_the_service_of_sound_is_asked() {
        let mut app = open(Some(sound()), None);
        let mut desk = Desk::default();

        app.update(Message::Level(Side::Output, Level::default()), &mut desk);
        app.comes_into_sight(false, &mut desk);

        assert_eq!(app.levels.measures(), [None, None]);
    }

    #[test]
    fn a_headset_offers_music_and_calls_and_a_card_without_both_offers_neither() {
        let way = |id: &str, is_taken| Way {
            id: id.to_owned(),
            name: id.to_owned(),
            is_taken,
        };
        let mut card = Card {
            index: 6,
            ways: vec![
                way("off", false),
                way("a2dp-sink-sbc_xq", false),
                way("a2dp-sink", false),
                way("headset-head-unit", true),
            ],
            ..Card::default()
        };

        let modes = modes_of(&card);

        let Some(Element::Setting {
            control: Setting::Choice { options, chosen },
            ..
        }) = modes
        else {
            panic!("a mode is chosen from two");
        };

        assert_eq!(chosen, Some(1));
        assert!(matches!(
            &options[0].1,
            Message::Sound(super::sound::Asked::Set(6, way)) if way == "a2dp-sink"
        ));

        card.ways.pop();

        assert!(modes_of(&card).is_none());
    }

    #[test]
    fn what_is_unfolded_closes_before_the_page_of_all_devices_goes_back() {
        let unfolded = Quality::showing(
            vde_status::Tuned::default(),
            false,
            Some(Unfolded::Player(1)),
        );
        let deeper = Quality::showing(vde_status::Tuned::default(), true, None);

        assert!(matches!(
            unfolded.goes_back(),
            Some(Message::Quality(Asked::Unfold(None)))
        ));
        assert!(matches!(
            deeper.goes_back(),
            Some(Message::Quality(Asked::Deeper(false)))
        ));
        assert!(Quality::default().goes_back().is_none());
    }

    #[test]
    fn two_streams_of_one_app_are_told_apart_by_what_they_play() {
        let mut heard = sound();
        let stream = |index, about: &str| Player {
            index,
            program: "Browser".to_owned(),
            about: about.to_owned(),
            ..Player::default()
        };

        heard.players = vec![stream(1, "A talk"), stream(2, "A film")];

        let app = open(Some(heard), None);

        assert_eq!(rows(&app)[2].1, named(&[("A talk", ""), ("A film", "")]));
    }
}
