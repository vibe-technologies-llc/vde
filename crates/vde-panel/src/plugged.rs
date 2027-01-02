use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use vde_status::{Drive, Drives, Make, OfADrive, Tidings, Use};
use vde_toolkit::{
    Element, Heed, Leaf, Post, Quick, Row, RowEnd, Sign, Small, Title, Tone, widgets::Icon,
};
use vde_words::{common, sized};

use crate::{Message, words};

pub const NAME: &str = "plugged";

#[derive(Clone, Debug)]
pub enum Asked {
    Told(OfADrive),
    Seen(HashMap<PathBuf, Seen>),
    Open(Drive),
    TakeOut(Drive),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    room: Use,
    is_written_to: bool,
}

#[derive(Debug, Default)]
pub struct Plugged {
    here: Vec<Drive>,
    leaving: Vec<Drive>,
    let_go: Vec<Drive>,
    seen: HashMap<PathBuf, Seen>,
    trouble: Option<String>,
    looks: Option<Arc<AtomicBool>>,
    drives: Option<Drives>,
}

impl Plugged {
    pub fn watch(&mut self, post: &Post<Message>) {
        let post = post.clone();

        self.drives = Some(Drives::watched(move |told| {
            post.send(Message::Plugged(Asked::Told(told)))
        }));
    }

    pub fn is_there(&self) -> bool {
        !self.here.is_empty() || !self.leaving.is_empty() || !self.let_go.is_empty()
    }

    pub fn turned(&mut self, is_open: bool, post: &Post<Message>) {
        self.stop_looking();
        self.trouble = None;

        if is_open {
            self.look(post);
        } else {
            self.let_go.clear();
        }
    }

    pub fn take(&mut self, asked: Asked, is_open: bool, post: &Post<Message>) {
        match asked {
            Asked::Told(OfADrive::All(all)) => {
                self.here = all.into_iter().filter(Drive::is_plugged_in).collect();
                self.let_go
                    .retain(|gone| !self.here.iter().any(|drive| comes_back(gone, drive)));

                if is_open {
                    self.look(post);
                }
            }

            Asked::Told(OfADrive::LetGo(drive)) => {
                self.leaving.retain(|leaving| !leaving.is_one_with(&drive));

                if is_open {
                    self.let_go.push(drive);
                } else {
                    tell_it_can_be_taken_out(&drive);
                }
            }

            Asked::Told(OfADrive::Stays(drive, fault)) => {
                self.leaving.retain(|leaving| !leaving.is_one_with(&drive));

                if is_open {
                    self.trouble = fault.map(|fault| fault.to_string());
                } else if let Some(fault) = fault {
                    tell_it_stays(&drive, fault.to_string());
                }
            }

            Asked::Told(OfADrive::Lost) => {
                self.here.clear();
                self.leaving.clear();
            }

            Asked::Told(OfADrive::Opened(_) | OfADrive::Failed(_)) | Asked::Open(_) => {}
            Asked::Seen(seen) => self.seen = seen,

            Asked::TakeOut(drive) => {
                self.trouble = None;

                if let Some(drives) = &self.drives {
                    drives.take_out(drive.clone());
                    self.leaving.push(drive);
                }
            }
        }
    }

    pub fn sign(&self) -> Option<Small<Message>> {
        let first = self
            .leaving
            .first()
            .or_else(|| self.here.first())
            .or_else(|| self.let_go.first())?;

        let is_leaving = !self.leaving.is_empty();
        let told = if is_leaving {
            words::still_being_written(first.called())
        } else {
            words::plugged_in().to_owned()
        };

        Some(Small {
            key: NAME.to_owned(),
            sign: Sign {
                tone: if is_leaving {
                    Tone::Warning
                } else {
                    Tone::Faint
                },
                ..Sign::of(Icon::Usb)
            },
            told,
            leaf: Some(NAME),
            order: None,
        })
    }

    pub fn first_called(&self) -> Option<String> {
        self.here
            .first()
            .or_else(|| self.leaving.first())
            .or_else(|| self.let_go.first())
            .map(|drive| drive.called().to_owned())
    }

    pub fn is_letting_go(&self) -> bool {
        !self.leaving.is_empty()
    }

    pub fn leaf(&self) -> Leaf<Message> {
        const WIDE: f32 = 372.0;
        const TALLEST: f32 = 560.0;
        const TALLEST_LIST: f32 = 440.0;
        const AROUND: f32 = 10.0;

        let title = Quick::Title(Title {
            name: words::plugged_in().to_owned(),
            back: None,
            turned: None,
            working: None,
        });
        let trouble = self.trouble.as_ref().map(|why| {
            Quick::Heed(Heed {
                icon: Icon::Info,
                text: why.clone(),
                press: None,
            })
            .into()
        });

        let gone = self.let_go.iter().map(|drive| {
            Quick::Row(Row {
                about: words::can_be_taken_out().to_owned(),
                end: RowEnd::Icon(Icon::Check),
                ..Row::of(sign_of(drive), drive.called())
            })
            .into()
        });
        let here = self
            .here
            .iter()
            .enumerate()
            .filter(|(_, drive)| !self.let_go.iter().any(|gone| gone.is_one_with(drive)))
            .map(|(place, drive)| {
                let is_first_of_its_whole = !self.here[..place]
                    .iter()
                    .any(|other| other.is_one_with(drive));

                self.row_of(drive, is_first_of_its_whole)
            });

        let rows = Element::stacked(gone.chain(here).collect());
        let parts = std::iter::once(title.into())
            .chain(trouble)
            .chain([Element::no_taller_than(TALLEST_LIST, NAME, rows)])
            .collect();

        Leaf {
            view: Element::stacked(vec![Element::around(AROUND, AROUND, Element::close(parts))]),
            wide: WIDE,
            tallest: TALLEST,
        }
    }

    fn row_of(&self, drive: &Drive, is_first_of_its_whole: bool) -> Element<Message> {
        let is_leaving = self
            .leaving
            .iter()
            .any(|leaving| leaving.is_one_with(drive));
        let seen = self.seen.get(&drive.device).copied().unwrap_or_default();

        let (about, about_tone) = if is_leaving {
            (words::do_not_pull_it_out().to_owned(), Tone::Warning)
        } else if seen.is_written_to {
            (words::being_written_to().to_owned(), Tone::Warning)
        } else if drive.is_locked {
            (words::locked_drive().to_owned(), Tone::Faint)
        } else if seen.room.whole > 0 {
            let (free, whole) = (sized(seen.room.free), sized(seen.room.whole));

            (words::free_of(free, whole), Tone::Faint)
        } else if drive.is_named() {
            (sized(drive.size), Tone::Faint)
        } else {
            (String::new(), Tone::Faint)
        };
        let end = if is_leaving {
            RowEnd::Working
        } else if is_first_of_its_whole {
            RowEnd::Press(
                words::take_out().to_owned(),
                Message::Plugged(Asked::TakeOut(drive.clone())),
            )
        } else {
            RowEnd::Nothing
        };

        Quick::Row(Row {
            about,
            about_tone,
            end,
            means: (!is_leaving).then(|| Message::Plugged(Asked::Open(drive.clone()))),
            ..Row::of(sign_of(drive), drive.called())
        })
        .into()
    }

    fn look(&mut self, post: &Post<Message>) {
        const EVERY: Duration = Duration::from_millis(700);

        self.stop_looking();

        if self.here.is_empty() {
            return;
        }

        let (here, post) = (self.here.clone(), post.clone());
        let goes_on = Arc::new(AtomicBool::new(true));

        self.looks = Some(Arc::clone(&goes_on));
        thread::spawn(move || {
            let mut before: HashMap<PathBuf, Use> = HashMap::new();
            let mut told = HashMap::new();

            while goes_on.load(Ordering::Relaxed) {
                let now = here.iter().map(|drive| (&drive.device, drive.in_use()));
                let seen: HashMap<PathBuf, Seen> = now
                    .map(|(device, room)| (device.clone(), seen_since(&before, device, room)))
                    .collect();

                before = seen
                    .iter()
                    .map(|(device, seen)| (device.clone(), seen.room))
                    .collect();

                if seen != told && !post.send(Message::Plugged(Asked::Seen(seen.clone()))) {
                    return;
                }

                told = seen;
                thread::sleep(EVERY);
            }
        });
    }

    fn stop_looking(&mut self) {
        if let Some(looks) = self.looks.take() {
            looks.store(false, Ordering::Relaxed);
        }
    }
}

impl Drop for Plugged {
    fn drop(&mut self) {
        self.stop_looking();
    }
}

fn seen_since(before: &HashMap<PathBuf, Use>, device: &Path, room: Use) -> Seen {
    Seen {
        room,
        is_written_to: before
            .get(device)
            .is_some_and(|before| room.was_written_to_since(before)),
    }
}

fn comes_back(gone: &Drive, drive: &Drive) -> bool {
    drive.at.is_some() && gone.is_one_with(drive)
}

const fn sign_of(drive: &Drive) -> Icon {
    match (drive.is_locked, drive.make) {
        (true, _) => Icon::Lock,
        (false, Make::BuiltIn | Make::Disc) => Icon::Drive,
        (false, Make::Stick) => Icon::Usb,
    }
}

fn tell_it_can_be_taken_out(drive: &Drive) {
    tell(words::drive_can_be_taken_out(drive.called()), String::new());
}

fn tell_it_stays(drive: &Drive, why: String) {
    tell(words::drive_stays(drive.called()), why);
}

fn tell(title: String, body: String) {
    const ENTRY: &str = "vde-files";

    if cfg!(test) {
        return;
    }

    let tidings = Tidings {
        program: common::files().to_owned(),
        icon: "drive-removable-media".to_owned(),
        title,
        body,
        ..Tidings::default()
    };

    tidings.told(ENTRY, |_| {});
}

#[cfg(test)]
mod tests {
    use vde_status::{Drive, DriveFault, OfADrive};
    use vde_toolkit::Desk;

    use super::{Asked, Plugged};
    use crate::Message;

    fn told(plugged: &mut Plugged, told: OfADrive, is_open: bool) {
        let post = Desk::<Message>::default().post();

        plugged.take(Asked::Told(told), is_open, &post);
    }

    #[test]
    fn the_icon_is_there_only_while_something_is_plugged_in() {
        let mut plugged = Plugged::default();
        let stick = Drive::stick("/dev/sdz1", 8);

        assert!(plugged.sign().is_none());

        told(&mut plugged, OfADrive::All(vec![stick]), false);

        assert!(plugged.is_there() && plugged.sign().is_some());

        told(&mut plugged, OfADrive::All(Vec::new()), false);

        assert!(!plugged.is_there() && plugged.sign().is_none());
    }

    #[test]
    fn a_stick_that_was_let_go_is_said_to_be_so_for_as_long_as_one_looks() {
        let mut plugged = Plugged::default();
        let stick = Drive::stick("/dev/sdz1", 8);
        let post = Desk::<Message>::default().post();

        told(&mut plugged, OfADrive::All(vec![stick.clone()]), true);
        plugged.leaving.push(stick.clone());
        told(&mut plugged, OfADrive::All(Vec::new()), true);

        assert!(plugged.is_letting_go() && plugged.sign().is_some());

        told(&mut plugged, OfADrive::LetGo(stick), true);

        assert!(!plugged.is_letting_go());
        assert!(plugged.sign().is_some());

        plugged.turned(false, &post);

        assert!(plugged.sign().is_none());
    }

    #[test]
    fn a_stick_that_is_still_in_use_stays_and_says_why() {
        let mut plugged = Plugged::default();
        let stick = Drive::stick("/dev/sdz1", 8);

        told(&mut plugged, OfADrive::All(vec![stick.clone()]), true);
        plugged.leaving.push(stick.clone());
        told(
            &mut plugged,
            OfADrive::Stays(stick, Some(DriveFault::Busy)),
            true,
        );

        assert!(!plugged.is_letting_go());
        assert_eq!(
            plugged.trouble.as_deref(),
            Some("The drive is still in use")
        );
    }
}
