use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use vde_core::Secret;
use vde_status::{Drive, Drives, Make, OfADrive};
use vde_toolkit::{Desk, widgets::Icon};
use vde_work::Space;

use crate::{
    files::{Files, Message},
    seen::{Seen, Step},
    view, words,
};

pub const THIS_COMPUTER: &str = "/";

#[derive(Clone, Debug)]
pub enum Plug {
    Told(OfADrive),
    Filled(HashMap<PathBuf, Space>),
    Open(Drive),
    LetGo(Drive),
    Rename(Drive, String),
    Typed(Secret),
    Unlock,
}

#[derive(Debug, Default)]
pub struct Plugged {
    pub drives: Vec<Drive>,
    pub locked: Option<Drive>,
    pub secret: Secret,
    pub spaces: HashMap<PathBuf, Space>,
    pub wanted: Option<PathBuf>,
    measured: Option<Instant>,
    asks: Option<Drives>,
}

impl Plugged {
    pub fn watched(wanted: Option<PathBuf>, desk: &Desk<Message>) -> Self {
        let post = desk.post();

        Self {
            asks: Some(Drives::watched(move |told| {
                post.send(Message::Plug(Plug::Told(told)))
            })),
            wanted,
            ..Self::default()
        }
    }

    pub fn measure(&mut self, desk: &Desk<Message>) {
        self.measure_with_extra(Vec::new(), desk);
    }

    pub fn measure_with_extra(&mut self, extra: Vec<PathBuf>, desk: &Desk<Message>) {
        const EVERY: Duration = Duration::from_secs(3);

        if extra.is_empty() && self.measured.is_some_and(|last| last.elapsed() < EVERY) {
            return;
        }

        let post = desk.post();
        let places: Vec<PathBuf> = self
            .drives
            .iter()
            .filter_map(|drive| drive.at.clone())
            .chain([PathBuf::from(THIS_COMPUTER)])
            .chain(extra)
            .collect();

        self.measured = Some(Instant::now());
        thread::spawn(move || {
            let spaces = places
                .into_iter()
                .filter_map(|at| Space::at(&at).map(|space| (at, space)))
                .collect();

            post.send(Message::Plug(Plug::Filled(spaces)))
        });
    }

    pub fn close_the_lock(&mut self) {
        self.locked = None;
        self.secret.clear();
    }
}

impl Files {
    pub fn plug(&mut self, plug: Plug, desk: &mut Desk<Message>) {
        match plug {
            Plug::Told(OfADrive::All(drives)) => {
                let wanted =
                    self.plugged.wanted.take().and_then(|device| {
                        drives.iter().find(|drive| drive.device == device).cloned()
                    });

                self.plugged.drives = drives;
                self.plugged.measured = None;
                self.plugged.measure(desk);
                self.look_at_the_drive_again(desk);
                self.read_the_bin_again(desk);

                if let Some(drive) = wanted {
                    self.plug(Plug::Open(drive), desk);
                }
            }

            Plug::Told(OfADrive::Lost) => self.plugged.drives.clear(),
            Plug::Filled(spaces) => self.plugged.spaces = spaces,
            Plug::Told(OfADrive::Opened(path)) => self.go(path, desk),
            Plug::Told(OfADrive::Stays(_, None)) => {}

            Plug::Told(OfADrive::Failed(fault) | OfADrive::Stays(_, Some(fault))) => {
                desk.say(fault.to_string());
            }

            Plug::Told(OfADrive::LetGo(drive)) => {
                let name = drive.called();

                desk.say(if drive.make == Make::BuiltIn {
                    words::drive_let_go(name)
                } else {
                    words::drive_can_take_out(name)
                });
            }

            Plug::Open(drive) if drive.is_locked => {
                self.plugged.secret.clear();
                self.plugged.locked = Some(drive);
                desk.raise(view::UNLOCKING);
            }

            Plug::Open(drive) => {
                if let Some(asks) = &self.plugged.asks {
                    asks.open(drive);
                }
            }

            Plug::LetGo(drive) => {
                if let Some(at) = &drive.at {
                    self.leave_what_is_below(at, desk);
                }

                if let Some(asks) = &self.plugged.asks {
                    asks.let_go(drive);
                }
            }

            Plug::Rename(drive, label) => {
                if let Some(asks) = &self.plugged.asks {
                    asks.rename(drive, label);
                }
            }

            Plug::Typed(secret) => self.plugged.secret = secret,

            Plug::Unlock => {
                let secret = std::mem::take(&mut self.plugged.secret);

                if let (Some(drive), Some(asks)) = (self.plugged.locked.take(), &self.plugged.asks)
                {
                    asks.unlock(drive, secret);
                }

                desk.leave_the_leaf();
            }
        }
    }

    pub fn leave_what_is_below(&mut self, at: &Path, desk: &Desk<Message>) {
        let home = env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let tabs: Vec<_> = self
            .seen
            .iter()
            .filter(|(_, seen)| seen.path().starts_with(at))
            .map(|(tab, _)| *tab)
            .collect();

        for tab in tabs {
            self.seen.insert(tab, Seen::at(home.clone()));
            self.step(tab, Step::Again, desk);
        }

        self.watch_what_is_shown();
    }
}

pub const fn sign_of(drive: &Drive) -> Icon {
    match (drive.is_locked, drive.make) {
        (true, _) => Icon::Lock,
        (false, Make::BuiltIn | Make::Disc) => Icon::Drive,
        (false, Make::Stick) => Icon::Usb,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vde_core::Secret;
    use vde_toolkit::{App, Desk};

    use super::Plug;
    use crate::{
        doing::Deed,
        files::{Files, Message},
        view,
    };

    #[test]
    fn debug_of_drive_state_and_message_says_nothing_of_the_password() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();
        let message = Plug::Typed(Secret::of("hunter2"));

        files.update(Message::Plug(message.clone()), &mut desk);

        for shown in [format!("{message:?}"), format!("{:?}", files.plugged)] {
            assert!(!shown.contains("hunter2"));
            assert!(!shown.contains('7'));
        }
    }

    #[test]
    fn a_drive_password_is_cleared_on_unlock_cancel_and_closing_the_leaf() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.update(Message::Plug(Plug::Typed(Secret::of("unlock"))), &mut desk);
        files.update(Message::Plug(Plug::Unlock), &mut desk);

        assert!(files.plugged.secret.is_empty());

        files.update(Message::Plug(Plug::Typed(Secret::of("cancel"))), &mut desk);
        files.update(Message::Do(Deed::NotNow), &mut desk);

        assert!(files.plugged.secret.is_empty());

        files.update(Message::Plug(Plug::Typed(Secret::of("closed"))), &mut desk);
        files.leaf_turned(view::UNLOCKING, false, &mut desk);

        assert!(files.plugged.secret.is_empty());
    }
}
