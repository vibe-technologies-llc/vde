use std::collections::{BTreeMap, VecDeque};

use jiff::Timestamp;
use serde_json::Value;

use crate::{
    client::Client,
    containers::Health,
    error::{About, Error},
    json::{self, Fields},
    limits,
    listening::{Ear, Listening, Told},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Container,
    Image,
    Volume,
    Network,
    Daemon,
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Created,
    Started,
    Stopped,
    Died,
    Killed,
    Paused,
    Unpaused,
    Restarted,
    Renamed,
    Removed,
    Pulled,
    Health(Health),
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: Kind,
    pub action: Action,
    pub id: String,
    pub name: Option<String>,
    pub at: Timestamp,
    pub attributes: BTreeMap<String, String>,
}

#[derive(Debug)]
pub enum Heard {
    Happened(Event),
    Broke(Error),
    Resumed,
}

impl Kind {
    fn named(name: &str) -> Self {
        match name {
            "container" => Self::Container,
            "image" => Self::Image,
            "volume" => Self::Volume,
            "network" => Self::Network,
            "daemon" => Self::Daemon,
            other => Self::Other(other.to_owned()),
        }
    }
}

impl Action {
    fn named(name: &str) -> Self {
        if let Some(health) = name.strip_prefix("health_status")
            && let Some(health) = Health::named(health.trim_start_matches([':', ' ']))
        {
            return Self::Health(health);
        }

        match name {
            "create" => Self::Created,
            "start" => Self::Started,
            "stop" => Self::Stopped,
            "die" | "died" => Self::Died,
            "kill" => Self::Killed,
            "pause" => Self::Paused,
            "unpause" => Self::Unpaused,
            "restart" => Self::Restarted,
            "rename" => Self::Renamed,
            "destroy" | "remove" | "delete" => Self::Removed,
            "pull" => Self::Pulled,
            other => Self::Other(other.to_owned()),
        }
    }
}

fn event(told: &Value) -> Option<Event> {
    let actor = told.at("Actor");
    let attributes = actor.labels("Attributes");
    let name = attributes
        .get("name")
        .filter(|name| !name.is_empty())
        .cloned();
    let at = match told.signed("timeNano") {
        Some(nanoseconds) => Timestamp::from_nanosecond(i128::from(nanoseconds)).ok()?,
        None => Timestamp::from_second(told.signed("time")?).ok()?,
    };

    Some(Event {
        kind: Kind::named(&told.text("Type")?),
        action: Action::named(&told.text("Action")?),
        id: actor
            .text("ID")
            .or_else(|| told.text("id"))
            .or_else(|| name.clone())
            .unwrap_or_default(),
        name,
        at,
        attributes,
    })
}

struct Memory {
    newest: Timestamp,
    seen: VecDeque<Event>,
}

impl Memory {
    fn is_new(&mut self, event: &Event) -> bool {
        if self.seen.contains(event) {
            return false;
        }

        if self.seen.len() == limits::REMEMBERED_EVENTS {
            self.seen.pop_front();
        }

        self.newest = self.newest.max(event.at);
        self.seen.push_back(event.clone());

        true
    }
}

fn listen(client: &Client, ear: &Ear, mut told: impl FnMut(Told<Heard>) -> bool) {
    let mut memory = Memory {
        newest: Timestamp::now(),
        seen: VecDeque::new(),
    };
    let mut pause = limits::FIRST_PAUSE;
    let mut broken = false;

    while !ear.is_stopped() {
        let path = format!(
            "/events?since={}.{:09}",
            memory.newest.as_second(),
            memory.newest.subsec_nanosecond().max(0)
        );
        let why = match client.streamed(ear, "GET", &path, &About::Nothing) {
            Ok(None) => return,

            Ok(Some(answer)) => {
                if broken && !told(Told::Now(Heard::Resumed)) {
                    return;
                }

                broken = false;
                pause = limits::FIRST_PAUSE;

                let ended = answer.each_line(|line| {
                    let heard = json::parsed(line).ok().as_ref().and_then(event);
                    let Some(event) = heard.filter(|event| memory.is_new(event)) else {
                        return Ok(true);
                    };

                    let going = !ear.is_stopped() && told(Told::Now(Heard::Happened(event)));

                    if !going {
                        ear.stop();
                    }

                    Ok(going)
                });

                ended.err().unwrap_or(Error::CutOff)
            }

            Err(error) => error,
        };

        if ear.is_stopped() {
            return;
        }

        if matches!(why, Error::NotAllowed { .. }) {
            told(Told::Ended(Err(why)));

            return;
        }

        if !broken && !told(Told::Now(Heard::Broke(why))) {
            return;
        }

        broken = true;
        ear.pause(pause);
        pause = (pause * 2).min(limits::LONGEST_PAUSE);
    }
}

impl Client {
    pub fn events(&self, told: impl FnMut(Told<Heard>) -> bool + Send + 'static) -> Listening {
        let client = self.clone();

        Listening::begun(move |ear| listen(&client, ear, told))
    }
}
