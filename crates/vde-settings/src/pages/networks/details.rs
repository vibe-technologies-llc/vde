use std::{net::IpAddr, rc::Rc};

use vde_status::{Around, InUse, Metered, Method, Saved, Through};
use vde_toolkit::{
    Area, Button, Drops, Element, Setting, Tone, Typing,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};
use vde_words::common;

use super::{Asked, Line, Of, Open, top};
use crate::{Message, sheet::Sheet, words};

pub fn in_use<'a>(around: &'a Around, saved: &Saved) -> Option<&'a InUse> {
    around
        .in_use
        .iter()
        .find(|used| used.saved.is_the_same(saved))
}

pub fn fill(sheet: &mut Sheet, open: &Open, in_use: Option<&InUse>) {
    if let Some(used) = in_use {
        let inside = Element::around(12.0, 12.0, in_a_card::facts(facts_of(used)));

        sheet.free("", in_a_card::card("facts of the network", vec![inside]));
    }

    match &open.profile {
        None => {
            sheet.free("", Element::toned(words::network_reading(), Tone::Faint));
            return;
        }

        Some(Err(why)) => {
            sheet.free("", Element::prose(why, Tone::Danger));
            return;
        }

        Some(Ok(_)) => {}
    }

    let edited = &open.edited;
    let is_metered_anew = open.is_saving
        && open
            .read_values()
            .is_some_and(|read| read.metered != edited.metered);
    let metered = [
        (words::network_as_it_says(), Metered::AsTheNetworkSays),
        (words::network_yes(), Metered::Yes),
        (words::network_no(), Metered::No),
    ];

    sheet.free(
        "",
        in_a_card::card(
            "how the network is used",
            rows_of_a_card(
                "used",
                vec![
                    Element::setting(
                        words::network_join_by_itself(),
                        words::network_join_by_itself_about(),
                        open.joining_by_itself
                            .switch(edited.joins_by_itself, |joins| {
                                Message::Networks(Asked::JoinByItself(joins))
                            }),
                        None,
                    ),
                    Element::setting(
                        words::network_metered(),
                        if is_metered_anew {
                            words::network_saving()
                        } else {
                            words::network_metered_about()
                        },
                        drops(&metered, &edited.metered, Asked::Metered),
                        None,
                    ),
                ],
            ),
        ),
    );

    let now = |ip: fn(&InUse) -> Option<IpAddr>| {
        in_use
            .and_then(ip)
            .map_or_else(String::new, |ip| ip.to_string())
    };
    let mut rows = family_rows(open, Of::V4, now(|used| used.v4));

    rows.extend(family_rows(open, Of::V6, now(|used| used.v6)));
    rows.extend(rows_of_the_dns(open, in_use));
    rows.extend(rows_of_the_proxy(open));

    sheet.headed(
        words::network_group_addresses(),
        None,
        in_a_card::card("addresses of the network", rows_of_a_card("address", rows)),
    );

    if let Some(why) = &open.failed {
        sheet.free("", Element::prose(why, Tone::Danger));
    }

    if open.is_touched() {
        let save = Element::Button(Button {
            text: if open.is_saving {
                words::network_saving().to_owned()
            } else {
                common::save().to_owned()
            },
            icon: None,
            is_main: true,
            means: open.changed().map(|_| Message::Networks(Asked::Save)),
        });
        let cancel = Element::button(common::cancel(), Message::Networks(Asked::TakeBack));

        sheet.free("", Element::answers(vec![cancel, save]));
    } else if open.is_saved {
        let use_now = Element::Button(Button {
            text: if open.is_using {
                words::network_connecting().to_owned()
            } else {
                words::network_use_now().to_owned()
            },
            icon: None,
            is_main: true,
            means: (!open.is_using).then_some(Message::Networks(Asked::UseNow)),
        });

        sheet.free(
            "",
            Element::row(vec![
                in_a_card::small(words::network_saved_line(), Tone::Faint),
                Element::Spread,
                use_now,
            ]),
        );
    }
}

fn facts_of(used: &InUse) -> Vec<Element<Message>> {
    let fact = |name: &str, value: String| in_a_card::fact(name, None, value);
    let speed = used
        .kilobits_a_second
        .map(|speed| fact(words::network_link_speed(), top::speed_told(speed)));
    let address = used
        .v4
        .or(used.v6)
        .map(|ip| fact(words::network_ip_address(), ip.to_string()));

    match used.through {
        Through::Cable => speed.into_iter().chain(address).collect(),

        Through::Air {
            strength,
            security,
            band,
        } => {
            let band =
                band.map(|band| fact(words::network_band(), top::band_told(band).to_owned()));
            let security = fact(
                words::network_security(),
                top::security_told(security).to_owned(),
            );

            speed
                .into_iter()
                .chain([top::signal_fact(strength), security])
                .chain(band)
                .collect()
        }
    }
}

fn rows_of_a_card(of: &str, rows: Vec<Element<Message>>) -> Vec<Element<Message>> {
    rows.into_iter()
        .enumerate()
        .map(|(place, row)| {
            Element::from(Area {
                least: CardRow::<Message>::TWO_LINES,
                ..Area::of(format!("{of} {place}"), in_a_card::setting(row))
            })
        })
        .collect()
}

fn rows_of_the_dns(open: &Open, in_use: Option<&InUse>) -> Vec<Element<Message>> {
    let edited = &open.edited;
    let sources = [
        (words::network_from_the_network(), false),
        (words::network_fixed(), true),
    ];
    let now = in_use.map_or_else(String::new, |used| {
        let servers: Vec<String> = used.dns.iter().map(IpAddr::to_string).collect();

        servers.join(", ")
    });

    let source = Element::setting(
        words::network_dns(),
        now,
        drops(&sources, &edited.has_own_dns, Asked::OwnDns),
        None,
    );

    if !edited.has_own_dns {
        return vec![source];
    }

    vec![
        source,
        line_row(open, words::network_servers(), "", Line::Dns),
        Element::setting(
            words::network_own_dns_only(),
            "",
            Setting::Switch {
                is_on: edited.ignores_the_networks_dns,
                turned: Message::Networks(Asked::OwnDnsOnly(!edited.ignores_the_networks_dns)),
            },
            None,
        ),
    ]
}

fn rows_of_the_proxy(open: &Open) -> Vec<Element<Message>> {
    let edited = &open.edited;
    let proxies = [(common::none(), false), (words::network_pac(), true)];

    let proxy = Element::setting(
        words::network_proxy(),
        "",
        drops(&proxies, &edited.has_a_pac, Asked::Proxy),
        None,
    );
    let address = edited
        .has_a_pac
        .then(|| line_row(open, words::network_pac_address(), "", Line::Pac));

    [proxy].into_iter().chain(address).collect()
}

fn family_rows(open: &Open, of: Of, now: String) -> Vec<Element<Message>> {
    let edited = open.edited.family(of);
    let mut methods = vec![
        (words::network_automatic(), Method::Automatic),
        (words::network_fixed(), Method::Fixed),
        (common::off(), Method::Off),
    ];
    let as_it_is = open
        .read_values()
        .map(|values| match of {
            Of::V4 => values.v4.method.clone(),
            Of::V6 => values.v6.method.clone(),
        })
        .filter(|method| matches!(method, Method::Other(_)));

    methods.extend(as_it_is.map(|method| (words::network_other(), method)));

    let name = match of {
        Of::V4 => "IPv4",
        Of::V6 => "IPv6",
    };
    let mut rows = vec![Element::setting(
        name,
        now,
        drops(&methods, &edited.method, move |method| {
            Asked::Method(of, method)
        }),
        None,
    )];

    if edited.method == Method::Fixed {
        rows.extend([
            line_row(open, words::network_address(), "", Line::Address(of)),
            line_row(
                open,
                words::network_prefix(),
                match of {
                    Of::V4 => words::network_prefix_about(),
                    Of::V6 => words::network_prefix_about_v6(),
                },
                Line::Prefix(of),
            ),
            line_row(open, words::network_gateway(), "", Line::Gateway(of)),
        ]);

        rows.extend((0..edited.others.len()).map(|at| other_row(open, of, at)));
        rows.push(Element::row(vec![
            Element::Spread,
            Element::button(
                words::network_add_address(),
                Message::Networks(Asked::AddAddress(of)),
            ),
        ]));
    }

    rows
}

fn drops<T: PartialEq + Clone + 'static>(
    options: &[(&str, T)],
    chosen: &T,
    means: impl Fn(T) -> Asked,
) -> Setting<Message> {
    let text = options
        .iter()
        .find(|(_, value)| value == chosen)
        .map(|(name, _)| (*name).to_owned())
        .unwrap_or_default();
    let entries: Vec<Entry<Message>> = options
        .iter()
        .map(|(name, value)| Entry {
            means: Message::Networks(means(value.clone())),
            icon: if value == chosen {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: (*name).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    Setting::Drops {
        text,
        drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
    }
}

fn other_row(open: &Open, of: Of, at: usize) -> Element<Message> {
    let remove = Element::icon(
        Icon::Trash,
        Some(Message::Networks(Asked::RemoveAddress(of, at))),
    )
    .told(words::network_remove_address());
    let row = line_row(
        open,
        words::network_other_address(),
        "",
        Line::Other(of, at),
    );

    Element::row(vec![row, remove])
}

fn line_row(open: &Open, name: &str, about: &str, line: Line) -> Element<Message> {
    let edited = &open.edited;
    let other = |of: Of, at: usize| {
        let key = match of {
            Of::V4 => format!("v4 other {at}"),
            Of::V6 => format!("v6 other {at}"),
        };
        let text = edited
            .family(of)
            .others
            .get(at)
            .cloned()
            .unwrap_or_default();

        (key, text)
    };
    let fixed = |key: &str, text: &String| (key.to_owned(), text.clone());

    let (key, text) = match line {
        Line::Other(of, at) => other(of, at),
        Line::Address(Of::V4) => fixed("v4 address", &edited.v4.address),
        Line::Address(Of::V6) => fixed("v6 address", &edited.v6.address),
        Line::Prefix(Of::V4) => fixed("v4 prefix", &edited.v4.prefix),
        Line::Prefix(Of::V6) => fixed("v6 prefix", &edited.v6.prefix),
        Line::Gateway(Of::V4) => fixed("v4 gateway", &edited.v4.gateway),
        Line::Gateway(Of::V6) => fixed("v6 gateway", &edited.v6.gateway),
        Line::Dns => fixed("dns servers", &edited.dns),
        Line::Pac => fixed("pac address", &edited.pac),
    };
    let field = Typing {
        key,
        text,
        unless_typed: match line {
            Line::Dns => "9.9.9.9, 2620:fe::fe".to_owned(),
            Line::Pac => words::network_pac_from_the_network().to_owned(),
            Line::Other(Of::V4, _) => "192.168.1.41/24".to_owned(),
            Line::Other(Of::V6, _) => "fd00::41/64".to_owned(),
            _ => String::new(),
        },
        icon: None,
        takes_the_keys: false,
        is_wide: false,
        selects: None,
        typed: Rc::new(move |text| Message::Networks(Asked::Typed(line, text))),
        entered: open.changed().map(|_| Message::Networks(Asked::Save)),
    };
    let setting = Element::setting(name, about, Setting::Typed(field), None);

    match edited.trouble(line) {
        Some(trouble) => Element::column(vec![setting, Element::prose(trouble, Tone::Danger)]),

        None => setting,
    }
}
