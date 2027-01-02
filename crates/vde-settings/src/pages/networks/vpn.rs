use std::rc::Rc;

use vde_config::Settings;
use vde_connections::network;
use vde_status::{Around, Aside, LeftOver, Medium, Saved, Tunnel, TunnelAnswer};
use vde_toolkit::{
    Element, Ground, Menus, Room, Setting, Tone,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};
use vde_words::{common, sized};

use super::{Asked, Changed, top, tunnel};
use crate::{
    Message, SettingsApp,
    sheet::{Change, Sheet},
    words,
};

const AROUND: f32 = 12.0;
const DOT: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    WithItsName,
    WithoutIt,
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let page = &app.networks;

    if app.connections.has_no_network_service() {
        sheet.free("", app.connections.view_of_the_network());
        return;
    }

    let Some(around) = app.connections.around() else {
        return;
    };

    match &page.changing {
        Some(Changed::WireGuard(changing)) => {
            let now = around
                .tunnels
                .iter()
                .find(|tunnel| tunnel.is_the_same(changing.tunnel()))
                .unwrap_or(changing.tunnel());

            sheet.free("", how_it_stands(app, now, Told::WithoutIt));
            sheet.free("", changing.ways(other_by_itself(around, now)));
            sheet.headed(
                words::vpn_apps(),
                None,
                changing.apps(&app.settings, &app.faces),
            );
        }

        Some(Changed::OpenVpn(_)) => {}

        None => {
            fill_the_list(sheet, app, around);
            return;
        }
    }

    if let Some(changing) = &page.changing {
        sheet.free("", changing.view(page.removes(changing.name())));
    }
}

fn fill_the_list(sheet: &mut Sheet, app: &SettingsApp, around: &Around) {
    if let Some(scanner) = app.networks.scanner() {
        sheet.free("", scanner.view());
    }

    for left in &around.left_over {
        sheet.free("", still_blocked(left));
    }

    let in_use = around
        .tunnels
        .iter()
        .find(|tunnel| tunnel.is_wireguard && tunnel.is_on());
    let all: Vec<Element<Message>> = around
        .tunnels
        .iter()
        .enumerate()
        .map(|(place, tunnel)| {
            let is_shown_above = in_use.is_some_and(|used| used.is_the_same(tunnel));

            row_of_a_tunnel((place, is_shown_above), tunnel, app)
        })
        .collect();

    if around.tunnels.is_empty() {
        let told = (words::vpn_none(), words::vpn_none_about());
        let sign = in_a_card::sign_of(30.0, Icon::Unshielded, Tone::Faint);

        sheet.free(
            "",
            in_a_card::hollow("no tunnels", (Ground::Card, 150.0), sign, told),
        );
    }

    let troubles = app
        .connections
        .tunnel_failed()
        .into_iter()
        .chain(app.networks.failed.as_deref());

    for why in troubles {
        sheet.free("", Element::prose(why, Tone::Danger));
    }

    if let Some(tunnel) = in_use {
        sheet.free("", how_it_stands(app, tunnel, Told::WithItsName));
    }

    if !all.is_empty() {
        let name = in_use.map_or("", |_| words::vpn_all());

        sheet.headed(name, None, in_a_card::card("tunnels", all));
    }

    let trusted = networks_to_trust(around, &app.settings);

    if !trusted.is_empty() && around.tunnels.iter().any(|tunnel| tunnel.by_itself) {
        let card = in_a_card::card("trusted networks", trusted);

        sheet.headed(words::vpn_trusted(), None, card);
        sheet.note(words::vpn_trusted_about());
    }
}

const fn least_for(about: &str) -> f32 {
    if about.is_empty() {
        CardRow::<Message>::ONE_LINE
    } else {
        CardRow::<Message>::TWO_LINES
    }
}

fn other_by_itself<'a>(around: &'a Around, than: &Tunnel) -> Option<&'a str> {
    around
        .tunnels
        .iter()
        .find(|other| {
            other.by_itself
                && other.takes_everything
                && than.takes_everything
                && !other.is_the_same(than)
        })
        .map(|other| other.name.as_str())
}

fn still_blocked(left: &LeftOver) -> Element<Message> {
    let stop = in_a_card::button(
        "stop blocking",
        words::vpn_stop_blocking(),
        (Tone::Plain, None),
        Some(Message::Networks(Asked::RemoveTheLeftOver(Box::new(
            left.clone(),
        )))),
    );
    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        ..CardRow::of(
            "still blocked",
            vec![
                in_a_card::sign(Icon::Shield, Tone::Warning),
                in_a_card::words(words::vpn_still_blocked(), words::vpn_still_blocked_about()),
                stop,
            ],
        )
    };

    in_a_card::card("left over", vec![row.view()])
}

fn went(all: u64, a_second: u64) -> String {
    match a_second {
        0 => sized(all),
        _ => words::vpn_all_and_now(sized(all), sized(a_second)),
    }
}

fn is_trusted(saved: &Saved, settings: &Settings) -> bool {
    settings.vpn.trusted.contains(&saved.uuid)
}

fn trust(settings: &mut Settings, uuid: &str, is_trusted: bool) {
    settings.vpn.trusted.retain(|trusted| trusted != uuid);

    if is_trusted {
        settings.vpn.trusted.push(uuid.to_owned());
    }
}

fn offered<'a>(around: &'a Around, settings: &Settings) -> Vec<&'a Saved> {
    let mut offered: Vec<&Saved> = around
        .saved
        .iter()
        .filter(|saved| saved.can_be_trusted)
        .collect();

    offered.sort_by_key(|saved| (!saved.is_active, !is_trusted(saved, settings)));
    offered
}

fn networks_to_trust(around: &Around, settings: &Settings) -> Vec<Element<Message>> {
    offered(around, settings)
        .into_iter()
        .enumerate()
        .map(|(place, saved)| {
            let is_trusted = is_trusted(saved, settings);
            let uuid = saved.uuid.clone();

            let turned = Change::by(move |settings| trust(settings, &uuid, !is_trusted));

            let about = match (saved.medium, saved.is_active) {
                (Medium::Wired, _) => words::vpn_trusted_cable(),
                (Medium::Wireless, true) => words::network_connected(),
                (Medium::Wireless, false) => "",
            };
            let switch = Element::setting(
                "",
                "",
                Setting::Switch {
                    is_on: is_trusted,
                    turned: turned.into(),
                },
                None,
            )
            .called(&saved.name);
            let tone = if saved.is_active {
                Tone::Accent
            } else {
                Tone::Faint
            };

            CardRow {
                least: least_for(about),
                named: Some(saved.name.clone()),
                ..CardRow::of(
                    format!("trusted {place} {}", saved.name),
                    vec![
                        in_a_card::sign(top::sign_of(saved.medium), tone),
                        in_a_card::words(&saved.name, about),
                        switch,
                    ],
                )
            }
            .view()
        })
        .collect()
}

fn switch_of(tunnel: &Tunnel, app: &SettingsApp) -> Element<Message> {
    let turned = Message::Network(network::Asked::Turned(Box::new(tunnel.clone())));
    let awaited = app.connections.tunnel(&tunnel.name);

    Element::setting("", "", awaited.switch(tunnel.is_on(), |_| turned), None).called(&tunnel.name)
}

fn how_it_stands(app: &SettingsApp, tunnel: &Tunnel, told: Told) -> Element<Message> {
    const BEFORE_THE_FACTS: f32 = DOT + 12.0;
    const ABOVE_THE_FACTS: f32 = 14.0;

    let air = app.connections.air();
    let pulse = air.pulse(&tunnel.name).filter(|_| tunnel.is_open);
    let is_on = air.tunnel(&tunnel.name).is_on(tunnel.is_on());
    let (first, then, tone) = air
        .standing(tunnel)
        .map_or((common::off(), "WireGuard", Tone::Faint), |standing| {
            (standing.first, standing.then, standing.tone)
        });

    let head = Element::apart(
        12,
        vec![
            in_a_card::dot_of(
                DOT,
                if is_on {
                    Icon::Shield
                } else {
                    Icon::Unshielded
                },
                tone == Tone::Accent,
            ),
            match told {
                Told::WithItsName => {
                    let told: Vec<&str> = [first, then]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect();

                    in_a_card::bold_words(tunnel.name.clone(), told.join(" \u{b7} "))
                }

                Told::WithoutIt => in_a_card::bold_words(first, then),
            },
            switch_of(tunnel, app),
        ],
    );
    let mut parts = vec![head];
    let below_the_name = |inner| {
        let room = Room {
            before: BEFORE_THE_FACTS,
            ..Room::default()
        };

        Element::with_room(room, inner)
    };

    if let Some(pulse) = pulse {
        let mut facts = vec![
            in_a_card::fact(
                words::vpn_received(),
                None,
                went(pulse.all.received, pulse.a_second.received),
            ),
            in_a_card::fact(
                words::vpn_sent(),
                None,
                went(pulse.all.sent, pulse.a_second.sent),
            ),
        ];

        if let Some(open_for) = pulse.open_for {
            facts.push(in_a_card::fact(
                words::vpn_on_for(),
                None,
                tunnel::lasting(open_for),
            ));
        }

        parts.push(Element::gap(ABOVE_THE_FACTS));
        parts.push(below_the_name(in_a_card::facts(facts)));
    }

    let is_silent = pulse.is_some_and(|pulse| {
        matches!(
            pulse.answer,
            TunnelAnswer::NeverAnswered | TunnelAnswer::StoppedAnswering
        )
    });
    let may_sign_in = tunnel.by_itself && tunnel.is_blocking();

    if is_silent {
        let again = in_a_card::button(
            "look up the server again",
            words::vpn_connect_again(),
            (Tone::Plain, None),
            Some(Message::Network(network::Asked::LookUpTheServerAgain(
                Box::new(tunnel.clone()),
            ))),
        );
        let sign_in = may_sign_in.then(|| {
            in_a_card::button(
                "let the person sign in",
                words::vpn_let_sign_in(),
                (Tone::Plain, None),
                Some(Message::Network(network::Asked::LetThePersonSignIn(
                    Box::new(tunnel.clone()),
                ))),
            )
        });
        let hint = if tunnel.is_blocking() {
            words::vpn_no_answer_hint_blocked()
        } else {
            words::vpn_no_answer_hint()
        };

        parts.extend([
            Element::gap(ABOVE_THE_FACTS),
            below_the_name(Element::prose(hint, Tone::Faint)),
            Element::gap(ABOVE_THE_FACTS),
            below_the_name(Element::apart(
                8,
                [again].into_iter().chain(sign_in).collect(),
            )),
        ]);
    }

    if tunnel.stands_aside() == Some(Aside::SigningIn) {
        parts.extend([
            Element::gap(ABOVE_THE_FACTS),
            below_the_name(Element::prose(words::vpn_signing_in_about(), Tone::Faint)),
        ]);
    }

    if let Some(why) = app.connections.tunnel_failed() {
        parts.extend([
            Element::gap(ABOVE_THE_FACTS),
            below_the_name(Element::prose(why, Tone::Danger)),
        ]);
    }

    in_a_card::card(
        "how the tunnel stands",
        vec![Element::around(AROUND, AROUND, Element::stacked(parts))],
    )
}

fn row_of_a_tunnel(
    (place, is_shown_above): (usize, bool),
    tunnel: &Tunnel,
    app: &SettingsApp,
) -> Element<Message> {
    let air = app.connections.air();
    let is_removed = app.networks.removes(&tunnel.name);
    let remove = Message::Networks(Asked::AskToRemove(Box::new(tunnel.clone())));
    let of_the_menu = remove.clone();

    let menu: Menus<Message> = Rc::new(move || {
        vec![vec![Entry {
            means: of_the_menu.clone(),
            icon: Icon::Trash,
            text: words::vpn_remove().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        }]]
    });
    let is_on = air.tunnel(&tunnel.name).is_on(tunnel.is_on());
    let standing = air.standing(tunnel);
    let tone = standing.map_or(Tone::Faint, |standing| standing.tone);
    let sign = if is_on {
        Icon::Shield
    } else {
        Icon::Unshielded
    };
    let about = match standing {
        _ if is_removed => words::vpn_removing(),
        Some(_) if is_shown_above => "",
        Some(standing) => standing.told,
        None if tunnel.by_itself => words::vpn_by_itself(),
        None => "",
    };
    let kind = match (tunnel.is_wireguard, tunnel.is_openvpn) {
        (true, _) => "WireGuard",
        (_, true) => "OpenVPN",
        _ => "",
    };

    let can_be_changed = tunnel.is_wireguard || tunnel.is_openvpn;
    let end = if is_removed {
        in_a_card::working(13.0)
    } else if can_be_changed {
        in_a_card::small_sign(Icon::Right, Tone::Faint)
    } else {
        in_a_card::taking_away(words::vpn_remove(), Some(remove))
    };
    let parts = vec![
        in_a_card::sign(sign, tone),
        in_a_card::words(&tunnel.name, about),
        in_a_card::small(kind, Tone::Faint),
        switch_of(tunnel, app),
        end,
    ];

    CardRow {
        least: least_for(about),
        named: Some(tunnel.name.clone()),
        means: (can_be_changed && !is_removed)
            .then(|| Message::Networks(Asked::OpenTunnel(Box::new(tunnel.clone())))),
        menu: (!is_removed).then_some(menu),
        ..CardRow::of(format!("tunnel {place} {}", tunnel.name), parts)
    }
    .view()
}

pub fn new_one(app: &SettingsApp) -> Option<Element<Message>> {
    let around = app.connections.around()?;

    Some(in_a_card::offering(
        "add a vpn",
        Icon::Plus,
        words::vpn_add_one(),
        vec![ways_to_add(around, app.networks.has_a_camera())],
    ))
}

pub(super) fn ways_to_add(around: &Around, has_a_camera: bool) -> Vec<Entry<Message>> {
    let mut ways = vec![
        (
            Icon::Page,
            words::vpn_from_a_file(),
            Asked::ChooseAVpnFile(around.takes_openvpn),
        ),
        (
            Icon::QrCode,
            words::vpn_from_a_picture(),
            Asked::ChooseAPicture,
        ),
    ];

    if has_a_camera {
        ways.push((
            Icon::Camera,
            words::vpn_from_a_camera(),
            Asked::ScanWithCamera,
        ));
    }

    ways.push((Icon::Pencil, words::vpn_by_hand(), Asked::AddByHand));

    ways.into_iter()
        .map(|(icon, name, asked)| Entry {
            means: Message::Networks(asked),
            icon,
            text: name.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;
    use vde_status::{Around, Medium, Saved, Tunnel};

    use super::{is_trusted, offered, other_by_itself, trust, went};

    fn saved(name: &str, is_active: bool) -> Saved {
        let mut saved = Saved::unknown(name, Medium::Wireless, is_active);

        saved.uuid = format!("id of {name}");
        saved
    }

    #[test]
    fn a_network_is_trusted_once_and_no_longer() {
        let home = saved("Home", true);
        let mut settings = Settings::default();

        for _ in 0..2 {
            trust(&mut settings, &home.uuid, true);

            assert_eq!(settings.vpn.trusted, [home.uuid.as_str()]);
        }

        assert!(is_trusted(&home, &settings));

        trust(&mut settings, &home.uuid, false);

        assert!(!is_trusted(&home, &settings));
    }

    #[test]
    fn what_anyone_can_pretend_to_be_is_not_offered_and_what_is_in_use_stands_first() {
        let mut cafe = saved("Cafe", true);

        cafe.can_be_trusted = false;

        let around = Around {
            saved: vec![
                saved("Station", false),
                saved("Home", false),
                cafe,
                saved("Office", true),
            ],
            ..Around::default()
        };
        let mut settings = Settings::default();

        trust(&mut settings, "id of Home", true);

        let names: Vec<&str> = offered(&around, &settings)
            .into_iter()
            .map(|saved| saved.name.as_str())
            .collect();

        assert_eq!(names, ["Office", "Home", "Station"]);
    }

    #[test]
    fn what_goes_now_is_told_apart_from_what_went_in_all() {
        assert_eq!(went(1_284_000_000, 0), "1.3 GB");
        assert_eq!(went(1_284_000_000, 2_400_000), "2.4 MB/s · 1.3 GB in total");
    }

    #[test]
    fn only_another_tunnel_for_everything_gives_up_its_place() {
        let tunnel = |name: &str, takes_everything: bool| {
            let mut tunnel = Tunnel::unknown(name);

            tunnel.by_itself = true;
            tunnel.takes_everything = takes_everything;
            tunnel
        };
        let (home, lab, office) = (
            tunnel("Home", true),
            tunnel("Lab", false),
            tunnel("Office", true),
        );

        let around = Around {
            tunnels: vec![lab.clone(), home.clone()],
            ..Around::default()
        };

        assert_eq!(other_by_itself(&around, &office), Some("Home"));
        assert_eq!(other_by_itself(&around, &home), None);
        assert_eq!(other_by_itself(&around, &lab), None);
    }
}
