use std::rc::Rc;

use vde_connections::{
    bluetooth::{Asked, Teeth, icon_of, menu_of},
    buds,
};
use vde_status::{Bluetooth, Peer, Sort};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Menus, Room, Setting, Tone,
    in_a_card::{self, CardRow},
    widgets::{Icon, Ink, Rect, Size, track_at_rest},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    sheet::{Row, Sheet},
    words,
};

const DOT: f32 = 32.0;
const AROUND: (f32, f32) = (14.0, 12.0);
const BETWEEN: u16 = 12;
const BEFORE_THE_FACTS: f32 = 48.0;

pub fn head(app: &SettingsApp) -> Option<Element<Message>> {
    let teeth = app.connections.teeth()?;
    let state = teeth.state()?;

    let switch = teeth
        .turning()
        .switch(state.is_on, |is_on| Message::Bluetooth(Asked::Turn(is_on)));
    let word = teeth
        .turning()
        .word()
        .map(|word| in_a_card::small(word, Tone::Faint));
    let switch = Element::setting("", "", switch, None).called(common::bluetooth());
    let switch = Element::as_tall_as(28.0, switch);

    Some(Element::apart(
        BETWEEN,
        word.into_iter().chain([switch]).collect(),
    ))
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    const TALL: f32 = 240.0;
    const SIGN: f32 = 32.0;

    let Some(teeth) = app.connections.teeth() else {
        return;
    };
    let hollow = |key: &str, told| {
        in_a_card::hollow(
            key,
            (Ground::Clear, TALL),
            in_a_card::sign_of(SIGN, Icon::NoBluetooth, Tone::Faint),
            told,
        )
    };
    let Some(state) = teeth.state() else {
        sheet.free(
            "",
            hollow(
                "no bluetooth",
                (words::bluetooth_none(), words::bluetooth_none_about()),
            ),
        );
        return;
    };

    let is_on = teeth.turning().is_on(state.is_on);
    let turned = teeth
        .turning()
        .switch(state.is_on, |is_on| Message::Bluetooth(Asked::Turn(is_on)));

    sheet.found(
        "",
        vec![Row::of(
            common::bluetooth(),
            "",
            Element::setting(common::bluetooth(), "", turned, None),
        )],
    );

    if let Some(why) = teeth.what_failed() {
        sheet.free("", Element::prose(why, Tone::Danger));
    }

    if !is_on {
        sheet.free(
            "",
            hollow(
                "bluetooth is off",
                (words::bluetooth_off(), words::bluetooth_off_about()),
            ),
        );
        return;
    }

    if let Some(asked) = teeth.asks_the_person() {
        sheet.free("", in_a_room("what the device asks", asked));
    }

    of_the_devices(sheet, teeth, state);
}

fn of_the_devices(sheet: &mut Sheet, teeth: &Teeth, state: &Bluetooth) {
    for peer in state.peers.iter().filter(|peer| tells_much(peer)) {
        sheet.free("", one_that_is_joined(peer));
    }

    let joined_first = [true, false].into_iter().flat_map(|is_joined| {
        state
            .peers
            .iter()
            .filter(move |peer| peer.is_joined == is_joined)
    });
    let known: Vec<Row> = joined_first
        .filter(|peer| (peer.is_known || peer.is_joined) && !tells_much(peer))
        .map(|peer| one_that_is_known(teeth, peer))
        .collect();
    let new: Vec<Row> = state
        .peers
        .iter()
        .filter(|peer| !peer.is_known && !peer.is_joined)
        .map(|peer| one_that_is_new(teeth, peer))
        .collect();

    if !known.is_empty() {
        sheet.group(words::bluetooth_known(), known);
    }

    let looking = state
        .is_looking
        .then(|| in_a_card::small(words::bluetooth_looking(), Tone::Faint));

    if new.is_empty() {
        let none = CardRow::of(
            "no new devices",
            vec![Element::toned(words::bluetooth_none_new(), Tone::Faint)],
        );

        sheet.card(
            words::bluetooth_new(),
            looking,
            vec![Row::of("", "", none.view())],
        );
    } else {
        sheet.card(words::bluetooth_new(), looking, new);
    }
}

fn tells_much(peer: &Peer) -> bool {
    peer.is_joined && (peer.sort == Sort::Headphones || peer.buds.is_some())
}

fn in_a_room(key: impl Into<String>, inner: Element<Message>) -> Element<Message> {
    Area {
        ground: Ground::Card,
        around: AROUND,
        ..Area::of(key, inner)
    }
    .into()
}

fn below_the_name(inner: Element<Message>) -> Element<Message> {
    Element::with_room(
        Room {
            before: BEFORE_THE_FACTS,
            ..Room::default()
        },
        inner,
    )
}

fn one_that_is_joined(peer: &Peer) -> Element<Message> {
    const ABOVE: f32 = 14.0;

    let leave = in_a_card::button(
        format!("disconnect {}", peer.name),
        common::disconnect(),
        (Tone::Plain, None),
        Some(Message::Bluetooth(Asked::Leave(Box::new(peer.clone())))),
    );
    let head = [
        in_a_card::dot_of(DOT, icon_of(peer.sort), true),
        in_a_card::bold_words(peer.name.clone(), words::bluetooth_connected()),
        leave,
    ]
    .into_iter()
    .chain(more_of(peer))
    .collect();
    let charges = charges_of(peer);
    let noise = buds::noise_control::<Message>(peer);
    let mut parts = vec![Element::apart(BETWEEN, head)];

    if !charges.is_empty() {
        parts.extend([
            Element::gap(ABOVE),
            below_the_name(in_a_card::facts(charges)),
        ]);
    }

    if let Some(noise) = noise {
        parts.extend([Element::gap(4.0), below_the_name(noise)]);
    }

    in_a_room(format!("connected {}", peer.name), Element::stacked(parts))
}

fn charges_of(peer: &Peer) -> Vec<Element<Message>> {
    match &peer.buds {
        Some(known) if !known.charges.is_empty() => known
            .charges
            .iter()
            .map(|charge| {
                charge_shown(
                    buds::name_of(charge.part),
                    buds::about(charge),
                    charge.share,
                )
            })
            .collect(),
        _ => peer
            .battery
            .map(|share| charge_shown(words::bluetooth_battery(), String::new(), share))
            .into_iter()
            .collect(),
    }
}

fn charge_shown(name: &'static str, about: String, share: u8) -> Element<Message> {
    const TALL: f32 = 27.0;
    const LINE: f32 = 16.0;
    const BAR: f32 = 4.0;
    const BETWEEN: f32 = 5.0;
    const ALMOST_EMPTY: u8 = 15;

    let told = words::share_of_a_hundred(u32::from(share));
    let spoken = [name, &told, &about]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |within, on| {
            let wear = *on.wear;
            let (raised, between) = (wear.raised, on.of(BETWEEN));

            let parts = [
                (name, Ink::of(wear.faint, raised).small()),
                (told.as_str(), Ink::of(wear.text, raised).small().bold()),
                (about.as_str(), Ink::of(wear.faint, raised).small()),
            ];
            let wide_of = |(text, ink): &(&str, Ink)| {
                on.measure.width_as(Size::Small, ink.is_bold, text).ceil()
            };

            let parts: Vec<(f32, (&str, Ink))> = parts
                .into_iter()
                .filter(|(text, _)| !text.is_empty())
                .map(|part| (wide_of(&part), part))
                .collect();

            let wide = parts.iter().map(|(wide, _)| wide + between).sum::<f32>() - between;
            let mut left = within.x + ((within.width - wide) / 2.0).max(0.0).round();

            for (wide, (text, ink)) in parts {
                let at = Rect::new(left, within.y, wide + 1.0, on.of(LINE));

                on.left(at, text, ink);
                left += wide + between;
            }

            let tall = on.of(BAR);
            let track = Rect {
                y: within.bottom() - tall,
                height: tall,
                ..within
            };

            let full = Rect {
                width: (track.width * f32::from(share) / 100.0).round().max(tall),
                ..track
            };
            let ink = if share <= ALMOST_EMPTY {
                wear.warning
            } else {
                wear.accent
            };

            on.fill(track, track_at_rest(raised, &wear), tall / 2.0);
            on.fill(full, ink, tall / 2.0);
        }),
    })
    .spoken(spoken)
}

fn more_of(peer: &Peer) -> Option<Element<Message>> {
    let menu: Menus<Message> = menu_of(peer)?;

    Some(in_a_card::more(words::bluetooth_more(), menu()))
}

fn one_that_is_known(teeth: &Teeth, peer: &Peer) -> Row {
    let is_joining = teeth.joining() == Some(peer.name.as_str());
    let told = match peer.battery {
        _ if is_joining => words::bluetooth_connecting().to_owned(),
        Some(share) if peer.is_joined => words::share_of_a_hundred(u32::from(share)),
        _ if peer.is_joined => words::bluetooth_connected().to_owned(),
        _ => words::bluetooth_not_connected().to_owned(),
    };
    let tone = if peer.is_joined {
        Tone::Accent
    } else {
        Tone::Faint
    };
    let working = is_joining.then(|| in_a_card::working(13.0));
    let join = teeth
        .joining()
        .is_none()
        .then(|| Message::Bluetooth(Asked::Join(Box::new(peer.clone()))))
        .filter(|_| !peer.is_joined);

    let parts = [
        in_a_card::sign(icon_of(peer.sort), tone),
        in_a_card::words(peer.name.clone(), ""),
        in_a_card::small(told, Tone::Faint),
    ]
    .into_iter()
    .chain(working)
    .chain(more_of(peer))
    .collect();
    let row = CardRow {
        named: Some(peer.name.clone()),
        means: join,
        menu: menu_of(peer),
        ..CardRow::of(format!("known {}", peer.name), parts)
    };

    Row::of(&peer.name, common::bluetooth(), row.view())
}

fn one_that_is_new(teeth: &Teeth, peer: &Peer) -> Row {
    let is_joining = teeth.joining() == Some(peer.name.as_str());
    let pair = Element::setting(
        "",
        "",
        Setting::Press {
            text: if is_joining {
                words::bluetooth_connecting().to_owned()
            } else {
                words::bluetooth_pair().to_owned()
            },
            means: teeth
                .joining()
                .is_none()
                .then(|| Message::Bluetooth(Asked::Join(Box::new(peer.clone())))),
        },
        None,
    );
    let parts = vec![
        in_a_card::sign(icon_of(peer.sort), Tone::Faint),
        in_a_card::words(peer.name.clone(), ""),
        pair,
    ];

    Row::of(
        &peer.name,
        common::bluetooth(),
        CardRow::of(format!("new {}", peer.name), parts).view(),
    )
}
