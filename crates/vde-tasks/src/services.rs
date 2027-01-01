use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    thread,
};

use vde_load::{Belongs, Process};
use vde_toolkit::{Awaited, Post};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, block_on};

use crate::app::Message;

const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_AT: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const ENDING: &str = ".service";

type Unit = (
    String,
    String,
    String,
    String,
    String,
    String,
    OwnedObjectPath,
    u32,
    String,
    OwnedObjectPath,
);

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Whose {
    #[default]
    Yours,
    TheSystems,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Of(Whose),
    OfOthers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    HasFailed,
    Runs,
    Rests,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub whose: Whose,
    pub unit: String,
    pub name: String,
    pub standing: Standing,
    pub since: Option<u64>,
    pub begins_with_the_session: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Anothers {
    pub person: u32,
    pub unit: String,
    pub is_running: bool,
    pub memory: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Start,
    Stop,
    Restart,
    BeginWithTheSession(bool),
}

impl Default for Shown {
    fn default() -> Self {
        Self::Of(Whose::Yours)
    }
}

impl Anothers {
    pub fn can_be_turned(&self) -> bool {
        is_not_needed(Whose::Yours, &self.unit)
    }
}

impl Service {
    pub fn short(&self) -> &str {
        self.unit.strip_suffix(ENDING).unwrap_or(&self.unit)
    }

    pub fn can_be_turned(&self) -> bool {
        is_not_needed(self.whose, &self.unit)
    }
}

fn is_not_needed(whose: Whose, unit: &str) -> bool {
    const NEEDED_BY_A_PERSON: [&str; 3] = ["dbus.service", "dbus-broker.service", "init.service"];

    match whose {
        Whose::Yours => !NEEDED_BY_A_PERSON.contains(&unit),
        Whose::TheSystems => !vde_work::is_needed(unit),
    }
}

pub fn of_others<'a>(
    processes: impl Iterator<Item = &'a Process>,
    person: u32,
    stopped: &BTreeSet<(u32, String)>,
) -> Vec<Anothers> {
    let mut all: BTreeMap<(u32, String), u64> = BTreeMap::new();
    let mut signed_in = BTreeSet::new();

    for process in processes.filter(|process| process.person != person) {
        signed_in.insert(process.person);

        if let Belongs::Service(unit) = &*process.belongs {
            *all.entry((process.person, unit.clone())).or_default() += process.memory;
        }
    }

    let resting: Vec<Anothers> = stopped
        .iter()
        .filter(|one| !all.contains_key(one) && signed_in.contains(&one.0))
        .map(|(person, unit)| Anothers {
            person: *person,
            unit: unit.clone(),
            is_running: false,
            memory: 0,
        })
        .collect();
    let mut all: Vec<Anothers> = all
        .into_iter()
        .map(|((person, unit), memory)| Anothers {
            is_running: true,
            person,
            unit,
            memory,
        })
        .chain(resting)
        .collect();

    all.sort_unstable();
    all
}

pub fn are_asked_for(whose: Whose, post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || match block_on(all(whose)) {
        Ok(services) => post.send(Message::Services(whose, services.into())),

        Err(error) => post.send(Message::NoServices(whose, error.to_string())),
    });
}

pub fn is_ordered(unit: String, order: Order, attempt: Option<u64>, post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        let is_done = match block_on(ordered(&unit, order)) {
            Ok(()) => true,

            Err(error) => {
                post.send(Message::Failed(error.to_string()));
                false
            }
        };

        are_asked_for(Whose::Yours, post.clone());
        awaits((Whose::Yours, unit), attempt, is_done, &post);
    });
}

pub fn awaits(
    (whose, unit): (Whose, String),
    attempt: Option<u64>,
    is_done: bool,
    post: &Post<Message>,
) {
    let Some(attempt) = attempt else {
        return;
    };

    if !is_done {
        post.send(Message::NotTurned(whose, unit));
        return;
    }

    thread::sleep(Awaited::PATIENCE);
    post.send(Message::NotTurnedInTime(whose, unit, attempt));
}

async fn all(whose: Whose) -> zbus::Result<Vec<Service>> {
    const PATTERNS: [&str; 1] = ["*.service"];
    const ANY: [&str; 0] = [];

    let bus = match whose {
        Whose::Yours => Connection::session().await?,
        Whose::TheSystems => Connection::system().await?,
    };
    let manager = manager_on(&bus).await?;
    let units: Vec<Unit> = manager
        .call("ListUnitsByPatterns", &(&ANY[..], &PATTERNS[..]))
        .await?;
    let files: Vec<(String, String)> = manager
        .call("ListUnitFilesByPatterns", &(&ANY[..], &PATTERNS[..]))
        .await?;
    let begin = beginning(&files);

    let mut services: Vec<(Service, OwnedObjectPath)> = units
        .into_iter()
        .filter_map(|unit| told(unit, &begin, whose))
        .collect();

    for (service, path) in &mut services {
        if service.standing == Standing::Runs {
            service.since = since(&bus, path).await;
        }
    }

    let mut services: Vec<Service> = services.into_iter().map(|(service, _)| service).collect();

    services.sort_by_cached_key(|service| (service.standing, service.name.to_lowercase()));
    Ok(services)
}

fn beginning(files: &[(String, String)]) -> HashMap<&str, bool> {
    files
        .iter()
        .filter_map(|(path, state)| {
            let begins = match state.as_str() {
                "enabled" => true,
                "disabled" => false,
                _ => return None,
            };

            Some((path.rsplit('/').next()?, begins))
        })
        .collect()
}

fn told(
    unit: Unit,
    begin: &HashMap<&str, bool>,
    whose: Whose,
) -> Option<(Service, OwnedObjectPath)> {
    const OF_PROGRAMS: &str = "app-";

    let (unit, name, loaded, active, sub, _, path, ..) = unit;
    let begins = begin.get(unit.as_str()).copied();

    let standing = match (active.as_str(), sub.as_str()) {
        ("failed", _) => Standing::HasFailed,
        ("active", "running") | ("activating" | "reloading", _) => Standing::Runs,
        _ if begins == Some(true) => Standing::Rests,
        _ => return None,
    };

    let is_worth_telling = loaded == "loaded" && !unit.starts_with(OF_PROGRAMS);

    is_worth_telling.then(|| {
        (
            Service {
                whose,
                name: if name.trim().is_empty() || name == unit {
                    named_by_its_unit(&unit).to_owned()
                } else {
                    name
                },
                unit,
                standing,
                since: None,
                begins_with_the_session: begins,
            },
            path,
        )
    })
}

pub fn named_by_its_unit(unit: &str) -> &str {
    const BEGUN_BY_THE_BUS: &str = "dbus-";

    let short = unit.strip_suffix(ENDING).unwrap_or(unit);

    let of_the_bus = short
        .strip_prefix(BEGUN_BY_THE_BUS)
        .and_then(|told| told.split_once('-'))
        .filter(|(connection, _)| connection.starts_with(':'))
        .map(|(_, name)| name.split_once('@').map_or(name, |(name, _)| name));

    of_the_bus.unwrap_or(short)
}

async fn since(bus: &Connection, unit: &OwnedObjectPath) -> Option<u64> {
    let value: OwnedVariant = bus
        .call_method(
            Some(SYSTEMD),
            unit,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.freedesktop.systemd1.Unit", "ActiveEnterTimestamp"),
        )
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()?;

    u64::try_from(value).ok().filter(|since| *since > 0)
}

async fn ordered(unit: &str, order: Order) -> zbus::Result<()> {
    const INSTEAD: &str = "replace";

    let bus = Connection::session().await?;
    let manager = manager_on(&bus).await?;
    let units = [unit];

    let turns = match order {
        Order::Start => "StartUnit",
        Order::Stop => "StopUnit",
        Order::Restart => "RestartUnit",

        Order::BeginWithTheSession(begins) => {
            if begins {
                manager
                    .call_method("EnableUnitFiles", &(&units[..], false, false))
                    .await?;
            } else {
                manager
                    .call_method("DisableUnitFiles", &(&units[..], false))
                    .await?;
            }

            return manager.call_method("Reload", &()).await.map(drop);
        }
    };

    manager.call_method(turns, &(unit, INSTEAD)).await.map(drop)
}

async fn manager_on(bus: &Connection) -> zbus::Result<Proxy<'static>> {
    Proxy::new(bus, SYSTEMD, SYSTEMD_AT, MANAGER).await
}

#[cfg(test)]
mod tests {
    use zbus::block_on;

    use super::{Whose, all, named_by_its_unit};

    #[test]
    fn a_service_without_a_name_is_called_as_its_unit_and_one_of_the_bus_as_it_is_called_there() {
        for (unit, name) in [
            ("dbus-:1.2-org.kde.kwalletd6@0.service", "org.kde.kwalletd6"),
            ("dbus-broker.service", "dbus-broker"),
            ("gamemoded.service", "gamemoded"),
        ] {
            assert_eq!(named_by_its_unit(unit), name);
        }
    }

    #[test]
    #[ignore = "reads what runs for whoever looks at it, and changes nothing"]
    fn the_services_of_this_session_are_listed() {
        for service in block_on(all(Whose::Yours)).unwrap() {
            println!("{service:?}");
        }
    }
}
