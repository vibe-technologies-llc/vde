use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::{Page, Power, Powers, Settings};
use vde_words::common;
use zbus::{Connection, Message, Variant, block_on};

use crate::{
    error::Result,
    notification::{DEFAULT, SERVICE, SERVICE_AT, listens_to_notices, posted},
    words,
};

const ALLOW: &str = "allow";

type Asked = BTreeSet<Power>;

#[derive(Debug, PartialEq, Eq)]
enum Pressed {
    Allow(String, Asked),
    Look(Option<String>),
}

#[derive(Debug, Default)]
struct Notice {
    program: String,
    powers: Asked,
    service: Option<String>,
    token: Option<String>,
}

#[derive(Debug, Default)]
struct Held {
    powers: Powers,
    gathered: BTreeMap<String, Asked>,
    told_of_the_unknown: Asked,
    notices: HashMap<u32, Notice>,
}

pub struct Refusals {
    held: Mutex<Held>,
    bus: Connection,
}

impl Held {
    fn gathers(&mut self, program: &str, power: Power) -> bool {
        let is_known = if program.is_empty() {
            !self.told_of_the_unknown.insert(power)
        } else {
            self.powers.said_of(program, power).is_some()
        };

        if is_known {
            return false;
        }

        let is_first = !self.gathered.contains_key(program);

        self.gathered
            .entry(program.to_owned())
            .or_default()
            .insert(power);
        is_first
    }

    fn says(&mut self, from: Option<&str>, member: &str, id: u32, said: &str) -> Option<Pressed> {
        let notice = self
            .notices
            .get_mut(&id)
            .filter(|notice| notice.service.as_deref() == from)?;

        match (member, said) {
            ("ActivationToken", _) => {
                notice.token = Some(said.to_owned());
                None
            }

            ("ActionInvoked", ALLOW) => {
                let notice = self.notices.remove(&id)?;

                Some(Pressed::Allow(notice.program, notice.powers))
            }

            ("ActionInvoked", DEFAULT) => Some(Pressed::Look(notice.token.take())),
            _ => None,
        }
    }
}

impl Refusals {
    pub fn told_on(bus: &Connection) -> Result<Arc<Self>> {
        let refusals = Arc::new(Self {
            held: Mutex::default(),
            bus: bus.clone(),
        });
        let hearing = Arc::clone(&refusals);

        listens_to_notices(bus, move |message| hearing.hears(message))?;
        Ok(refusals)
    }

    pub fn settled(&self, powers: &Powers) {
        self.held.lock().powers = powers.clone();
    }

    pub fn comes(self: &Arc<Self>, program: &str, power: &str) {
        const UNTIL_THE_REST_IS_ASKED_FOR: Duration = Duration::from_millis(600);

        let Some(power) = Power::called(power) else {
            return;
        };

        if self.held.lock().gathers(program, power) {
            let (refusals, program) = (Arc::clone(self), program.to_owned());

            thread::spawn(move || {
                thread::sleep(UNTIL_THE_REST_IS_ASKED_FOR);
                refusals.tells_of(program);
            });
        }
    }

    fn tells_of(&self, program: String) {
        let Some(powers) = self.held.lock().gathered.remove(&program) else {
            return;
        };

        self.keeps(&program, &powers, false);

        match block_on(self.posts(&program, &powers)) {
            Ok((id, service)) => {
                self.held.lock().notices.insert(
                    id,
                    Notice {
                        program,
                        powers,
                        service,
                        token: None,
                    },
                );
            }

            Err(error) => eprintln!("vde-portal: nobody was told of a refusal: {error}"),
        }
    }

    fn keeps(&self, program: &str, powers: &Asked, may: bool) {
        if program.is_empty() {
            return;
        }

        let say = |said: &mut Powers| {
            for power in powers {
                said.say(program, *power, may);
            }
        };

        say(&mut self.held.lock().powers);

        if let Err(error) = Settings::change(|settings| say(&mut settings.powers)) {
            eprintln!("vde-portal: what a program may do is not kept: {error}");
        }
    }

    async fn posts(&self, program: &str, powers: &Asked) -> zbus::Result<(u32, Option<String>)> {
        const LOW: u8 = 0;
        const AS_USUAL: i32 = -1;

        let entries = vde_programs::all();
        let (entry, name) = vde_programs::kept_by(&entries, program);
        let icon = entry.and_then(|entry| entry.icon.clone());
        let list: Vec<&str> = powers.iter().map(|power| power.name()).collect();
        let list = list.join(" \u{b7} ");

        let (summary, body, actions) = match name {
            Some(name) if !program.is_empty() => (
                words::was_not_allowed(name),
                words::not_allowed_until_said(list),
                vec![DEFAULT, common::settings(), ALLOW, common::allow()],
            ),

            _ => (
                words::a_program_was_not_allowed().to_owned(),
                words::not_allowed_as_not_known(list),
                vec![DEFAULT, common::settings()],
            ),
        };
        let hints = HashMap::from([
            ("urgency", Variant::from(LOW)),
            ("suppress-sound", Variant::from(true)),
        ]);

        let notice = (
            "VDE",
            0_u32,
            icon.as_deref().unwrap_or("dialog-warning"),
            summary,
            body,
            actions,
            hints,
            AS_USUAL,
        );

        let reply = self
            .bus
            .call_method(Some(SERVICE), SERVICE_AT, Some(SERVICE), "Notify", &notice)
            .await?;

        posted(&reply)
    }

    fn hears(&self, message: &Message) {
        let header = message.header();
        let from = header.sender().map(|sender| sender.as_str());
        let member = header.member().map_or("", |member| member.as_str());
        let Ok((id, said)) = message.body().deserialize::<(u32, String)>() else {
            return;
        };

        let pressed = self.held.lock().says(from, member, id, &said);

        match pressed {
            Some(Pressed::Allow(program, powers)) => self.keeps(&program, &powers, true),
            Some(Pressed::Look(token)) => opens_the_settings(token),
            None => {}
        }
    }
}

fn opens_the_settings(token: Option<String>) {
    let environment: Vec<_> = token
        .map(|token| ("XDG_ACTIVATION_TOKEN", token))
        .into_iter()
        .collect();
    let opened = vde_programs::own("vde-settings").map(|mut settings| {
        settings.command = format!("{} --page {}", settings.command, Page::Security.id());
        vde_programs::begin(&settings, &environment)
    });

    if let Some(Err(error)) = opened {
        eprintln!("vde-portal: the settings do not open: {error}");
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Power;

    use super::{ALLOW, Asked, Held, Notice, Pressed};
    use crate::notification::DEFAULT;

    const BAR: &str = "/usr/bin/bar";

    #[test]
    fn what_a_program_is_refused_is_gathered_and_told_once() {
        let mut held = Held::default();

        assert!(held.gathers(BAR, Power::Overlay));
        assert!(!held.gathers(BAR, Power::Desktops));
        assert_eq!(
            held.gathered.remove(BAR),
            Some(Asked::from([Power::Desktops, Power::Overlay]))
        );

        held.powers.say(BAR, Power::Overlay, false);

        assert!(!held.gathers(BAR, Power::Overlay));
        assert!(held.gathers(BAR, Power::Lock));
    }

    #[test]
    fn a_program_nobody_knows_is_told_of_once_for_each_power() {
        let mut held = Held::default();

        assert!(held.gathers("", Power::Overlay));

        held.gathered.clear();

        assert!(!held.gathers("", Power::Overlay));
        assert!(held.gathers("", Power::Lock));
    }

    #[test]
    fn a_notice_allows_once_and_only_who_shows_it_is_believed() {
        let mut held = Held::default();
        let powers = Asked::from([Power::Overlay]);

        held.notices.insert(
            7,
            Notice {
                program: BAR.to_owned(),
                powers: powers.clone(),
                service: Some(":1.2".to_owned()),
                token: None,
            },
        );

        let theirs = Some(":1.2");

        for stranger in [Some(":1.66"), None] {
            assert_eq!(held.says(stranger, "ActivationToken", 7, "stolen"), None);
            assert_eq!(held.says(stranger, "ActionInvoked", 7, ALLOW), None);
        }

        assert_eq!(held.says(theirs, "ActionInvoked", 8, ALLOW), None);
        assert_eq!(held.says(theirs, "ActivationToken", 7, "token"), None);
        assert_eq!(
            held.says(theirs, "ActionInvoked", 7, DEFAULT),
            Some(Pressed::Look(Some("token".to_owned())))
        );
        assert_eq!(
            held.says(theirs, "ActionInvoked", 7, ALLOW),
            Some(Pressed::Allow(BAR.to_owned(), powers))
        );
        assert_eq!(held.says(theirs, "ActionInvoked", 7, ALLOW), None);
    }
}
