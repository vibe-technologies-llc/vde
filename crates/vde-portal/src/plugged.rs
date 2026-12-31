use std::{collections::HashMap, path::Path, sync::Arc};

use parking_lot::Mutex;
use vde_status::{Drive, Drives, OfADrive};
use vde_words::{common, sized};
use zbus::{Connection, Message, Variant, block_on};

use crate::{
    error::Result,
    notification::{DEFAULT, SERVICE, SERVICE_AT, listens_to_notices, posted},
    words,
};

#[derive(Debug)]
struct Notice {
    drive: Drive,
    service: Option<String>,
    token: Option<String>,
}

#[derive(Debug, Default)]
struct Held {
    known: Option<Vec<Drive>>,
    notices: HashMap<u32, Notice>,
}

struct Plugged {
    held: Mutex<Held>,
    bus: Connection,
}

pub fn told_on(bus: &Connection) -> Result<()> {
    let plugged = Arc::new(Plugged {
        held: Mutex::default(),
        bus: bus.clone(),
    });
    let hearing = Arc::clone(&plugged);

    listens_to_notices(bus, move |message| hearing.hears(message))?;
    Drives::watched(move |told| {
        plugged.sees(told);
        true
    });
    Ok(())
}

impl Held {
    fn become_known(&mut self, now: Vec<Drive>) -> (Vec<Drive>, Vec<u32>) {
        let comers = self
            .known
            .as_deref()
            .map(|before| Drive::plugged_in_since(before, &now))
            .unwrap_or_default();
        let gone: Vec<u32> = self
            .notices
            .iter()
            .filter(|(_, notice)| !now.iter().any(|drive| drive.is_one_with(&notice.drive)))
            .map(|(id, _)| *id)
            .collect();

        for id in &gone {
            self.notices.remove(id);
        }

        self.known = Some(now);
        (comers, gone)
    }

    fn says(&mut self, from: Option<&str>, member: &str, id: u32, said: &str) -> Option<Notice> {
        let notice = self
            .notices
            .get_mut(&id)
            .filter(|notice| notice.service.as_deref() == from)?;

        match (member, said) {
            ("ActivationToken", _) => {
                notice.token = Some(said.to_owned());
                None
            }

            ("ActionInvoked", DEFAULT) => self.notices.remove(&id),
            _ => None,
        }
    }
}

impl Plugged {
    fn sees(&self, told: OfADrive) {
        let now = match told {
            OfADrive::All(now) => now,

            OfADrive::Lost => {
                self.held.lock().known = None;
                return;
            }

            OfADrive::Opened(_)
            | OfADrive::LetGo(_)
            | OfADrive::Stays(..)
            | OfADrive::Failed(_) => return,
        };
        let (comers, gone) = self.held.lock().become_known(now);

        for id in gone {
            if let Err(error) = block_on(self.withdraws(id)) {
                eprintln!("vde-portal: the notice of a drive that is gone stays: {error}");
            }
        }

        for drive in comers {
            match block_on(self.posts(&drive)) {
                Ok((id, service)) => {
                    self.held.lock().notices.insert(
                        id,
                        Notice {
                            drive,
                            service,
                            token: None,
                        },
                    );
                }

                Err(error) => eprintln!("vde-portal: nobody was told of a drive: {error}"),
            }
        }
    }

    async fn posts(&self, drive: &Drive) -> zbus::Result<(u32, Option<String>)> {
        const AS_USUAL: i32 = -1;

        let body = words::was_plugged_in(sized(drive.size));
        let hints = HashMap::from([
            ("transient", Variant::from(true)),
            ("sound-name", Variant::from("device-added")),
        ]);
        let actions = [DEFAULT, common::open()];

        let notice = (
            common::files(),
            0_u32,
            "drive-removable-media",
            drive.called(),
            body,
            actions.as_slice(),
            hints,
            AS_USUAL,
        );

        let reply = self
            .bus
            .call_method(Some(SERVICE), SERVICE_AT, Some(SERVICE), "Notify", &notice)
            .await?;

        posted(&reply)
    }

    async fn withdraws(&self, id: u32) -> zbus::Result<()> {
        self.bus
            .call_method(
                Some(SERVICE),
                SERVICE_AT,
                Some(SERVICE),
                "CloseNotification",
                &id,
            )
            .await
            .map(drop)
    }

    fn hears(&self, message: &Message) {
        let header = message.header();
        let from = header.sender().map(|sender| sender.as_str());
        let member = header.member().map_or("", |member| member.as_str());
        let Ok((id, said)) = message.body().deserialize::<(u32, String)>() else {
            return;
        };

        let pressed = self.held.lock().says(from, member, id, &said);

        if let Some(Notice { drive, token, .. }) = pressed {
            opens(&drive.device, token);
        }
    }
}

fn opens(device: &Path, token: Option<String>) {
    let environment: Vec<_> = token
        .map(|token| ("XDG_ACTIVATION_TOKEN", token))
        .into_iter()
        .collect();

    if let Err(error) = vde_programs::open_the_drive(device, &environment) {
        eprintln!("vde-portal: a drive is not opened: {error}");
    }
}

#[cfg(test)]
mod tests {
    use vde_status::Drive;

    use super::{Held, Notice};
    use crate::notification::DEFAULT;

    #[test]
    fn a_stick_is_told_of_as_it_comes_and_its_notice_goes_with_it() {
        let mut held = Held::default();
        let (here, new) = (Drive::stick("/dev/sdb1", 8), Drive::stick("/dev/sdc1", 16));

        assert_eq!(held.become_known(vec![here.clone()]), (vec![], vec![]));
        assert_eq!(
            held.become_known(vec![here.clone(), new.clone()]),
            (vec![new.clone()], vec![])
        );

        held.notices.insert(
            7,
            Notice {
                drive: new,
                service: None,
                token: None,
            },
        );

        assert!(held.says(None, "ActivationToken", 7, "token").is_none());
        assert_eq!(held.become_known(vec![here]), (vec![], vec![7]));
        assert!(held.says(None, "ActionInvoked", 7, DEFAULT).is_none());
    }

    #[test]
    fn a_press_opens_the_drive_once_and_only_when_who_shows_the_notice_says_it() {
        let mut held = Held::default();

        held.notices.insert(
            7,
            Notice {
                drive: Drive::stick("/dev/sdb1", 8),
                service: Some(":1.2".to_owned()),
                token: None,
            },
        );

        let theirs = Some(":1.2");

        for stranger in [Some(":1.66"), None] {
            assert!(held.says(stranger, "ActionInvoked", 7, DEFAULT).is_none());
        }

        assert!(held.says(theirs, "ActivationToken", 7, "token").is_none());
        assert!(held.says(theirs, "ActionInvoked", 8, DEFAULT).is_none());

        let pressed = held.says(theirs, "ActionInvoked", 7, DEFAULT).unwrap();

        assert_eq!(pressed.token.as_deref(), Some("token"));
        assert_eq!(pressed.drive.device.to_str(), Some("/dev/sdb1"));
        assert!(held.says(theirs, "ActionInvoked", 7, DEFAULT).is_none());
    }
}
