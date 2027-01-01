use std::{
    env,
    process::{Command, Stdio},
    rc::Rc,
    thread,
};

use vde_password::{FingerForPolkit, Pam};
use vde_status::{Enrolled, Enrolment, Finger, FingerError, Fprint, Scan, Slip, Taken};
use vde_toolkit::{
    Awaited, Desk, Drops, Element, Post, Setting, Tone,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    Message,
    sheet::{Row, Sheet},
    words,
};

#[derive(Clone, Debug)]
pub enum Asked {
    Looked(Box<Found>),
    Add(Finger),
    Taking(u32, Result<Taken, String>),
    Cancel,
    Remove(Finger),
    Removed(Option<String>),
    PolkitTakesAFinger(bool),
    PolkitIsSet(bool),
}

#[derive(Clone, Debug)]
pub struct Found {
    pub reader: Option<Enrolled>,
    pub polkit: FingerForPolkit,
}

struct Taking {
    finger: Finger,
    done: u32,
    of: u32,
    slip: Option<Slip>,
    _enrolment: Option<Enrolment>,
}

#[derive(Default)]
pub struct Fingers {
    door: Option<Fprint>,
    found: Option<Found>,
    taking: Option<Taking>,
    round: u32,
    failed: Option<String>,
    polkit: Awaited,
}

impl Fingers {
    pub fn through(door: Fprint) -> Self {
        Self {
            door: Some(door),
            ..Self::default()
        }
    }

    pub fn look(&self, post: &Post<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };
        let post = post.clone();

        thread::spawn(move || post.send(Message::Fingers(Asked::Looked(Box::new(found(&door))))));
    }

    pub fn leave(&mut self) {
        self.taking = None;
        self.failed = None;
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Looked(found) => {
                self.polkit.end();
                self.found = Some(*found);
            }

            Asked::Add(finger) => self.add(finger, &desk.post()),

            Asked::Cancel => {
                self.taking = None;
                self.look(&desk.post());
            }

            Asked::Taking(round, taken) if round == self.round => {
                self.hear(taken, &desk.post());
            }

            Asked::Taking(..) => {}
            Asked::Remove(finger) => self.remove(finger, &desk.post()),

            Asked::Removed(failed) => {
                self.failed = failed;
                self.look(&desk.post());
            }

            Asked::PolkitTakesAFinger(is_wanted) => {
                self.failed = None;

                if !self.polkit.is_working() {
                    self.polkit.begin(is_wanted, !is_wanted);
                    asks_the_helper(is_wanted, desk.post());
                }
            }

            Asked::PolkitIsSet(is_done) => {
                self.failed = (!is_done).then(|| words::fingers_polkit_not_changed().to_owned());
                self.look(&desk.post());
            }
        }
    }

    fn add(&mut self, finger: Finger, post: &Post<Message>) {
        self.round += 1;
        self.failed = None;

        let (round, post) = (self.round, post.clone());

        let enrolment = self.door.as_ref().map(|door| {
            door.enrols(finger, move |taken| {
                let taken = taken.map_err(|error| told_of(&error));

                post.send(Message::Fingers(Asked::Taking(round, taken)));
            })
        });

        self.taking = Some(Taking {
            finger,
            done: 0,
            of: 0,
            slip: None,
            _enrolment: enrolment,
        });
    }

    fn hear(&mut self, taken: Result<Taken, String>, post: &Post<Message>) {
        let Some(taking) = &mut self.taking else {
            return;
        };

        match taken {
            Ok(Taken::Stage { done, of }) => {
                taking.done = done;
                taking.of = of;
                taking.slip = None;
            }

            Ok(Taken::Slipped(slip)) => taking.slip = Some(slip),

            Ok(Taken::All) => {
                self.taking = None;
                self.look(post);
            }

            Err(why) => {
                self.taking = None;
                self.failed = Some(why);
                self.look(post);
            }
        }
    }

    fn remove(&mut self, finger: Finger, post: &Post<Message>) {
        self.failed = None;

        let Some(door) = self.door.clone() else {
            return;
        };
        let post = post.clone();

        thread::spawn(move || {
            let failed = door.forgets(finger).err().map(|error| told_of(&error));

            post.send(Message::Fingers(Asked::Removed(failed)));
        });
    }
}

pub fn fill(sheet: &mut Sheet, fingers: &Fingers) {
    let Some(Found {
        reader: Some(enrolled),
        polkit,
    }) = &fingers.found
    else {
        return;
    };
    let mut rows: Vec<Row> = enrolled
        .fingers
        .iter()
        .map(|&finger| known(finger))
        .collect();

    match &fingers.taking {
        Some(taking) => rows.push(being_taken(taking, enrolled.scan)),
        None => rows.extend(one_more(&enrolled.fingers)),
    }

    let has_any = !enrolled.fingers.is_empty();

    if has_any {
        let locks_the_keyring = sheet.now(|settings| &mut settings.keyring.locks_with_the_screen);
        let about = if locks_the_keyring {
            words::fingers_open_the_lock_about_with_the_keyring()
        } else {
            words::fingers_open_the_lock_about()
        };

        rows.push(
            sheet.switch(words::fingers_open_the_lock(), about, |settings| {
                &mut settings.rest.finger_opens
            }),
        );
    }

    if has_any || *polkit == FingerForPolkit::OnByVde {
        rows.extend(for_polkit(*polkit, &fingers.polkit));
    }

    sheet.group(words::fingers_group(), rows);

    if let Some(failed) = &fingers.failed {
        sheet.free("", Element::prose(failed.clone(), Tone::Danger));
    }
}

fn known(finger: Finger) -> Row {
    let remove = Setting::Press {
        text: words::fingers_remove().to_owned(),
        means: Some(Message::Fingers(Asked::Remove(finger))),
    };

    row(finger.name(), "", remove)
}

fn one_more(enrolled: &[Finger]) -> Option<Row> {
    let entries: Vec<Entry<Message>> = Finger::ALL
        .into_iter()
        .filter(|finger| !enrolled.contains(finger))
        .map(|finger| Entry {
            means: Message::Fingers(Asked::Add(finger)),
            icon: Icon::Fingerprint,
            text: finger.name().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    (!entries.is_empty()).then(|| {
        row(
            words::fingers_add(),
            "",
            Setting::Drops {
                text: words::fingers_which().to_owned(),
                drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
            },
        )
    })
}

fn being_taken(taking: &Taking, scan: Scan) -> Row {
    let about = match taking.slip {
        Some(Slip::Unread) => words::fingers_not_read(),
        Some(Slip::TooShort) => words::fingers_too_short(),
        Some(Slip::NotCentred) => words::fingers_not_centred(),
        Some(Slip::StillThere) => words::fingers_lift_first(),
        None if scan == Scan::Swipe => words::fingers_swipe_again_and_again(),
        None => words::fingers_touch_again_and_again(),
    };
    let cancel = Setting::Press {
        text: common::cancel().to_owned(),
        means: Some(Message::Fingers(Asked::Cancel)),
    };
    let share = if taking.of == 0 {
        0.0
    } else {
        taking.done as f32 / taking.of as f32
    };
    let name = taking.finger.name();

    let element = Element::column(vec![
        Element::setting(name, about, cancel, None),
        Element::Progress(share),
    ]);

    Row::of(name, about, element)
}

fn for_polkit(polkit: FingerForPolkit, awaited: &Awaited) -> Option<Row> {
    let name = words::fingers_for_questions();
    let switch = |is_on: bool| {
        awaited.switch(is_on, |is_wanted| {
            Message::Fingers(Asked::PolkitTakesAFinger(is_wanted))
        })
    };
    let told = awaited
        .word()
        .unwrap_or_else(|| words::fingers_for_questions_about());

    let (about, control) = match polkit {
        FingerForPolkit::Off => (told, switch(false)),
        FingerForPolkit::OnByVde => (told, switch(true)),
        FingerForPolkit::OnByTheSystem => (
            words::fingers_set_by_the_system(),
            Setting::Told(words::fingers_on().to_owned()),
        ),
        FingerForPolkit::SetByTheAdministrator => (
            words::fingers_set_by_hand(),
            Setting::Told(words::fingers_off().to_owned()),
        ),
        FingerForPolkit::NotOffered => return None,
    };

    Some(row(name, about, control))
}

fn row(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(name, about, Element::setting(name, about, control, None))
}

fn found(door: &Fprint) -> Found {
    let reader = match door.enrolled() {
        Ok(enrolled) => Some(enrolled),
        Err(FingerError::NoReader | FingerError::NoService(_)) => None,

        Err(error) => {
            eprintln!("vde-settings: fingers are not shown: {error}");
            None
        }
    };

    Found {
        reader,
        polkit: Pam::of_the_system().finger_for_polkit(),
    }
}

fn told_of(error: &FingerError) -> String {
    eprintln!("vde-settings: a finger was not kept: {error}");

    error.to_string()
}

fn arguments_of_the_helper(is_wanted: bool) -> [&'static str; 2] {
    ["finger", if is_wanted { "on" } else { "off" }]
}

fn asks_the_helper(is_wanted: bool, post: Post<Message>) {
    const DISMISSED: i32 = 126;

    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        let ended = env::current_exe().and_then(|own| {
            Command::new("pkexec")
                .arg("--disable-internal-agent")
                .arg(own.with_file_name("vde-helper"))
                .args(arguments_of_the_helper(is_wanted))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status()
        });
        let is_done = ended
            .as_ref()
            .is_ok_and(|status| status.success() || status.code() == Some(DISMISSED));

        post.send(Message::Fingers(Asked::PolkitIsSet(is_done)));
    });
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;
    use vde_password::FingerForPolkit;
    use vde_status::{Enrolled, Finger, Scan, Slip, Taken};
    use vde_toolkit::{Desk, Element, Setting};

    use super::{Asked, Fingers, Found, arguments_of_the_helper, fill};
    use crate::{
        Message,
        sheet::{Body, Row, Sheet},
        words,
    };

    fn found(fingers: Option<&[Finger]>, polkit: FingerForPolkit) -> Fingers {
        let mut page = Fingers::default();

        page.take(
            Asked::Looked(Box::new(Found {
                reader: fingers.map(|fingers| Enrolled {
                    fingers: fingers.to_vec(),
                    scan: Scan::Press,
                }),
                polkit,
            })),
            &mut Desk::default(),
        );
        page
    }

    fn rows(page: &Fingers) -> Vec<Row> {
        let mut sheet = Sheet::of(&Settings::default());

        fill(&mut sheet, page);
        sheet
            .groups
            .into_iter()
            .flat_map(|group| match group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => Vec::new(),
            })
            .collect()
    }

    fn names(page: &Fingers) -> Vec<String> {
        rows(page).into_iter().map(|row| row.name).collect()
    }

    fn control_of(page: &Fingers, name: &str) -> Setting<Message> {
        let row = rows(page).into_iter().find(|row| row.name == name).unwrap();

        match row.element {
            Element::Setting { control, .. } => control,
            _ => panic!("{name} is no setting"),
        }
    }

    #[test]
    fn without_a_reader_nothing_of_fingers_is_shown() {
        assert!(rows(&Fingers::default()).is_empty());
        assert!(rows(&found(None, FingerForPolkit::OnByVde)).is_empty());
    }

    #[test]
    fn the_switches_come_once_a_finger_is_there_and_each_finger_can_be_removed() {
        let none = found(Some(&[]), FingerForPolkit::Off);
        let one = found(Some(&[Finger::RightIndex]), FingerForPolkit::Off);

        assert_eq!(names(&none), [words::fingers_add()]);
        assert_eq!(
            names(&one),
            [
                Finger::RightIndex.name(),
                words::fingers_add(),
                words::fingers_open_the_lock(),
                words::fingers_for_questions(),
            ]
        );
        assert!(matches!(
            control_of(&one, Finger::RightIndex.name()),
            Setting::Press {
                means: Some(Message::Fingers(Asked::Remove(Finger::RightIndex))),
                ..
            }
        ));
        assert!(matches!(
            control_of(&one, words::fingers_for_questions()),
            Setting::Switch {
                is_on: false,
                turned: Message::Fingers(Asked::PolkitTakesAFinger(true)),
            }
        ));
    }

    #[test]
    fn what_the_system_or_the_administrator_set_is_told_and_not_switched() {
        for (polkit, said) in [
            (FingerForPolkit::OnByTheSystem, words::fingers_on()),
            (FingerForPolkit::SetByTheAdministrator, words::fingers_off()),
        ] {
            let page = found(Some(&[Finger::LeftThumb]), polkit);

            assert!(matches!(
                control_of(&page, words::fingers_for_questions()),
                Setting::Told(told) if told == said
            ));
        }

        let page = found(Some(&[Finger::LeftThumb]), FingerForPolkit::NotOffered);

        assert!(!names(&page).contains(&words::fingers_for_questions().to_owned()));
    }

    #[test]
    fn a_finger_being_taken_in_shows_how_far_it_is_and_can_be_left() {
        let mut page = found(Some(&[]), FingerForPolkit::NotOffered);
        let mut desk = Desk::default();

        page.take(Asked::Add(Finger::LeftIndex), &mut desk);
        page.take(
            Asked::Taking(1, Ok(Taken::Stage { done: 2, of: 5 })),
            &mut desk,
        );
        page.take(
            Asked::Taking(1, Ok(Taken::Slipped(Slip::NotCentred))),
            &mut desk,
        );

        let row = rows(&page).remove(0);

        assert_eq!(row.name, Finger::LeftIndex.name());
        assert_eq!(row.about, words::fingers_not_centred());
        assert!(matches!(
            &row.element,
            Element::Several(_, parts)
                if matches!(parts.last(), Some(Element::Progress(share)) if (share - 0.4).abs() < 0.001)
        ));

        page.take(Asked::Cancel, &mut desk);
        page.take(Asked::Taking(1, Err("late".to_owned())), &mut desk);

        assert_eq!(names(&page), [words::fingers_add()]);
    }

    #[test]
    fn why_a_finger_was_not_taken_in_is_said_and_what_comes_of_an_earlier_try_is_not() {
        let mut page = found(Some(&[]), FingerForPolkit::NotOffered);
        let mut desk = Desk::default();

        page.take(Asked::Add(Finger::LeftIndex), &mut desk);
        page.take(Asked::Cancel, &mut desk);
        page.take(Asked::Add(Finger::LeftRing), &mut desk);
        page.take(Asked::Taking(1, Err("earlier".to_owned())), &mut desk);

        assert!(page.failed.is_none());

        page.take(Asked::Taking(2, Err("known already".to_owned())), &mut desk);

        assert_eq!(page.failed.as_deref(), Some("known already"));
        assert!(page.taking.is_none());
    }

    #[test]
    fn the_helper_is_asked_with_on_or_off_and_nothing_else() {
        assert_eq!(arguments_of_the_helper(true), ["finger", "on"]);
        assert_eq!(arguments_of_the_helper(false), ["finger", "off"]);
    }
}
