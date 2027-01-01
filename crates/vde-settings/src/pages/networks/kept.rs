use std::rc::Rc;

use vde_connections::network;
use vde_status::{Around, Saved, Tunnel};
use vde_toolkit::{
    Awaited, Element, Ground, Menus, Room, Tone,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};

use super::{Asked, top};
use crate::{Message, SettingsApp, sheet::Sheet, words};

pub fn fill_the_saved(sheet: &mut Sheet, app: &SettingsApp) {
    let Some(around) = app.connections.around() else {
        return;
    };
    let rows = around
        .saved
        .iter()
        .enumerate()
        .map(row_of_a_saved)
        .collect();

    sheet.free("", in_a_card::card("saved networks", rows));
}

pub fn fill_the_tunnels(sheet: &mut Sheet, app: &SettingsApp) {
    let Some(around) = app.connections.around() else {
        return;
    };

    if around.tunnels.is_empty() {
        let told = (words::vpn_none(), words::vpn_none_about());
        let sign = in_a_card::sign_of(30.0, Icon::Unshielded, Tone::Faint);

        sheet.free(
            "",
            in_a_card::hollow("no tunnels", (Ground::Card, 150.0), sign, told),
        );
    } else {
        let rows = around
            .tunnels
            .iter()
            .enumerate()
            .map(|(place, tunnel)| {
                let is_removed = app.networks.removes(&tunnel.name);

                row_of_a_tunnel(
                    place,
                    tunnel,
                    &app.connections.tunnel(&tunnel.name),
                    is_removed,
                )
            })
            .collect();

        sheet.free("", in_a_card::card("tunnels", rows));
    }

    for why in app
        .connections
        .tunnel_failed()
        .into_iter()
        .chain(app.networks.failed.as_deref())
    {
        sheet.free("", Element::prose(why, Tone::Danger));
    }

    sheet.free("", in_a_card::card("new tunnels", ways_to_add(around)));
}

fn row_of_a_saved((place, saved): (usize, &Saved)) -> Element<Message> {
    let told = saved
        .is_active
        .then(|| in_a_card::small(words::network_connected(), Tone::Accent));
    let tone = if saved.is_active {
        Tone::Accent
    } else {
        Tone::Faint
    };

    let parts = [
        in_a_card::sign(top::sign_of(saved.medium), tone),
        in_a_card::words(&saved.name, ""),
    ]
    .into_iter()
    .chain(told)
    .chain([in_a_card::small_sign(Icon::Right, Tone::Faint)])
    .collect();

    CardRow {
        named: Some(saved.name.clone()),
        means: Some(Message::Networks(Asked::Open(Box::new(saved.clone())))),
        ..CardRow::of(format!("saved {place} {}", saved.name), parts)
    }
    .view()
}

fn row_of_a_tunnel(
    place: usize,
    tunnel: &Tunnel,
    awaited: &Awaited,
    is_removed: bool,
) -> Element<Message> {
    let turned = Message::Network(network::Asked::Turned(Box::new(tunnel.clone())));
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
    let is_open = awaited.is_on(tunnel.is_open);
    let (sign, tone) = if is_open {
        (Icon::Shield, Tone::Accent)
    } else {
        (Icon::Unshielded, Tone::Faint)
    };
    let at_rest = match (is_open, tunnel.is_wireguard, tunnel.is_openvpn) {
        (true, ..) => words::network_connected(),
        (false, true, _) => "WireGuard",
        (false, _, true) => "OpenVPN",
        (false, false, false) => "",
    };
    let about = if is_removed {
        words::vpn_removing()
    } else if tunnel.waits_for_the_person && awaited.is_on(false) {
        words::vpn_waiting_for_sign_in()
    } else {
        awaited.word_or_what_failed().unwrap_or(at_rest)
    };
    let switch = Element::setting("", "", awaited.switch(tunnel.is_open, |_| turned), None)
        .called(&tunnel.name);

    let can_be_changed = tunnel.is_wireguard || tunnel.is_openvpn;
    let end = if is_removed {
        in_a_card::working(13.0)
    } else if can_be_changed {
        in_a_card::small_sign(Icon::Right, Tone::Faint)
    } else {
        at_the_place_of_a_small_sign(
            Element::icon(Icon::Trash, Some(remove)).told(words::vpn_remove()),
        )
    };
    let parts = vec![
        in_a_card::sign(sign, tone),
        in_a_card::words(&tunnel.name, about),
        switch,
        end,
    ];

    CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(tunnel.name.clone()),
        means: (can_be_changed && !is_removed)
            .then(|| Message::Networks(Asked::OpenTunnel(Box::new(tunnel.clone())))),
        menu: (!is_removed).then_some(menu),
        ..CardRow::of(format!("tunnel {place} {}", tunnel.name), parts)
    }
    .view()
}

fn at_the_place_of_a_small_sign(pressed: Element<Message>) -> Element<Message> {
    const BEYOND: f32 = -7.5;

    let room = Room {
        before: BEYOND,
        after: BEYOND,
        ..Room::default()
    };

    Element::with_room(room, pressed)
}

fn ways_to_add(around: &Around) -> Vec<Element<Message>> {
    [
        (
            words::vpn_from_a_file(),
            Asked::ChooseAVpnFile(around.takes_openvpn),
        ),
        (words::vpn_by_hand(), Asked::AddByHand),
    ]
    .map(|(name, asked)| {
        CardRow {
            named: Some(name.to_owned()),
            means: Some(Message::Networks(asked)),
            ..CardRow::of(
                format!("add by {name}"),
                vec![
                    in_a_card::sign(Icon::Plus, Tone::Faint),
                    in_a_card::words(name, ""),
                ],
            )
        }
        .view()
    })
    .into()
}
