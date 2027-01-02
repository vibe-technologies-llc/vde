use std::thread;

use jiff::{Timestamp, tz::TimeZone};
use vde_config::Hours;
use vde_dates::Dates;
use vde_programs::{Entry, FLATPAK, LastUsed};
use vde_status::{Asks, Decided, Decision, Permission, Served, permissions};
use vde_toolkit::{Desk, Post};

use crate::{Message, words};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nameable {
    pub key: String,
    pub entry: Entry,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Looked(Vec<Nameable>, LastUsed),
    Choose(String),
    Heard(Served<Vec<Decided>, Decision>),
    Decide(Decision),
}

#[derive(Default)]
pub struct Permitting {
    pub programs: Vec<Nameable>,
    pub chosen: Option<String>,
    pub decided: Option<Vec<Decided>>,
    pub used: LastUsed,
    asks: Option<Asks<Decision>>,
}

impl Nameable {
    pub fn app(&self) -> &str {
        self.key.strip_prefix(FLATPAK).unwrap_or(&self.entry.id)
    }
}

impl Permitting {
    pub fn look(&mut self, post: &Post<Message>) {
        let looks = post.clone();

        thread::spawn(move || {
            let looked = Asked::Looked(nameable(vde_programs::all()), LastUsed::load());

            looks.send(Message::Permitting(looked));
        });

        match &self.asks {
            Some(asks) => asks.looks(),

            None => {
                let post = post.clone();

                self.asks = Some(permissions(move |heard| {
                    post.send(Message::Permitting(Asked::Heard(heard)))
                }));
            }
        }
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Looked(programs, used) => {
                self.programs = programs;
                self.used = used;
            }

            Asked::Choose(key) => {
                self.chosen = Some(key);
                desk.leave_the_leaf();
            }

            Asked::Heard(Served::Now(decided)) => self.decided = decided,

            Asked::Heard(Served::Answered(_, outcome)) => {
                if let Err(why) = outcome {
                    desk.say(why.to_string());
                }

                if let Some(asks) = &self.asks {
                    asks.looks();
                }
            }

            Asked::Decide(decision) => {
                if let Some(asks) = &self.asks {
                    asks.does(decision);
                }
            }
        }
    }

    pub fn chosen(&self) -> Option<&Nameable> {
        let chosen = self.chosen.as_deref()?;

        self.programs.iter().find(|program| program.key == chosen)
    }

    pub fn is_allowed(&self, permission: Permission, app: &str) -> Option<bool> {
        self.decided
            .iter()
            .flatten()
            .find(|decided| decided.permission == permission && decided.app == app)
            .map(|decided| decided.is_allowed)
    }

    pub fn last_used(&self, program: &str, permission: &str, hours: Hours) -> Option<String> {
        let used = Timestamp::try_from(self.used.of(program, permission)?).ok()?;
        let day = used.to_zoned_datetime(TimeZone::system()).date();
        let today = Timestamp::now()
            .to_zoned_datetime(TimeZone::system())
            .date();

        Some(if day == today {
            words::security_used_today().to_owned()
        } else if day.tomorrow().ok() == Some(today) {
            words::security_used_yesterday().to_owned()
        } else {
            words::security_used_on(Dates::of_the_person(hours).date_in_short(day))
        })
    }
}

pub fn nameable(entries: Vec<Entry>) -> Vec<Nameable> {
    let mut found: Vec<Nameable> = entries
        .into_iter()
        .filter(|entry| !entry.id.starts_with("vde-"))
        .filter_map(|entry| {
            Some(Nameable {
                key: vde_programs::kept_as(&entry)?,
                entry,
            })
        })
        .collect();

    found.sort_by_cached_key(|program| (program.entry.name.to_lowercase(), program.key.clone()));
    found
}
