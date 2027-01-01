use vde_connections::network::{self, Air};
use vde_status::{Around, Band, InUse, Medium, Security, Through, Tunnel};
use vde_toolkit::{
    Element, Room, Tone,
    in_a_card::{self, CardRow},
    widgets::Icon,
};
use vde_words::{common, numbers};

use super::{Asked, Place};
use crate::{
    Message, SettingsApp,
    sheet::{Row, Sheet},
    words,
};

const AROUND: f32 = 12.0;

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    if app.connections.has_no_network_service() {
        let not_running = app.connections.view_of_the_network();

        sheet.free("", not_running);
        return;
    }

    let Some(around) = app.connections.around() else {
        return;
    };
    let (air, is_narrow) = (app.connections.air(), app.is_narrow());

    let in_use = rows_in_use((around, air, is_narrow), air.cabled_in_a_card(is_narrow));

    if !in_use.is_empty() {
        sheet.free("", in_a_card::card("networks in use", in_use));
    }

    if let Some(list) = air.list(is_narrow) {
        sheet.headed("Wi-Fi", air.switch(), list);
    } else if let Some(why) = air.failed() {
        sheet.free("", Element::prose(why, Tone::Danger));
    }

    sheet.card(words::network_more(), None, further(app, around));

    if !around.has_an_antenna {
        let told = in_a_card::small(words::network_no_adapter(), Tone::Faint);

        sheet.free("", Element::around(2.0, 2.0, told));
    }
}

pub fn speed_told(kilobits: u64) -> String {
    const A_MEGABIT: u64 = 1_000;
    const A_GIGABIT: u64 = 1_000_000;

    let told =
        |unit: u64, most_places| numbers().shortest(kilobits as f64 / unit as f64, most_places);

    if kilobits >= A_GIGABIT {
        words::network_gigabits(told(A_GIGABIT, 1))
    } else {
        words::network_megabits(told(A_MEGABIT, usize::from(kilobits < 10 * A_MEGABIT)))
    }
}

pub const fn band_told(band: Band) -> &'static str {
    match band {
        Band::Two => "2.4 GHz",
        Band::Five => "5 GHz",
        Band::Six => "6 GHz",
    }
}

pub fn security_told(security: Security) -> &'static str {
    match security {
        Security::Open => words::network_security_none(),
        Security::Wep => "WEP",
        Security::Wpa => "WPA",
        Security::Wpa2 => "WPA2",
        Security::Wpa2AndWpa3 => "WPA2/WPA3",
        Security::Wpa3 => "WPA3",
        Security::Enterprise => "WPA Enterprise",
    }
}

pub fn signal_fact(strength: u8) -> Element<Message> {
    const OF_ALL: f32 = 100.0;

    let share = numbers().whole(u64::from(strength));
    let told = match strength {
        0..=33 => words::network_signal_weak(share),
        34..=66 => words::network_signal_fair(share),
        _ => words::network_signal_strong(share),
    };
    let bars = in_a_card::bars(f32::from(strength) / OF_ALL);

    in_a_card::fact(words::network_signal(), Some(bars), told)
}

fn rows_in_use(
    (around, air, is_narrow): (&Around, &Air, bool),
    waiting: Vec<Element<Message>>,
) -> Vec<Element<Message>> {
    let has_a_way_out = !around.in_use.is_empty() || !waiting.is_empty();

    if !has_a_way_out && !around.has_an_antenna {
        return vec![without_a_cable()];
    }

    around
        .in_use
        .iter()
        .enumerate()
        .map(|(place, used)| match used.through {
            Through::Air { strength, .. } => {
                let is_left = air.parting(&used.saved.name).is_some();

                over_the_air((used, is_narrow), strength, is_left)
            }

            Through::Cable if place == 0 => by_cable_first(used),
            Through::Cable => by_cable_too(used),
        })
        .chain(waiting)
        .collect()
}

fn told_about(used: &InUse) -> String {
    let speed = used.kilobits_a_second.map(speed_told);
    let no_internet = (!used.reaches_the_internet).then(|| words::network_no_internet().to_owned());

    let parts: Vec<String> = match used.through {
        Through::Cable => [
            Some(words::network_connected().to_owned()),
            speed,
            no_internet,
        ]
        .into_iter()
        .flatten()
        .collect(),

        Through::Air { security, band, .. } => [
            Some(words::network_connected().to_owned()),
            Some(security_told(security).to_owned()),
            band.map(|band| band_told(band).to_owned()),
            no_internet,
        ]
        .into_iter()
        .flatten()
        .collect(),
    };

    parts.join(" · ")
}

fn details_of(used: &InUse) -> Element<Message> {
    in_a_card::button(
        format!("details of {}", used.saved.name),
        words::network_details(),
        (Tone::Plain, Some(Icon::Right)),
        Some(opens(used)),
    )
}

fn opens(used: &InUse) -> Message {
    Message::Networks(Asked::Open(Box::new(used.saved.clone())))
}

fn over_the_air(
    (used, is_narrow): (&InUse, bool),
    strength: u8,
    is_left: bool,
) -> Element<Message> {
    const BEFORE_THE_FACTS: f32 = 48.0;
    const ABOVE_THE_FACTS: f32 = 14.0;

    let leave = in_a_card::button(
        format!("leave {}", used.saved.name),
        if is_left {
            words::network_disconnecting()
        } else {
            common::disconnect()
        },
        (Tone::Plain, None),
        (!is_left).then(|| Message::Network(network::Asked::Disconnect(Box::new(used.clone())))),
    );
    let named = vec![
        in_a_card::dot(network::icon_of(strength), true),
        in_a_card::bold_words(&used.saved.name, told_about(used)),
    ];
    let pressed = vec![leave, details_of(used)];

    let speed = used
        .kilobits_a_second
        .map(|speed| in_a_card::fact(words::network_link_speed(), None, speed_told(speed)));
    let address = used
        .v4
        .or(used.v6)
        .map(|ip| in_a_card::fact(words::network_ip_address(), None, ip.to_string()));

    let facts = speed
        .into_iter()
        .chain([signal_fact(strength)])
        .chain(address)
        .collect();
    let below_the_name = |inner| {
        let room = Room {
            before: BEFORE_THE_FACTS,
            ..Room::default()
        };

        Element::with_room(room, inner)
    };

    let facts = below_the_name(in_a_card::facts(facts));

    let parts = if is_narrow {
        vec![
            Element::apart(12, named),
            Element::gap(ABOVE_THE_FACTS),
            facts,
            Element::gap(ABOVE_THE_FACTS),
            below_the_name(Element::apart(8, pressed)),
        ]
    } else {
        let head = named.into_iter().chain(pressed).collect();

        vec![
            Element::apart(12, head),
            Element::gap(ABOVE_THE_FACTS),
            facts,
        ]
    };

    Element::around(AROUND, AROUND, Element::stacked(parts))
}

fn by_cable_first(used: &InUse) -> Element<Message> {
    const ABOVE: f32 = 12.0;

    let row = Element::apart(
        12,
        vec![
            in_a_card::dot(Icon::Cable, true),
            in_a_card::bold_words(&used.saved.name, told_about(used)),
            details_of(used),
        ],
    );

    Element::around(AROUND, ABOVE, row)
}

fn by_cable_too(used: &InUse) -> Element<Message> {
    const ABOVE: f32 = 2.0;

    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(used.saved.name.clone()),
        means: Some(opens(used)),
        ..CardRow::of(
            format!("cable {}", used.saved.name),
            vec![
                in_a_card::dot(Icon::Cable, false),
                in_a_card::words(&used.saved.name, told_about(used)),
                in_a_card::small_sign(Icon::Right, Tone::Faint),
            ],
        )
    };

    Element::stacked(vec![Element::gap(ABOVE), row.view()])
}

fn without_a_cable() -> Element<Message> {
    CardRow {
        least: 60.0,
        ..CardRow::of(
            "no cable",
            vec![
                in_a_card::dot(Icon::Cable, false),
                in_a_card::bold_words(words::network_cable(), words::network_not_connected()),
            ],
        )
    }
    .view()
}

fn further(app: &SettingsApp, around: &Around) -> Vec<Row> {
    let mut rows = Vec::new();
    let saved = around.saved.len();

    if around.saved.iter().any(|saved| !saved.is_active) {
        let (name, about) = (words::network_saved(), words::network_count(saved));
        let parts = vec![in_a_card::small_sign(Icon::Right, Tone::Faint)];

        rows.push(deeper((Icon::Save, name, &about), parts, Place::Saved));
    }

    let names: Vec<&str> = around
        .tunnels
        .iter()
        .map(|tunnel| tunnel.name.as_str())
        .collect();
    let about = if names.is_empty() {
        words::vpn_not_set_up().to_owned()
    } else {
        names.join(", ")
    };

    let awaited = |tunnel: &Tunnel| app.connections.tunnel(&tunnel.name);
    let is_open = around
        .tunnels
        .iter()
        .any(|tunnel| awaited(tunnel).is_on(tunnel.is_open));
    let working = around
        .tunnels
        .iter()
        .find_map(|tunnel| awaited(tunnel).word());

    let told = match (app.connections.tunnel_failed(), is_open) {
        _ if working.is_some() => working.map(|word| (word, Tone::Faint)),
        (Some(_), false) => Some((words::network_not_connected(), Tone::Danger)),
        (_, true) => Some((common::on(), Tone::Accent)),
        (None, false) if names.is_empty() => None,
        (None, false) => Some((common::off(), Tone::Faint)),
    };
    let sign = if is_open {
        Icon::Shield
    } else {
        Icon::Unshielded
    };
    let parts = told
        .map(|(told, tone)| Element::toned(told, tone))
        .into_iter()
        .chain([in_a_card::small_sign(Icon::Right, Tone::Faint)])
        .collect();

    rows.push(deeper((sign, "VPN", &about), parts, Place::Vpn));
    rows
}

fn deeper(
    (sign, name, about): (Icon, &str, &str),
    ends: Vec<Element<Message>>,
    place: Place,
) -> Row {
    let parts = [
        in_a_card::sign(sign, Tone::Faint),
        in_a_card::words(name, about),
    ]
    .into_iter()
    .chain(ends)
    .collect();
    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(name.to_owned()),
        means: Some(Message::Networks(Asked::Go(place))),
        ..CardRow::of(format!("to {name}"), parts)
    };

    Row::of(name, about, row.view())
}

pub const fn sign_of(medium: Medium) -> Icon {
    match medium {
        Medium::Wireless => Icon::Strong,
        Medium::Wired => Icon::Cable,
    }
}

#[cfg(test)]
mod tests {
    use vde_status::{Band, InUse, Security, Through};

    use super::{speed_told, told_about};

    #[test]
    fn a_link_speed_is_told_in_the_unit_people_know() {
        for (kilobits, told) in [
            (866_000, "866 Mbit/s"),
            (1_000_000, "1 Gbit/s"),
            (2_500_000, "2.5 Gbit/s"),
            (5_500, "5.5 Mbit/s"),
            (866_700, "867 Mbit/s"),
        ] {
            assert_eq!(speed_told(kilobits), told);
        }
    }

    #[test]
    fn what_is_connected_says_how_and_that_it_does_not_reach_the_internet() {
        let air = InUse::unknown(
            "Maple Street",
            Through::Air {
                strength: 82,
                security: Security::Wpa3,
                band: Some(Band::Five),
            },
        );
        let mut cable = InUse::unknown("Ethernet", Through::Cable);

        cable.kilobits_a_second = Some(1_000_000);
        cable.reaches_the_internet = false;

        assert_eq!(told_about(&air), "Connected · WPA3 · 5 GHz");
        assert_eq!(told_about(&cable), "Connected · 1 Gbit/s · no internet");
    }
}
