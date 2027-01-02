use std::{
    collections::HashMap,
    env,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

use vde_config::TunnelAppsMode;
use vde_work::{BYPASS_MARK, TUNNEL_APP_MARK};
use zbus::{Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use crate::{
    address::{Address, longest_prefix},
    around::{ACTIVE, DEVICE, KEPT, SETTINGS, SETTINGS_AT, Settings, said_of},
    network::{MANAGER, MANAGER_AT},
    said::taken,
    served::{NotDone, answered, called},
    words,
};

pub(crate) const MARK: u32 = 0x5644;
const SINK_TABLE: u32 = 0x5643;
pub(crate) const BLOCKS_FOR: &str = "vde.blocks-for";
pub(crate) const LETS_THE_HOUSE: &str = "vde.local-network";
pub(crate) const APPS_MODE: &str = "vde.apps-mode";
pub(crate) const STANDS_ASIDE_FOR: &str = "vde.stands-aside-for";
pub(crate) const WHY: &str = "vde.stands-aside-because";
pub(crate) const BEFORE_ALL_OTHERS: i32 = -200;
const AS_LONG_AS_NOTHING_ELSE_ANSWERS: i32 = -100;
const YES: &str = "yes";
pub(crate) const INTERFACE: &str = "vde-guard";
const EVERY_NAME: &str = "~";
const MAIN: u32 = 254;
const BYPASSED: u32 = 4390;
const WHAT_IS_SEALED: u32 = 4400;
const INSIDE: u32 = 4401;
const NAMES: u32 = 4402;
const NEVER_BESIDE_IT: u32 = 4403;
const NEARBY: u32 = 4404;
const ALL: u32 = 4405;
const NOTHING_ELSE: u32 = 4406;
const TCP: u8 = 6;
const UDP: u8 = 17;
const DNS: u16 = 53;
const DNS_OVER_TLS: u16 = 853;
const UNREACHABLE: u8 = 7;
const WHOLE_MARK: u32 = u32::MAX;

pub(crate) type Made<'a> = HashMap<&'static str, HashMap<&'static str, Variant<'a>>>;

pub(crate) type Rule = HashMap<&'static str, Variant<'static>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aside {
    Trusted,
    SigningIn,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub is_up: bool,
    pub lets_the_house_through: bool,
    pub stands_aside: Option<Aside>,
    pub(crate) kept: OwnedObjectPath,
    pub(crate) active: Option<OwnedObjectPath>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Guard {
    pub(crate) tunnel: String,
    pub(crate) name: String,
    pub(crate) mark: u32,
    pub(crate) by_itself: bool,
    pub(crate) lets_the_house_through: bool,
    pub(crate) apps_mode: TunnelAppsMode,
    pub(crate) inside: Vec<Address>,
    pub(crate) of_other_tunnels: Vec<Address>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    V4,
    V6,
}

pub(crate) const fn app_mark_for(mode: TunnelAppsMode, wg_mark: u32) -> Option<u32> {
    match mode {
        TunnelAppsMode::All => None,

        TunnelAppsMode::Except => Some(if wg_mark == BYPASS_MARK {
            BYPASS_MARK + 2
        } else {
            BYPASS_MARK
        }),

        TunnelAppsMode::Only => Some(if wg_mark == TUNNEL_APP_MARK {
            TUNNEL_APP_MARK + 2
        } else {
            TUNNEL_APP_MARK
        }),
    }
}

impl Aside {
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Trusted => "trusted",
            Self::SigningIn => "signing-in",
        }
    }

    pub(crate) fn named(id: &str) -> Option<Self> {
        [Self::Trusted, Self::SigningIn]
            .into_iter()
            .find(|aside| aside.id() == id)
    }
}

impl Block {
    pub fn unknown(is_up: bool, lets_the_house_through: bool) -> Self {
        Self {
            is_up,
            lets_the_house_through,
            ..Self::default()
        }
    }
}

impl Family {
    const fn number(self) -> i32 {
        const AF_INET: i32 = 2;
        const AF_INET6: i32 = 10;

        match self {
            Self::V4 => AF_INET,
            Self::V6 => AF_INET6,
        }
    }

    const fn is_of(self, address: &Address) -> bool {
        address.ip.is_ipv4() == matches!(self, Self::V4)
    }

    const fn of_the_guard(self) -> IpAddr {
        match self {
            Self::V4 => IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
            Self::V6 => IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
        }
    }

    const fn house(self) -> &'static [Address] {
        const fn v4(a: u8, b: u8, prefix: u8) -> Address {
            Address {
                ip: IpAddr::V4(Ipv4Addr::new(a, b, 0, 0)),
                prefix,
            }
        }

        const fn v6(first: u16, prefix: u8) -> Address {
            Address {
                ip: IpAddr::V6(Ipv6Addr::new(first, 0, 0, 0, 0, 0, 0, 0)),
                prefix,
            }
        }

        const V4: &[Address] = &[
            v4(10, 0, 8),
            v4(172, 16, 12),
            v4(192, 168, 16),
            v4(169, 254, 16),
        ];
        const V6: &[Address] = &[v6(0xfc00, 7), v6(0xfe80, 10)];

        match self {
            Self::V4 => V4,
            Self::V6 => V6,
        }
    }
}

pub(crate) fn tunnel_routing_rules(
    family: Family,
    wg_mark: u32,
    mode: TunnelAppsMode,
    inside: &[Address],
    of_other_tunnels: &[Address],
) -> Vec<Rule> {
    let make = |priority: u32, more: Vec<(&'static str, Variant<'static>)>| -> Rule {
        [
            ("family", Variant::from(family.number())),
            ("priority", Variant::from(priority)),
        ]
        .into_iter()
        .chain(more)
        .collect()
    };

    match mode {
        TunnelAppsMode::All => Vec::new(),

        TunnelAppsMode::Except => {
            let bypass = app_mark_for(TunnelAppsMode::Except, wg_mark).expect("bypass mark");

            vec![make(
                BYPASSED,
                vec![
                    ("fwmark", Variant::from(bypass)),
                    ("fwmask", Variant::from(WHOLE_MARK)),
                    ("table", Variant::from(MAIN)),
                ],
            )]
        }

        TunnelAppsMode::Only => {
            let chosen = app_mark_for(TunnelAppsMode::Only, wg_mark).expect("chosen mark");
            let mark_fields = || {
                [
                    ("fwmark", Variant::from(chosen)),
                    ("fwmask", Variant::from(WHOLE_MARK)),
                ]
            };
            let to = |address: &Address| {
                [
                    ("to", Variant::from(address.network().ip.to_string())),
                    ("to-len", Variant::from(address.prefix)),
                ]
            };
            let mine = || ("table", Variant::from(wg_mark));
            let main = || ("table", Variant::from(MAIN));
            let nowhere = || ("action", Variant::from(UNREACHABLE));

            let inside_rules =
                inside
                    .iter()
                    .filter(|address| family.is_of(address))
                    .map(|address| {
                        make(
                            INSIDE,
                            mark_fields()
                                .into_iter()
                                .chain(to(address))
                                .chain([mine()])
                                .collect(),
                        )
                    });
            let name_rules = name_ports().map(|ports| {
                make(
                    NAMES,
                    mark_fields()
                        .into_iter()
                        .chain(ports)
                        .chain([mine()])
                        .collect(),
                )
            });
            let other_rules = of_other_tunnels
                .iter()
                .filter(|address| family.is_of(address))
                .map(|address| {
                    make(
                        NEARBY,
                        mark_fields()
                            .into_iter()
                            .chain(to(address))
                            .chain([main(), ("suppress-prefixlength", Variant::from(0_i32))])
                            .collect(),
                    )
                });

            inside_rules
                .chain(name_rules)
                .chain(other_rules)
                .chain([
                    make(ALL, mark_fields().into_iter().chain([mine()]).collect()),
                    make(
                        NOTHING_ELSE,
                        mark_fields().into_iter().chain([nowhere()]).collect(),
                    ),
                ])
                .collect()
        }
    }
}

fn name_ports() -> impl Iterator<Item = [(&'static str, Variant<'static>); 3]> {
    [
        (UDP, DNS),
        (TCP, DNS),
        (UDP, DNS_OVER_TLS),
        (TCP, DNS_OVER_TLS),
    ]
    .map(|(protocol, port)| {
        [
            ("ipproto", Variant::from(protocol)),
            ("dport-start", Variant::from(port)),
            ("dport-end", Variant::from(port)),
        ]
    })
    .into_iter()
}

impl Guard {
    pub(crate) fn settings(&self) -> Made<'_> {
        const MANUAL: &str = "manual";

        let overrides_dns = self.apps_mode != TunnelAppsMode::Only;
        let of_a_family = |family: Family| {
            let own = family.of_the_guard();
            let address: HashMap<&str, Variant<'_>> = HashMap::from([
                ("address", Variant::from(own.to_string())),
                ("prefix", Variant::from(u32::from(longest_prefix(own)))),
            ]);
            let mut settings = HashMap::from([
                ("method", Variant::from(MANUAL)),
                ("address-data", Variant::from(vec![address])),
                ("routing-rules", Variant::from(self.rules(family))),
            ]);

            if self.apps_mode == TunnelAppsMode::Except && matches!(family, Family::V4) {
                let sink: HashMap<&str, Variant<'_>> = HashMap::from([
                    ("dest", Variant::from("0.0.0.0")),
                    ("prefix", Variant::from(0_u32)),
                    ("table", Variant::from(SINK_TABLE)),
                ]);

                settings.insert("route-data", Variant::from(vec![sink]));
            }

            if overrides_dns {
                settings.insert(
                    "dns-priority",
                    Variant::from(AS_LONG_AS_NOTHING_ELSE_ANSWERS),
                );

                if let IpAddr::V4(own) = own {
                    let nobody = vec![u32::from_ne_bytes(own.octets())];

                    settings.insert("dns", Variant::from(nobody));
                    settings.insert("dns-search", Variant::from(vec![EVERY_NAME]));
                }
            }

            settings
        };
        let house = if self.lets_the_house_through {
            YES
        } else {
            "no"
        };
        let mut data = HashMap::from([(BLOCKS_FOR, self.tunnel.as_str()), (LETS_THE_HOUSE, house)]);

        if self.apps_mode != TunnelAppsMode::All {
            data.insert(APPS_MODE, self.apps_mode.as_str());
        }

        let connection = HashMap::from([
            ("id", Variant::from(words::vpn_guard_of(&self.name))),
            ("type", Variant::from("dummy")),
            ("interface-name", Variant::from(INTERFACE)),
            ("autoconnect", Variant::from(self.by_itself)),
        ]);

        HashMap::from([
            ("connection", connection),
            ("dummy", HashMap::new()),
            ("ipv4", of_a_family(Family::V4)),
            ("ipv6", of_a_family(Family::V6)),
            ("user", HashMap::from([("data", Variant::from(data))])),
        ])
    }

    fn rules(&self, family: Family) -> Vec<Rule> {
        let rule = |priority: u32, more: Vec<(&'static str, Variant<'static>)>| -> Rule {
            [
                ("family", Variant::from(family.number())),
                ("priority", Variant::from(priority)),
            ]
            .into_iter()
            .chain(more)
            .collect()
        };
        let to = |address: &Address| {
            [
                ("to", Variant::from(address.network().ip.to_string())),
                ("to-len", Variant::from(address.prefix)),
            ]
        };
        let mine = || ("table", Variant::from(self.mark));
        let main = || ("table", Variant::from(MAIN));
        let uses_sink = self.apps_mode == TunnelAppsMode::Except && matches!(family, Family::V4);
        let nowhere = || {
            if uses_sink {
                ("table", Variant::from(SINK_TABLE))
            } else {
                ("action", Variant::from(UNREACHABLE))
            }
        };
        let scoped: Vec<(&'static str, Variant<'static>)> =
            if self.apps_mode == TunnelAppsMode::Only {
                let chosen = app_mark_for(TunnelAppsMode::Only, self.mark).expect("chosen mark");

                vec![
                    ("fwmark", Variant::from(chosen)),
                    ("fwmask", Variant::from(WHOLE_MARK)),
                ]
            } else {
                Vec::new()
            };
        let with_scope = |more: Vec<(&'static str, Variant<'static>)>| {
            scoped
                .iter()
                .map(|(k, v)| (*k, v.try_clone().expect("clone variant")))
                .chain(more)
                .collect::<Vec<_>>()
        };

        let bypassed: Option<Rule> = if self.apps_mode == TunnelAppsMode::Except {
            let bypass = app_mark_for(TunnelAppsMode::Except, self.mark).expect("bypass mark");

            Some(rule(
                BYPASSED,
                vec![
                    ("fwmark", Variant::from(bypass)),
                    ("fwmask", Variant::from(WHOLE_MARK)),
                    main(),
                ],
            ))
        } else {
            None
        };

        let sealed = vec![
            ("fwmark", Variant::from(self.mark)),
            ("fwmask", Variant::from(WHOLE_MARK)),
            main(),
        ];
        let inside = || {
            self.inside
                .iter()
                .filter(|address| family.is_of(address))
                .map(to)
        };

        let through_it = inside()
            .map(|to| rule(INSIDE, with_scope(to.into_iter().chain([mine()]).collect())))
            .chain(
                name_ports()
                    .map(|of| rule(NAMES, with_scope(of.into_iter().chain([mine()]).collect()))),
            );
        let or_not_at_all = inside()
            .map(|to| to.to_vec())
            .chain(name_ports().map(|of| of.to_vec()))
            .map(|what| {
                rule(
                    NEVER_BESIDE_IT,
                    with_scope(what.into_iter().chain([nowhere()]).collect()),
                )
            });

        let house: &[Address] = if self.lets_the_house_through {
            family.house()
        } else {
            &[]
        };
        let nearby = self
            .of_other_tunnels
            .iter()
            .filter(|address| family.is_of(address))
            .chain(house)
            .map(|address| {
                let only_what_is_named = ("suppress-prefixlength", Variant::from(0_i32));

                rule(
                    NEARBY,
                    with_scope(
                        to(address)
                            .into_iter()
                            .chain([main(), only_what_is_named])
                            .collect(),
                    ),
                )
            });

        bypassed
            .into_iter()
            .chain([rule(WHAT_IS_SEALED, sealed)])
            .chain(through_it)
            .chain(or_not_at_all)
            .chain(nearby)
            .chain([
                rule(ALL, with_scope(vec![mine()])),
                rule(NOTHING_ELSE, with_scope(vec![nowhere()])),
            ])
            .collect()
    }

    pub(crate) async fn added_over(
        &self,
        connection: &Connection,
    ) -> Result<OwnedObjectPath, NotDone> {
        answered(
            connection,
            (MANAGER, SETTINGS_AT, SETTINGS),
            "AddConnection",
            &(self.settings(),),
        )
        .await?
        .ok_or(NotDone::NoService)
    }

    pub(crate) async fn written_over(
        &self,
        connection: &Connection,
        block: &Block,
    ) -> Result<(), NotDone> {
        const TO_DISK: u32 = 1;

        let nothing: HashMap<&str, Variant<'_>> = HashMap::new();
        let before: Settings = answered(
            connection,
            (MANAGER, block.kept.as_str(), KEPT),
            "GetSettings",
            &(),
        )
        .await?
        .ok_or(NotDone::NoService)?;
        let mut settings = self.settings();

        if let Some(uuid) = before
            .get("connection")
            .and_then(|about| about.get("uuid"))
            .and_then(|uuid| String::try_from(uuid.clone()).ok())
            && let Some(about) = settings.get_mut("connection")
        {
            about.insert("uuid", Variant::from(uuid));
        }

        answered::<_, HashMap<String, OwnedVariant>>(
            connection,
            (MANAGER, block.kept.as_str(), KEPT),
            "Update2",
            &(settings, TO_DISK, nothing),
        )
        .await?;

        if let Some(active) = &block.active {
            applied_again(connection, active).await?;
        }

        Ok(())
    }
}

pub(crate) struct Opening {
    active: OwnedObjectPath,
}

impl Opening {
    pub(crate) async fn made_over(
        connection: &Connection,
        tunnel: &str,
        why: Aside,
    ) -> Result<Self, NotDone> {
        let nowhere = ObjectPath::try_from("/")?;
        let off = || HashMap::from([("method", Variant::from("disabled"))]);
        let data = HashMap::from([(STANDS_ASIDE_FOR, tunnel), (WHY, why.id())]);

        let mut about = HashMap::from([
            ("id", Variant::from(words::vpn_guard_stands_aside())),
            ("type", Variant::from("dummy")),
            ("interface-name", Variant::from(INTERFACE)),
            ("autoconnect", Variant::from(false)),
        ]);

        if let Ok(person) = env::var("USER") {
            let only_this_person = format!("user:{person}:");

            about.insert("permissions", Variant::from(vec![only_this_person]));
        }

        let settings: Made<'_> = HashMap::from([
            ("connection", about),
            ("dummy", HashMap::new()),
            ("ipv4", off()),
            ("ipv6", off()),
            ("user", HashMap::from([("data", Variant::from(data))])),
        ]);
        let only_as_long_as_we_live = HashMap::from([
            ("persist", Variant::from("volatile")),
            ("bind-activation", Variant::from("dbus-client")),
        ]);

        let made = answered::<
            _,
            (
                OwnedObjectPath,
                OwnedObjectPath,
                HashMap<String, OwnedVariant>,
            ),
        >(
            connection,
            (MANAGER, MANAGER_AT, MANAGER),
            "AddAndActivateConnection2",
            &(settings, &nowhere, &nowhere, only_as_long_as_we_live),
        )
        .await?;
        let (_, active, _) = made.ok_or(NotDone::NoService)?;

        Ok(Self { active })
    }

    pub(crate) async fn stands(&self, connection: &Connection) -> bool {
        const ACTIVATED: u32 = 2;

        said_of(connection, &self.active, ACTIVE)
            .await
            .is_ok_and(|said| taken::<u32>(&said, "State").is_some_and(|state| state <= ACTIVATED))
    }
}

async fn applied_again(connection: &Connection, active: &OwnedObjectPath) -> Result<(), NotDone> {
    const WHATEVER_IS_APPLIED: u64 = 0;
    const NO_FLAGS: u32 = 0;

    let said = said_of(connection, active, ACTIVE).await?;
    let devices: Vec<OwnedObjectPath> = taken(&said, "Devices").unwrap_or_default();

    for device in devices {
        let as_it_is_kept: HashMap<&str, HashMap<&str, Variant<'_>>> = HashMap::new();

        called(
            connection,
            (MANAGER, device.as_str(), DEVICE),
            "Reapply",
            &(as_it_is_kept, WHATEVER_IS_APPLIED, NO_FLAGS),
        )
        .await?;
    }

    Ok(())
}

pub(crate) fn lets_the_house_through(data: &HashMap<String, String>) -> bool {
    data.get(LETS_THE_HOUSE).is_some_and(|said| said == YES)
}

#[cfg(test)]
mod tests {
    use vde_config::TunnelAppsMode;
    use vde_work::{BYPASS_MARK, TUNNEL_APP_MARK};
    use zbus::Variant;

    use super::{BYPASSED, Family, Guard, MARK, Rule, app_mark_for, tunnel_routing_rules};
    use crate::address::Address;

    fn guard(lets_the_house_through: bool, apps_mode: TunnelAppsMode) -> Guard {
        Guard {
            tunnel: "office".to_owned(),
            name: "Office".to_owned(),
            mark: MARK,
            by_itself: true,
            lets_the_house_through,
            apps_mode,
            inside: Address::read("10.8.0.1/32").into_iter().collect(),
            of_other_tunnels: Address::read("10.9.0.0/16").into_iter().collect(),
        }
    }

    fn priority(rule: &Rule) -> u32 {
        match rule["priority"] {
            Variant::U32(priority) => priority,
            _ => 0,
        }
    }

    #[test]
    fn whatever_finds_no_way_through_the_tunnel_ends_at_the_last_rule() {
        for family in [Family::V4, Family::V6] {
            let rules = guard(true, TunnelAppsMode::All).rules(family);
            let last = rules.last().unwrap();

            assert!(rules.iter().map(priority).is_sorted());
            assert_eq!(last["action"], Variant::from(7_u8));
            assert!(!last.contains_key("to") && !last.contains_key("fwmark"));
        }
    }

    #[test]
    fn names_end_before_the_house_is_let_through() {
        let rules = guard(true, TunnelAppsMode::All).rules(Family::V4);
        let ends: Vec<u32> = rules
            .iter()
            .filter(|rule| rule.contains_key("action") && rule.contains_key("dport-start"))
            .map(priority)
            .collect();
        let house = rules
            .iter()
            .filter(|rule| rule.contains_key("suppress-prefixlength"))
            .map(priority)
            .min();

        assert_eq!(ends.len(), 4);
        assert!(ends.into_iter().max() < house);
    }

    #[test]
    fn the_house_and_the_other_tunnels_are_reached_only_by_a_route_of_their_own() {
        let nearby = |guard: Guard| {
            guard
                .rules(Family::V4)
                .into_iter()
                .filter(|rule| rule.contains_key("suppress-prefixlength"))
                .map(|rule| rule["to"].to_string())
                .collect::<Vec<_>>()
        };

        assert_eq!(nearby(guard(false, TunnelAppsMode::All)).len(), 1);
        assert_eq!(nearby(guard(true, TunnelAppsMode::All)).len(), 5);
    }

    #[test]
    fn except_mode_places_bypass_mark_before_all_guard_rules() {
        for family in [Family::V4, Family::V6] {
            let guard = guard(true, TunnelAppsMode::Except);
            let rules = guard.rules(family);

            assert!(rules.iter().map(priority).is_sorted());
            assert_eq!(priority(&rules[0]), BYPASSED);
            assert_eq!(rules[0]["fwmark"], Variant::from(BYPASS_MARK));
            assert_eq!(rules[0]["table"], Variant::from(254_u32));

            if matches!(family, Family::V4) {
                assert_eq!(
                    rules.last().unwrap()["table"],
                    Variant::from(super::SINK_TABLE)
                );
                assert!(guard.settings()["ipv4"].contains_key("route-data"));
            } else {
                assert_eq!(rules.last().unwrap()["action"], Variant::from(7_u8));
            }
        }
    }

    #[test]
    fn only_mode_scopes_every_guard_rule_after_sealed_packets_and_leaves_system_dns_alone() {
        for family in [Family::V4, Family::V6] {
            let guard = guard(true, TunnelAppsMode::Only);
            let rules = guard.rules(family);

            assert!(rules.iter().map(priority).is_sorted());
            assert_eq!(rules[0]["fwmark"], Variant::from(MARK));

            for rule in &rules[1..] {
                assert_eq!(rule["fwmark"], Variant::from(TUNNEL_APP_MARK));
            }

            let settings = guard.settings();

            assert!(!settings["ipv4"].contains_key("dns"));
            assert!(!settings["ipv4"].contains_key("dns-priority"));
            assert!(!settings["ipv6"].contains_key("dns-priority"));
        }
    }

    #[test]
    fn unblocked_tunnel_rules_cover_except_and_only_for_both_families() {
        let inside: Vec<Address> = Address::read("10.8.0.1/32").into_iter().collect();

        for family in [Family::V4, Family::V6] {
            assert!(
                tunnel_routing_rules(family, MARK, TunnelAppsMode::All, &inside, &[]).is_empty()
            );

            let except = tunnel_routing_rules(family, MARK, TunnelAppsMode::Except, &inside, &[]);

            assert_eq!(except.len(), 1);
            assert_eq!(except[0]["fwmark"], Variant::from(BYPASS_MARK));

            let only = tunnel_routing_rules(family, MARK, TunnelAppsMode::Only, &inside, &[]);

            assert!(only.iter().map(priority).is_sorted());
            assert!(
                only.iter()
                    .all(|rule| rule["fwmark"] == Variant::from(TUNNEL_APP_MARK))
            );
            assert_eq!(only.last().unwrap()["action"], Variant::from(7_u8));
        }

        assert_ne!(
            app_mark_for(TunnelAppsMode::Except, BYPASS_MARK),
            Some(BYPASS_MARK)
        );
        assert_ne!(
            app_mark_for(TunnelAppsMode::Only, TUNNEL_APP_MARK),
            Some(TUNNEL_APP_MARK)
        );
    }
}
