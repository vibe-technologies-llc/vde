use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    rc::Rc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use jiff::{Timestamp, tz::TimeZone};
use vde_core::Secret;
use vde_dates::Dates;
use vde_password::{
    KeyForPolkit, MOST_KEYS, Pam, People, Person, SecurityKey, SecurityKeys, Ways, hex,
};
use vde_status::{Enrolling, KeyFault, Keyholes, KeysEnrolment, Proves};
use vde_toolkit::{
    Awaited, Desk, Element, Post, Room, SecretTyping, Setting, Tone,
    in_a_card::{self, CardRow},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    Message,
    pages::{
        fingers::Uses,
        key_care,
        without_a_password::{asks_the_helper, logs_in_by_vde, ways_of},
    },
    sheet::{Row, Sheet},
    words,
};

const ALLOWED: &str = "allowed";

#[derive(Clone, Debug)]
pub enum Asked {
    Looked(Box<Found>),
    Add,
    Allowed(u32, bool),
    Told(u32, Enrolling),
    TypePin(Secret),
    EnterPin,
    Kept(u32, bool),
    Cancel,
    Remove(Vec<u8>),
    Removed(bool),
    SignsIn(bool),
    AnswersPolkit(bool),
    IsSet(bool),
}

#[derive(Clone, Debug)]
pub struct Found {
    pub person: Person,
    pub keys: Vec<SecurityKey>,
    pub ways: Ways,
    pub may_sign_in: bool,
    pub polkit: KeyForPolkit,
}

#[derive(Clone, Debug)]
pub struct Errand {
    program: PathBuf,
    before: Vec<String>,
}

struct Helper {
    told: ChildStdin,
    child: Child,
}

#[derive(Clone, Debug)]
enum Stage {
    AwaitsThePassword,
    Enrolling(Enrolling),
    IsKept,
}

struct Adding {
    stage: Stage,
    helper: Option<Helper>,
    enrolment: Option<KeysEnrolment>,
    pin: Secret,
}

#[derive(Clone)]
struct Door {
    keyholes: Keyholes,
    keys: SecurityKeys,
    errand: Errand,
}

#[derive(Default)]
pub struct Keys {
    door: Option<Door>,
    found: Option<Found>,
    adding: Option<Adding>,
    round: u32,
    failed: Option<&'static str>,
    signing_in: Awaited,
    polkit: Awaited,
}

impl Found {
    fn has_one_that_asks_who(&self) -> bool {
        self.keys.iter().any(|key| key.asks_who)
    }
}

impl Errand {
    fn of_the_helper() -> Self {
        let helper = env::current_exe().map_or_else(
            |_| PathBuf::from("/usr/lib/vde/vde-helper"),
            |own| own.with_file_name("vde-helper"),
        );

        Self {
            program: PathBuf::from("pkexec"),
            before: vec![
                "--disable-internal-agent".to_owned(),
                helper.to_string_lossy().into_owned(),
                "security-key".to_owned(),
            ],
        }
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(&self.program);

        command.args(&self.before).args(arguments);
        command
    }
}

impl Drop for Adding {
    fn drop(&mut self) {
        if let Some(Helper { told, mut child }) = self.helper.take() {
            drop(told);

            thread::spawn(move || child.wait());
        }
    }
}

impl Keys {
    pub fn of_the_machine() -> Self {
        Self::through(
            Keyholes::of_the_machine(),
            SecurityKeys::of_the_system(),
            Errand::of_the_helper(),
        )
    }

    fn through(keyholes: Keyholes, keys: SecurityKeys, errand: Errand) -> Self {
        Self {
            door: Some(Door {
                keyholes,
                keys,
                errand,
            }),
            ..Self::default()
        }
    }

    pub fn look(&self, post: &Post<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };
        let post = post.clone();

        thread::spawn(move || {
            let found = People::who_runs_this().and_then(|person| {
                let keys = door.keys.of(&person)?;

                Ok(Found {
                    ways: ways_of(&person),
                    person,
                    keys,
                    may_sign_in: logs_in_by_vde(),
                    polkit: Pam::of_the_system().key_for_polkit(),
                })
            });

            match found {
                Ok(found) => post.send(Message::SecurityKeys(Asked::Looked(Box::new(found)))),

                Err(error) => {
                    eprintln!("vde-settings: security keys are not shown: {error}");
                    true
                }
            };
        });
    }

    #[cfg(test)]
    pub fn with_a_stand_in(keyholes: Keyholes) -> Self {
        let errand = Errand {
            program: PathBuf::from("/bin/sh"),
            before: ["-c", "echo allowed; read -r line", "helper"]
                .map(str::to_owned)
                .into(),
        };

        Self::through(
            keyholes,
            SecurityKeys::kept_in(PathBuf::from("/nowhere"), 0),
            errand,
        )
    }

    pub fn leave(&mut self) {
        self.adding = None;
        self.failed = None;
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Looked(found) => {
                self.signing_in.end();
                self.polkit.end();
                self.found = Some(*found);
            }

            Asked::Add => self.add(&desk.post()),

            Asked::Allowed(round, is_allowed) if round == self.round => {
                if is_allowed {
                    self.enrol(&desk.post());
                } else {
                    self.hear_why_not(desk.post());
                }
            }

            Asked::Told(round, told) if round == self.round => self.hear(told, &desk.post()),

            Asked::TypePin(pin) => {
                if let Some(adding) = &mut self.adding {
                    adding.pin = pin;
                }
            }

            Asked::EnterPin => self.enter_the_pin(),

            Asked::Kept(round, is_kept) if round == self.round => {
                self.adding = None;
                self.failed = (!is_kept).then(words::keys_not_kept);
                self.look(&desk.post());
            }

            Asked::Allowed(..) | Asked::Told(..) | Asked::Kept(..) => {}

            Asked::Cancel => {
                self.adding = None;
                self.look(&desk.post());
            }

            Asked::Remove(credential) => self.remove(&credential, &desk.post()),

            Asked::Removed(is_removed) => {
                self.failed = (!is_removed).then(words::keys_not_removed);
                self.look(&desk.post());
            }

            Asked::SignsIn(is_wanted) => {
                self.failed = None;

                if !self.signing_in.is_working() {
                    self.signing_in.begin(is_wanted, !is_wanted);
                    asks_the_helper(&["sign-in", "security-key"], is_wanted, is_set, desk.post());
                }
            }

            Asked::AnswersPolkit(is_wanted) => {
                self.failed = None;

                if !self.polkit.is_working() {
                    self.polkit.begin(is_wanted, !is_wanted);
                    asks_the_helper(&["polkit-key"], is_wanted, is_set, desk.post());
                }
            }

            Asked::IsSet(is_done) => {
                self.failed = (!is_done).then(words::fingers_polkit_not_changed);
                self.look(&desk.post());
            }
        }
    }

    pub fn credentials(&self) -> Vec<Vec<u8>> {
        self.found
            .iter()
            .flat_map(|found| &found.keys)
            .map(|key| key.credential.clone())
            .collect()
    }

    fn add(&mut self, post: &Post<Message>) {
        let Some(door) = &self.door else {
            return;
        };

        if self.adding.is_some() {
            return;
        }

        self.round += 1;
        self.failed = None;

        let spawned = door
            .errand
            .command(&["add"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .inspect_err(|error| eprintln!("vde-settings: no key can be added: {error}"))
            .ok()
            .and_then(|mut child| Some((child.stdin.take()?, child.stdout.take()?, child)));
        let Some((told, says, child)) = spawned else {
            self.failed = Some(words::keys_not_kept());
            return;
        };
        let (round, post) = (self.round, post.clone());

        thread::spawn(move || {
            let mut line = String::new();

            let is_allowed = BufReader::new(says).read_line(&mut line).is_ok()
                && line.strip_suffix('\n') == Some(ALLOWED);

            post.send(Message::SecurityKeys(Asked::Allowed(round, is_allowed)));
        });

        self.adding = Some(Adding {
            stage: Stage::AwaitsThePassword,
            helper: Some(Helper { told, child }),
            enrolment: None,
            pin: Secret::default(),
        });
    }

    fn hear_why_not(&mut self, post: Post<Message>) {
        let Some(helper) = self.adding.as_mut().and_then(|adding| adding.helper.take()) else {
            return;
        };
        let round = self.round;

        thread::spawn(move || {
            const DISMISSED: i32 = 126;

            let Helper { told, mut child } = helper;

            drop(told);

            let is_dismissed = child
                .wait()
                .is_ok_and(|status| status.code() == Some(DISMISSED));

            post.send(Message::SecurityKeys(Asked::Kept(round, is_dismissed)));
        });
    }

    fn enrol(&mut self, post: &Post<Message>) {
        let (Some(door), Some(found), Some(adding)) = (&self.door, &self.found, &mut self.adding)
        else {
            return;
        };
        let (round, post) = (self.round, post.clone());

        adding.enrolment = door.keyholes.enrols(
            found.person.called.clone(),
            found.keys.clone(),
            move |told| {
                post.send(Message::SecurityKeys(Asked::Told(round, told)));
            },
        );

        if adding.enrolment.is_some() {
            adding.stage = Stage::Enrolling(Enrolling::PlugOneIn);
        } else {
            self.adding = None;
            self.failed = Some(words::keys_not_taken_in());
        }
    }

    fn hear(&mut self, told: Enrolling, post: &Post<Message>) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        match told {
            Enrolling::Made { key, instead_of } => {
                adding.stage = Stage::IsKept;
                adding.enrolment = None;
                keeps(
                    adding.helper.take(),
                    (key, instead_of),
                    self.round,
                    post.clone(),
                );
            }

            Enrolling::Failed(fault) => {
                self.adding = None;
                self.failed = Some(told_of(fault));
            }

            told => adding.stage = Stage::Enrolling(told),
        }
    }

    fn enter_the_pin(&mut self) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        if let Some(enrolment) = &adding.enrolment
            && !adding.pin.is_empty()
        {
            enrolment.tries_pin(std::mem::take(&mut adding.pin));
        }
    }

    fn remove(&mut self, credential: &[u8], post: &Post<Message>) {
        let Some(door) = &self.door else {
            return;
        };

        self.failed = None;

        let mut command = door.errand.command(&["remove", &hex(credential)]);
        let post = post.clone();

        thread::spawn(move || {
            const DISMISSED: i32 = 126;

            let ended = command.stdin(Stdio::null()).stdout(Stdio::null()).status();
            let is_done =
                ended.is_ok_and(|status| status.success() || status.code() == Some(DISMISSED));

            post.send(Message::SecurityKeys(Asked::Removed(is_done)));
        });
    }
}

pub fn fill(sheet: &mut Sheet, keys: &Keys) -> Option<Uses> {
    let found = keys.found.as_ref()?;

    let dates = Dates::of_the_person(sheet.now(|settings| &mut settings.time.hours));
    let mut rows: Vec<Row> = found.keys.iter().map(|key| known(key, &dates)).collect();

    match &keys.adding {
        Some(adding) => rows.push(being_added(adding)),

        None if found.keys.len() < MOST_KEYS => {
            let name = words::keys_add();
            let add = CardRow {
                means: Some(Message::SecurityKeys(Asked::Add)),
                named: Some(name.to_owned()),
                ..CardRow::of(
                    "add a security key",
                    vec![
                        in_a_card::sign(Icon::Plus, Tone::Faint),
                        in_a_card::words(name, ""),
                    ],
                )
            };

            rows.push(Row::of(name, words::keys_add_about(), add.view()));
        }

        None => {}
    }

    rows.push(manage());
    sheet.group(words::keys_group(), rows);

    if let Some(failed) = keys.failed {
        sheet.free("", Element::prose(failed, Tone::Danger));
    }

    Some(Uses {
        unlocks: (!found.keys.is_empty()).then(|| {
            row(
                words::keys_open_the_lock(),
                "",
                Setting::Told(words::fingers_on().to_owned()),
            )
        }),
        signs_in: for_signing_in(found, &keys.signing_in),
        answers: for_polkit(found, &keys.polkit),
    })
}

fn known(key: &SecurityKey, dates: &Dates) -> Row {
    const BETWEEN: u16 = 12;

    let added = Timestamp::from_second(i64::try_from(key.added).unwrap_or_default())
        .unwrap_or_default()
        .to_zoned_datetime(TimeZone::system())
        .date();

    let day = dates.date(added);
    let about = if key.asks_who {
        words::keys_asks_who(day)
    } else {
        words::keys_only_a_touch(day)
    };
    let name = if key.name.is_empty() {
        words::keys_unnamed()
    } else {
        &key.name
    };
    let remove = Message::SecurityKeys(Asked::Remove(key.credential.clone()));

    let parts = vec![
        in_a_card::sign(Icon::Key, Tone::Faint),
        in_a_card::words(name, &about),
        in_a_card::taking_away(words::keys_remove(), Some(remove)),
    ];

    Row::of(name, &about, Element::apart(BETWEEN, parts))
}

fn manage() -> Row {
    Row::of(
        words::care_row(),
        words::care_row_about(),
        in_a_card::leading(
            "a key that is plugged in",
            (
                Some(Icon::Sliders),
                words::care_row(),
                words::care_row_about(),
            ),
            "",
            key_care::Asked::Deeper(true).into(),
        ),
    )
}

fn for_signing_in(found: &Found, awaited: &Awaited) -> Option<Row> {
    let is_on = found.ways.key_signs_in;

    (is_on || found.may_sign_in && found.has_one_that_asks_who()).then(|| {
        let about = awaited
            .word()
            .unwrap_or_else(|| words::keys_sign_in_about());
        let switch = awaited.switch(is_on, |is_wanted| {
            Message::SecurityKeys(Asked::SignsIn(is_wanted))
        });

        row(words::keys_sign_in(), about, switch)
    })
}

fn for_polkit(found: &Found, awaited: &Awaited) -> Option<Row> {
    let is_on = found.ways.key_answers_polkit && found.polkit == KeyForPolkit::OnByVde;
    let is_offered = is_on || found.has_one_that_asks_who();

    let (about, control) = match found.polkit {
        KeyForPolkit::NotOffered => return None,

        KeyForPolkit::SetByTheAdministrator => (
            words::fingers_set_by_hand(),
            Setting::Told(words::fingers_off().to_owned()),
        ),

        KeyForPolkit::Off | KeyForPolkit::OnByVde => (
            awaited
                .word()
                .unwrap_or_else(|| words::keys_for_questions_about()),
            awaited.switch(is_on, |is_wanted| {
                Message::SecurityKeys(Asked::AnswersPolkit(is_wanted))
            }),
        ),
    };

    is_offered.then(|| row(words::keys_for_questions(), about, control))
}

const fn is_set(is_done: bool) -> Message {
    Message::SecurityKeys(Asked::IsSet(is_done))
}

fn being_added(adding: &Adding) -> Row {
    let about = match &adding.stage {
        Stage::AwaitsThePassword => words::keys_awaits_the_password().to_owned(),
        Stage::IsKept => words::keys_is_kept().to_owned(),

        Stage::Enrolling(told) => match told {
            Enrolling::PlugOneIn => words::keys_plug_one_in().to_owned(),
            Enrolling::OnlyOne => words::keys_only_one().to_owned(),
            Enrolling::TooOld => words::keys_too_old().to_owned(),
            Enrolling::WantsPin { left: None } => words::keys_type_the_pin().to_owned(),
            Enrolling::WantsPin { left: Some(left) } => words::keys_pin_wrong_left(*left),

            Enrolling::Awaits {
                proves: Proves::Finger,
                ..
            } => words::keys_put_a_finger_on_it().to_owned(),

            Enrolling::Awaits { asks_who: true, .. } => words::keys_touch_it().to_owned(),
            Enrolling::Awaits { .. } => words::keys_touch_it_without_a_pin().to_owned(),
            Enrolling::Made { .. } | Enrolling::Failed(_) => words::keys_is_kept().to_owned(),
        },
    };
    let cancel = Setting::Press {
        text: common::cancel().to_owned(),
        means: Some(Message::SecurityKeys(Asked::Cancel)),
    };
    let name = words::keys_add();

    let mut parts = vec![Element::setting(name, &about, cancel, None)];

    if matches!(adding.stage, Stage::Enrolling(Enrolling::WantsPin { .. })) {
        let below_the_field = Room {
            below: 9.0,
            ..Room::default()
        };
        let pin = Element::Secret(SecretTyping {
            key: "pin of the new security key".to_owned(),
            text: adding.pin.clone(),
            unless_typed: words::keys_pin().to_owned(),
            icon: Some(Icon::Lock),
            takes_the_keys: true,
            is_wide: true,
            is_hidden: true,
            typed: Rc::new(|pin| Message::SecurityKeys(Asked::TypePin(pin))),
            entered: Some(Message::SecurityKeys(Asked::EnterPin)),
        });

        parts.push(Element::with_room(below_the_field, pin));
    }

    Row::of(name, &about, Element::column(parts))
}

fn row(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(name, about, Element::setting(name, about, control, None))
}

fn keeps(
    helper: Option<Helper>,
    (key, instead_of): (SecurityKey, Option<Vec<u8>>),
    round: u32,
    post: Post<Message>,
) {
    let added = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let replaced = instead_of.map_or_else(String::new, |former| {
        format!("\ninstead-of {}", hex(&former))
    });
    let line = format!("{}{replaced}", SecurityKey { added, ..key }.written());

    thread::spawn(move || {
        let is_kept = helper.is_some_and(|helper| told_and_ended(helper, &line));

        post.send(Message::SecurityKeys(Asked::Kept(round, is_kept)));
    });
}

fn told_and_ended(helper: Helper, line: &str) -> bool {
    let Helper {
        mut told,
        mut child,
    } = helper;
    let is_told = writeln!(told, "{line}").and_then(|()| told.flush());

    drop(told);

    is_told.is_ok() && child.wait().is_ok_and(|status| status.success())
}

fn told_of(fault: KeyFault) -> &'static str {
    match fault {
        KeyFault::KeptAlready => words::keys_kept_already(),
        KeyFault::NotTouched => words::keys_not_touched(),
        KeyFault::PinBlocked => words::keys_pin_blocked(),
        KeyFault::BlockedUntilReplugged => words::keys_plug_in_again(),
        KeyFault::Unplugged => words::keys_unplugged(),
        KeyFault::Failed => words::keys_not_taken_in(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process, thread, time::Duration,
    };

    use rustix::process::getuid;
    use vde_config::Settings;
    use vde_core::Secret;
    use vde_password::{KeyForPolkit, MOST_KEYS, People, SecurityKey, SecurityKeys, Ways, hex};
    use vde_status::{Enrolling, KeyRack, SoftKey, SoftKeyAsked, SoftKeyMake};
    use vde_toolkit::{Desk, Element, Setting};

    use super::{Asked, Errand, Found, Keys, Stage, fill};
    use crate::{
        Message,
        sheet::{Body, Row, Sheet, what_signs_say},
        words,
    };

    const SOON: Duration = Duration::from_secs(20);

    struct Page {
        keys: Keys,
        desk: Desk<Message>,
        rack: KeyRack,
        kept: SecurityKeys,
        folder: PathBuf,
    }

    impl Page {
        fn with_a_helper(name: &str, script: &str) -> Self {
            let folder =
                env::temp_dir().join(format!("vde-settings-keys-{name}-{}", process::id()));
            let program = folder.join("helper");

            fs::create_dir_all(folder.join("security-keys")).unwrap();
            fs::write(
                &program,
                format!(
                    "#!/bin/sh\numask 022\ncd '{}'\n{script}\n",
                    folder.display()
                ),
            )
            .unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(
                folder.join("security-keys"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();

            let rack = KeyRack::default();
            let kept = SecurityKeys::kept_in(folder.join("security-keys"), getuid().as_raw());
            let errand = Errand {
                program,
                before: Vec::new(),
            };

            let mut page = Self {
                keys: Keys::through(rack.keyholes(), kept.clone(), errand),
                desk: Desk::default(),
                rack,
                kept,
                folder,
            };

            page.keys.look(&page.desk.post());
            page.goes_on_until(|keys| keys.found.is_some());
            page
        }

        fn keeping(name: &str) -> Self {
            Self::with_a_helper(
                name,
                r#"case "$1" in
add)
    echo allowed
    if IFS= read -r line; then
        printf 'of %s\n%s\n' "$(id -un)" "$line" > "security-keys/$(id -u)"
    else
        : > nothing-told
    fi
    ;;
remove)
    printf '%s' "$2" > removed
    ;;
esac"#,
            )
        }

        fn takes(&mut self, asked: Asked) {
            self.keys.take(asked, &mut self.desk);
        }

        fn goes_on_until(&mut self, is_there: impl Fn(&Keys) -> bool) {
            while !is_there(&self.keys) {
                match self.desk.next_posted(SOON).expect("something to be told") {
                    Message::SecurityKeys(asked) => self.takes(asked),
                    _ => panic!("told something else"),
                }
            }
        }

        fn waits_for(&self, file: &str) -> String {
            for _ in 0..800 {
                if let Ok(said) = fs::read_to_string(self.folder.join(file)) {
                    return said;
                }

                thread::sleep(Duration::from_millis(25));
            }

            panic!("{file} was never written");
        }

        fn about_adding(&self) -> String {
            row_of(&self.keys, words::keys_add()).about
        }
    }

    impl Drop for Page {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn rows(keys: &Keys) -> Vec<Row> {
        let mut sheet = Sheet::of(&Settings::default());

        let uses = fill(&mut sheet, keys).unwrap_or_default();

        sheet
            .groups
            .into_iter()
            .flat_map(|group| match group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => Vec::new(),
            })
            .chain(uses.unlocks)
            .chain(uses.signs_in)
            .chain(uses.answers)
            .collect()
    }

    fn row_of(keys: &Keys, name: &str) -> Row {
        rows(keys).into_iter().find(|row| row.name == name).unwrap()
    }

    fn a_key(which: u8, asks_who: bool) -> SecurityKey {
        let mut point = [which; 65];

        point[0] = 4;

        SecurityKey {
            credential: vec![which; 32],
            point,
            asks_who,
            count: 0,
            added: 1_800_000_000,
            name: format!("Key {which}"),
        }
    }

    fn found(keys: Vec<SecurityKey>) -> Keys {
        let person = People::read("ada:x:1000:1000::/home/ada:/bin/sh")
            .named("ada")
            .unwrap()
            .clone();
        let mut page = Keys::default();

        page.take(
            Asked::Looked(Box::new(Found {
                person,
                keys,
                ways: Ways::default(),
                may_sign_in: true,
                polkit: KeyForPolkit::Off,
            })),
            &mut Desk::default(),
        );
        page
    }

    #[test]
    fn each_kept_key_says_whether_holding_it_is_enough_and_can_be_removed() {
        assert!(rows(&Keys::default()).is_empty());

        let page = found(vec![a_key(1, true), a_key(2, false)]);
        let names: Vec<String> = rows(&page).into_iter().map(|row| row.name).collect();

        assert_eq!(
            names,
            [
                "Key 1",
                "Key 2",
                words::keys_add(),
                words::care_row(),
                words::keys_open_the_lock(),
                words::keys_sign_in(),
                words::keys_for_questions(),
            ]
        );

        let (asks, touched) = (row_of(&page, "Key 1"), row_of(&page, "Key 2"));

        assert!(asks.about.ends_with("Requires a PIN or fingerprint."));
        assert!(
            touched
                .about
                .ends_with("Only unlocks the screen. Anyone who has this key can do that.")
        );
        assert!(matches!(
            what_signs_say(&asks.element).as_slice(),
            [Message::SecurityKeys(Asked::Remove(credential))] if *credential == [1; 32]
        ));

        let most = u8::try_from(MOST_KEYS).unwrap();
        let full = found((0..most).map(|which| a_key(which, true)).collect());

        assert_eq!(rows(&full).len(), MOST_KEYS + 4);
    }

    #[test]
    fn a_key_that_only_needs_a_touch_is_offered_neither_for_signing_in_nor_for_questions() {
        let page = found(vec![a_key(2, false)]);
        let names: Vec<String> = rows(&page).into_iter().map(|row| row.name).collect();

        assert_eq!(
            names,
            [
                "Key 2",
                words::keys_add(),
                words::care_row(),
                words::keys_open_the_lock()
            ]
        );
    }

    #[test]
    fn what_is_on_can_be_turned_off_even_once_no_key_is_left() {
        let mut page = found(Vec::new());

        let found = page.found.as_mut().unwrap();

        found.polkit = KeyForPolkit::OnByVde;
        found.ways = Ways {
            key_signs_in: true,
            key_answers_polkit: true,
            ..Ways::default()
        };

        for name in [words::keys_sign_in(), words::keys_for_questions()] {
            assert!(matches!(
                row_of(&page, name).element,
                Element::Setting {
                    control: Setting::Switch { is_on: true, .. },
                    ..
                }
            ));
        }
    }

    #[test]
    fn a_key_is_talked_to_only_once_the_password_was_given_and_what_it_made_goes_to_the_helper() {
        let mut page = Page::keeping("add");
        let soft = SoftKey::new(SoftKeyMake::default());

        page.rack.plugs_in("Soft Key", &soft);
        page.takes(Asked::Add);

        assert!(matches!(
            page.keys.adding.as_ref().unwrap().stage,
            Stage::AwaitsThePassword
        ));
        assert_eq!(page.about_adding(), words::keys_awaits_the_password());
        assert_eq!(page.rack.looks(), 0);
        assert!(soft.asked().is_empty());

        soft.is_touched();
        page.goes_on_until(|keys| {
            keys.adding.is_none()
                && keys
                    .found
                    .as_ref()
                    .is_some_and(|found| !found.keys.is_empty())
        });

        let person = People::who_runs_this().unwrap();
        let kept = page.kept.of(&person).unwrap();

        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "Soft Key");
        assert!(kept[0].added > 0 && !kept[0].asks_who);
        assert!(page.keys.failed.is_none());
    }

    #[test]
    fn the_pin_of_a_key_is_typed_and_a_wrong_one_says_how_many_tries_are_left() {
        let mut page = Page::keeping("pin");
        let soft = SoftKey::new(SoftKeyMake {
            pin: Some("2468"),
            ..SoftKeyMake::default()
        });
        let wants_the_pin = |keys: &Keys| {
            matches!(
                keys.adding.as_ref().map(|adding| &adding.stage),
                Some(Stage::Enrolling(Enrolling::WantsPin { .. }))
            )
        };

        page.rack.plugs_in("Soft Key", &soft);
        page.takes(Asked::Add);
        page.goes_on_until(wants_the_pin);

        assert_eq!(page.about_adding(), words::keys_type_the_pin());

        page.takes(Asked::TypePin(Secret::of("0000")));
        page.takes(Asked::EnterPin);

        assert!(page.keys.adding.as_ref().unwrap().pin.is_empty());

        page.goes_on_until(|keys| {
            matches!(
                keys.adding.as_ref().map(|adding| &adding.stage),
                Some(Stage::Enrolling(Enrolling::WantsPin { left: Some(_) }))
            )
        });

        assert_eq!(page.about_adding(), words::keys_pin_wrong_left(7_u8));

        soft.is_touched();
        page.takes(Asked::TypePin(Secret::of("2468")));
        page.takes(Asked::EnterPin);
        page.goes_on_until(|keys| keys.adding.is_none());

        assert!(
            page.waits_for(&format!("security-keys/{}", getuid().as_raw()))
                .contains(" who ")
        );
    }

    #[test]
    fn a_password_that_was_not_given_adds_nothing_and_touches_no_key() {
        let mut page = Page::with_a_helper("dismissed", "exit 126");
        let soft = SoftKey::new(SoftKeyMake::default());

        page.rack.plugs_in("Soft Key", &soft);
        page.takes(Asked::Add);
        page.goes_on_until(|keys| keys.adding.is_none());

        assert_eq!(page.rack.looks(), 0);
        assert!(soft.asked().is_empty());
        assert!(page.keys.failed.is_none());
    }

    #[test]
    fn a_helper_that_could_not_ask_is_told_and_touches_no_key() {
        let mut page = Page::with_a_helper("broken", "exit 127");

        page.takes(Asked::Add);
        page.goes_on_until(|keys| keys.adding.is_none());

        assert_eq!(page.keys.failed, Some(words::keys_not_kept()));
        assert_eq!(page.rack.looks(), 0);
    }

    #[test]
    fn leaving_the_page_tells_the_helper_nothing_and_calls_the_key_off() {
        let mut page = Page::keeping("leave");
        let soft = SoftKey::new(SoftKeyMake::default());

        page.rack.plugs_in("Soft Key", &soft);
        page.takes(Asked::Add);
        page.goes_on_until(|keys| {
            matches!(
                keys.adding.as_ref().map(|adding| &adding.stage),
                Some(Stage::Enrolling(Enrolling::Awaits { .. }))
            )
        });
        soft.waits_to_be_asked(SoftKeyAsked::ToMake, 1);
        page.keys.leave();

        soft.waits_to_be_asked(SoftKeyAsked::ToStop, 1);
        page.waits_for("nothing-told");

        assert!(page.keys.adding.is_none());
    }

    #[test]
    fn removing_a_key_asks_the_helper_for_that_one_and_says_when_it_did_not_work() {
        let mut page = Page::keeping("remove");

        page.takes(Asked::Remove(vec![0xab; 4]));

        assert_eq!(page.waits_for("removed"), hex(&[0xab; 4]));

        for (name, ends, is_said) in [
            ("remove-refused", "exit 126", false),
            ("remove-failed", "exit 1", true),
        ] {
            let mut page = Page::with_a_helper(name, ends);

            let before = page.keys.found.take();

            assert!(before.is_some());

            page.takes(Asked::Remove(vec![1; 4]));
            page.goes_on_until(|keys| keys.found.is_some());

            assert_eq!(page.keys.failed.is_some(), is_said, "{name}");
        }
    }
}
