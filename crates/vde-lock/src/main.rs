mod around;
mod error;
mod finger;
mod keyring;
mod notice;
#[cfg(test)]
mod pictures;
mod words;

use std::{
    env,
    process::{self, ExitCode},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
};

use jiff::ZonedDateTime;
use parking_lot::Mutex;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_core::{Chord, Key, Modifiers, Rgb, Secret};
use vde_dates::Dates;
use vde_password::{CHECKED_AT_LOGIN, Checker, People, Person, Standing, waits_after};
use vde_scenery::Scenery;
use vde_status::{Clock, Fprint, Guard, Guarded, Held, Scan, Slip, Touched};
use vde_toolkit::{
    App, Command, Desk, Element, Greeting, Hangs, Heeded, Hung, Input, PasswordPill, Place,
    SecretTyping, Text, Tone, Tried, Word,
    config::Settings,
    theme::Appearance,
    wayland::{Gate, Gated, Latch},
    widgets::{Icon, Measure, Rect, Size, Sketch},
};
use vde_words::common;

use crate::{
    around::{Around, News},
    error::{Error, Result},
    finger::Finger,
};

#[derive(Clone)]
struct Way {
    checker: Checker,
    person: Person,
    unlocks: Arc<dyn Fn() + Send + Sync>,
    opens_the_keyring: fn(&Secret),
    is_open: Arc<AtomicBool>,
    is_being_checked: Arc<AtomicBool>,
    wrong: Arc<AtomicU32>,
    finger: Arc<Finger>,
}

struct Lock {
    screen: Option<String>,
    scenery: Scenery,
    way: Way,
    now: ZonedDateTime,
    dates: Dates,
    typed: Secret,
    is_hidden: bool,
    answer: Answer,
    has_caps_lock: bool,
    around: Around,
    finger: Touched,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    Awaited,
    Checked,
    Wrong,
    Unasked,
}

#[derive(Clone, Debug)]
enum Message {
    Ready,
    Told(ZonedDateTime),
    Typed(Secret),
    Try,
    Tried(Answer),
    CapsLock(bool),
    Finger(Touched),
    Shows,
    Clear,
    Around(News),
}

impl From<News> for Message {
    fn from(news: News) -> Self {
        Self::Around(news)
    }
}

impl Lock {
    fn new(way: Way, screen: Option<String>) -> Self {
        Self {
            screen,
            scenery: Scenery::in_its_own_colours(),
            way,
            now: ZonedDateTime::now(),
            dates: Dates::default(),
            typed: Secret::default(),
            is_hidden: true,
            answer: Answer::Awaited,
            has_caps_lock: false,
            around: Around::default(),
            finger: Touched::Silent,
        }
    }

    fn try_it(&mut self, desk: &Desk<Message>) {
        if self.way.is_being_checked.swap(true, Ordering::AcqRel) {
            return;
        }

        let typed = std::mem::take(&mut self.typed);
        let (way, post) = (self.way.clone(), desk.post());
        let waits = waits_after(self.way.wrong.load(Ordering::Acquire));

        self.answer = Answer::Checked;
        self.is_hidden = true;
        thread::spawn(move || {
            let answer = match way.checker.is_right(&way.person.name, &typed) {
                Ok(true) => {
                    way.opens();
                    (way.opens_the_keyring)(&typed);
                    return true;
                }

                Ok(false) => {
                    way.wrong.fetch_add(1, Ordering::AcqRel);
                    Answer::Wrong
                }

                Err(error) => {
                    eprintln!("vde-lock: {error}");
                    Answer::Unasked
                }
            };

            drop(typed);
            thread::sleep(waits);
            way.is_being_checked.store(false, Ordering::Release);
            post.send(Message::Tried(answer))
        });
    }
}

impl Way {
    fn opens(&self) -> bool {
        let is_the_first = !self.is_open.swap(true, Ordering::AcqRel);

        if is_the_first {
            (self.unlocks)();
        }

        is_the_first
    }
}

impl Lock {
    fn word(&self) -> Option<Word> {
        let (icon, text, tone) = match self.answer {
            Answer::Awaited if self.has_caps_lock => (
                Some(Icon::Warning),
                common::caps_lock_is_on(),
                Tone::Warning,
            ),

            Answer::Awaited => return told_of_the_finger(self.finger),
            Answer::Checked => (None, words::a_moment(), Tone::Plain),
            Answer::Wrong => (Some(Icon::Trouble), words::that_was_not_it(), Tone::Danger),
            Answer::Unasked => (Some(Icon::Trouble), words::not_asked(), Tone::Danger),
        };

        Some(Word {
            icon,
            text: text.to_owned(),
            tone,
        })
    }

    fn pill(&self) -> Element<Message> {
        let tried = match self.answer {
            Answer::Awaited => Tried::NotYet,
            Answer::Checked => Tried::IsChecked,
            Answer::Wrong | Answer::Unasked => Tried::WasWrong,
        };

        Greeting::Password(PasswordPill {
            typing: SecretTyping {
                key: "password".to_owned(),
                text: self.typed.clone(),
                unless_typed: words::password().to_owned(),
                icon: None,
                takes_the_keys: true,
                is_wide: true,
                is_hidden: self.is_hidden,
                typed: Rc::new(Message::Typed),
                entered: Some(Message::Try),
            },
            shows: Message::Shows,
            tried,
        })
        .into()
    }
}

impl App for Lock {
    type Message = Message;

    fn title(&self) -> String {
        common::lock().to_owned()
    }

    fn place(&self) -> Place {
        Place::Lock
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        if let Ok(clock) = Clock::new() {
            clock.tell_every_minute(move |now| post.send(Message::Told(now)));
        }

        self.around.is_watched(&self.way.person, &desk.post());

        let post = desk.post();

        self.way
            .finger
            .shows_on(move |touched| post.send(Message::Finger(touched)));
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let post = desk.post();
        let wall = settings.wallpaper.for_screen(self.screen.as_deref());

        self.dates = Dates::of_the_person(settings.time.hours);
        self.scenery.show(&wall, move || post.send(Message::Ready));
        self.around
            .hears_what_plays(settings.rest.shows_what_plays, &desk.post());
        self.way.finger.is_wanted(&settings.rest);
    }

    fn appearance(&self) -> Option<Appearance> {
        Some(Appearance::Dark)
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const OVER_THE_HILLS: f32 = 0.12;
        const OVER_A_PICTURE: f32 = 0.5;

        let veil = if self.scenery.is_of_the_theme() {
            OVER_THE_HILLS
        } else {
            OVER_A_PICTURE
        };

        self.scenery.draw(whole, on);
        on.faded(whole, BLACK, veil, 0.0);
    }

    fn view(&self) -> Element<Message> {
        const FACE: f32 = 88.0;
        const WIDEST_NAME: f32 = 600.0;

        let person = &self.way.person;
        let written = |text: String, size| {
            Element::Text(Text {
                text,
                size,
                is_bold: size == Size::Large,
                ..Text::default()
            })
        };
        let word = self
            .word()
            .map_or_else(|| Element::gap(20.0), |word| Greeting::Word(word).into());

        let mut column = vec![
            (
                Hangs::At(0.128),
                written(self.dates.time(self.now.time()), Size::Huge),
            ),
            (
                Hangs::Below(6.0),
                written(self.dates.day(self.now.date()), Size::Large),
            ),
            (
                Hangs::At(0.416),
                Greeting::Face(self.around.face(person), FACE).into(),
            ),
            (
                Hangs::Below(12.0),
                Element::at_most(WIDEST_NAME, written(person.called.clone(), Size::Large)),
            ),
            (Hangs::Below(16.0), self.pill()),
            (Hangs::Below(10.0), word),
        ];

        column.extend(
            self.around
                .what_plays()
                .map(|plays| (Hangs::At(0.84), plays)),
        );

        Greeting::Hung(Hung {
            column,
            corner: self.around.battery().into_iter().collect(),
        })
        .into()
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if let Input::Held(held) = input
            && held.has(Modifiers::CAPS_LOCK) != self.has_caps_lock
        {
            desk.post().send(Message::CapsLock(!self.has_caps_lock));
        }

        Heeded::Not
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, words::clear(), Message::Clear)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Ready => {}
            Message::Told(now) => self.now = now,
            Message::Try => self.try_it(desk),
            Message::Shows => self.is_hidden = !self.is_hidden,
            Message::Around(news) => self.around.take(news, &desk.post()),

            Message::Clear => {
                self.typed.clear();
                self.is_hidden = true;
            }

            Message::CapsLock(is_on) => self.has_caps_lock = is_on,
            Message::Finger(touched) => self.finger = touched,

            Message::Typed(typed) => {
                self.typed = typed;

                if self.answer != Answer::Checked {
                    self.answer = Answer::Awaited;
                }
            }

            Message::Tried(answer) => self.answer = answer,
        }
    }
}

fn told_of_the_finger(touched: Touched) -> Option<Word> {
    let (text, tone) = match touched {
        Touched::Silent | Touched::Matched => return None,
        Touched::Listening(Scan::Press) => (words::or_touch_the_reader(), Tone::Faint),
        Touched::Listening(Scan::Swipe) => (words::or_swipe_a_finger(), Tone::Faint),
        Touched::Slipped(Slip::Unread) => (words::finger_not_read(), Tone::Warning),
        Touched::Slipped(Slip::TooShort) => (words::finger_too_short(), Tone::Warning),
        Touched::Slipped(Slip::NotCentred) => (words::finger_not_centred(), Tone::Warning),
        Touched::Slipped(Slip::StillThere) => (words::finger_lift_first(), Tone::Warning),
        Touched::NotThatOne => (words::finger_not_that_one(), Tone::Danger),
        Touched::GivenUp => (words::finger_given_up(), Tone::Danger),
    };

    Some(Word {
        icon: Some(Icon::Fingerprint),
        text: text.to_owned(),
        tone,
    })
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-lock", done())
}

fn done() -> Result<()> {
    if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        eprintln!("vde-lock: other programs may look into it: {errno}");
    }

    let (checker, person) = match who_can_unlock() {
        Ok(found) => found,

        Err(error @ Error::Password(vde_password::Error::DirectorySilent { .. })) => {
            return Err(error);
        }

        Err(error) => return says_why_not(&error),
    };
    let mut gate = Gate::kept()?;
    let sleeps: Arc<Mutex<Option<Held>>> = Arc::default();

    let (latch, held) = (gate.latch(), Arc::clone(&sleeps));
    let is_locked = Arc::new(AtomicBool::new(false));
    let is_covered = Arc::clone(&is_locked);

    Guard::watched(move |guarded| {
        if let Guarded::FallsAsleep(sleep) = guarded
            && !is_covered.load(Ordering::Acquire)
        {
            *held.lock() = Some(sleep);
        }

        latch.locks();
        true
    });

    let finger = Arc::new(Finger::new(Some(Fprint::of_the_system())).heeds_who_is_there());

    loop {
        for gated in gate.wait()? {
            match gated {
                Gated::IsLocked => open_the_lock(
                    checker.clone(),
                    person.clone(),
                    gate.latch(),
                    &is_locked,
                    &finger,
                ),

                Gated::IsCovered => {
                    finger.is_covered();
                    is_locked.store(true, Ordering::Release);
                    sleeps.lock().take();
                    thread::spawn(keyring::is_told_of_the_lock);
                    Guard::is_locked(true);
                }
            }
        }
    }
}

fn says_why_not(why: &Error) -> Result<()> {
    eprintln!("vde-lock: the session cannot be locked: {why}");

    let mut gate = Gate::unable()?;

    let latch = gate.latch();
    let (again, is_wanted) = mpsc::channel();
    let notice = notice::of(why);

    thread::spawn(move || notice::is_left(&notice, &is_wanted));

    Guard::watched(move |_| {
        latch.locks();
        true
    });

    loop {
        let _ = again.send(());

        gate.wait()?;
    }
}

fn who_can_unlock() -> Result<(Checker, Person)> {
    let checker = Checker::found()?;
    let person = People::who_runs_this()?;
    let is_listed_here = People::here()?.named(&person.name).is_some();
    let checked_at_login = env::var(CHECKED_AT_LOGIN).ok();

    let person = checkable(person, is_listed_here, checked_at_login.as_deref())?;

    match checker.standing_of(&person.name)? {
        Standing::Open | Standing::MustChangeThePassword => Ok((checker, person)),

        Standing::HasExpired => Err(Error::HasExpired { name: person.name }),

        Standing::Unknown { said } => Err(Error::NotKnown {
            name: person.name,
            said,
        }),
    }
}

fn checkable(
    person: Person,
    is_listed_here: bool,
    checked_at_login: Option<&str>,
) -> Result<Person> {
    let is_known_to_work = is_listed_here
        || person.has_a_home_of_homed()
        || checked_at_login == Some(person.name.as_str());

    if person.is_checkable && is_known_to_work {
        Ok(person)
    } else {
        Err(Error::NoPasswordToCheck { name: person.name })
    }
}

fn open_the_lock(
    checker: Checker,
    person: Person,
    latch: Latch,
    is_locked: &Arc<AtomicBool>,
    finger: &Arc<Finger>,
) {
    let is_locked = Arc::clone(is_locked);
    let way = Way {
        checker,
        person,
        unlocks: Arc::new(move || latch.unlocks()),
        opens_the_keyring: keyring::opens_with,
        is_open: Arc::default(),
        is_being_checked: Arc::default(),
        wrong: Arc::default(),
        finger: Arc::clone(finger),
    };

    let turn = opens_by_finger(&way, keyring::is_told_of_the_opening);

    thread::spawn(move || {
        let is_open = Arc::clone(&way.is_open);
        let each = way.clone();

        let shown =
            vde_toolkit::run_on_each_named_screen(move |screen| Lock::new(each.clone(), screen))
                .map_err(Error::from)
                .and_then(|()| {
                    is_open
                        .load(Ordering::Acquire)
                        .then_some(())
                        .ok_or(Error::Closed)
                });

        way.finger.ends(turn);

        if let Err(error) = shown {
            let _ = vde_core::outcome("vde-lock", Err(error));

            process::exit(1);
        }

        is_locked.store(false, Ordering::Release);
        Guard::is_locked(false);
    });
}

fn opens_by_finger(way: &Way, tells_the_keyring: fn()) -> u64 {
    let opened = way.clone();

    way.finger.begins(move || {
        if opened.opens() {
            tells_the_keyring();
        }
    })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        process,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::{Receiver, channel},
        },
        thread,
        time::Duration,
    };

    use vde_config::Rest;
    use vde_core::Secret;
    use vde_password::{Checker, People};
    use vde_status::{Scan, Slip, StandIn, Touched};
    use vde_toolkit::{App, Desk};

    use super::{Finger, Lock, Message, Way, checkable, opens_by_finger};
    use crate::{error::Error, words};

    const SOON: Duration = Duration::from_secs(20);

    struct Fingered {
        fprintd: StandIn,
        way: Way,
        lock: Lock,
        opened: Arc<AtomicBool>,
        heard: Receiver<Touched>,
        turn: u64,
        folder: PathBuf,
    }

    impl Fingered {
        fn locked(name: &str) -> Self {
            let fprintd = StandIn::new(name);
            let (mut way, opened, folder) = test_way(name, r#"[ "$(tr -d '\0')" = "open" ]"#);

            way.finger = Arc::new(Finger::new(Some(fprintd.door())));

            let (tells, heard) = channel();

            let turn = opens_by_finger(&way, || {});

            way.finger
                .shows_on(move |touched| tells.send(touched).is_ok());
            way.finger.is_wanted(&Rest::default());

            Self {
                fprintd,
                lock: Lock::new(way.clone(), None),
                way,
                opened,
                heard,
                turn,
                folder,
            }
        }

        fn covered(name: &str) -> Self {
            let mut fingered = Self::locked(name);

            fingered.way.finger.is_covered();
            fingered.sees(Touched::Listening(Scan::Press));
            fingered
        }

        fn sees(&mut self, wanted: Touched) {
            loop {
                let touched = self.heard.recv_timeout(SOON).unwrap();

                self.lock
                    .update(Message::Finger(touched), &mut Desk::default());

                if touched == wanted {
                    return;
                }
            }
        }

        fn told(&self) -> String {
            self.lock.word().map(|word| word.text).unwrap_or_default()
        }

        fn is_open(&self) -> bool {
            self.opened.load(Ordering::Acquire)
        }
    }

    impl Drop for Fingered {
        fn drop(&mut self) {
            self.way.finger.ends(self.turn);

            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn test_way(name: &str, script: &str) -> (Way, Arc<AtomicBool>, PathBuf) {
        let folder = std::env::temp_dir().join(format!("vde-lock-app-{name}-{}", process::id()));
        let program = folder.join("checker");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        let unlocked = Arc::new(AtomicBool::new(false));
        let opens = Arc::clone(&unlocked);
        let way = Way {
            checker: Checker::with(program),
            person: People::read("someone:x:1000:1000:Some One:/home/someone:/bin/sh")
                .who_may_log_in()
                .next()
                .unwrap()
                .clone(),
            unlocks: Arc::new(move || opens.store(true, Ordering::Release)),
            opens_the_keyring: |_| {},
            is_open: Arc::default(),
            is_being_checked: Arc::default(),
            wrong: Arc::default(),
            finger: Arc::new(Finger::new(None)),
        };

        (way, unlocked, folder)
    }

    #[test]
    fn who_could_never_be_let_back_in_is_never_locked_out() {
        let person = |kept: &str, number: u32| {
            People::read(&format!("carl:{kept}:{number}:1000::/home/carl:/bin/sh"))
                .named("carl")
                .unwrap()
                .clone()
        };
        let locks = |person, is_listed_here, checked_at_login| match checkable(
            person,
            is_listed_here,
            checked_at_login,
        ) {
            Ok(_) => true,
            Err(Error::NoPasswordToCheck { .. }) => false,
            Err(other) => panic!("{other}"),
        };

        assert!(locks(person("x", 1000), true, None));
        assert!(locks(person("x", 60_100), false, None));
        assert!(locks(person("x", 100_000), false, Some("carl")));
        assert!(locks(
            person("$y$j9T$salt$hash", 100_000),
            false,
            Some("carl")
        ));
        assert!(!locks(person("x", 100_000), false, None));
        assert!(!locks(person("x", 100_000), false, Some("dora")));

        for kept in ["*", "!*", "", "*NP*"] {
            for number in [60_100, 100_000] {
                assert!(!locks(person(kept, number), false, Some("carl")), "{kept}");
            }
        }
    }

    #[test]
    fn debug_of_a_lock_message_says_nothing_of_the_password() {
        let message = Message::Typed(Secret::of("hunter2"));
        let shown = format!("{message:?}");

        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains('7'));
    }

    #[test]
    fn the_lock_drops_its_password_on_right_wrong_clear_and_locking_anew() {
        let (way, unlocked, folder) = test_way("paths", r#"[ "$(tr -d '\0')" = "open" ]"#);
        let mut lock = Lock::new(way.clone(), None);
        let mut desk = Desk::default();

        lock.update(Message::Typed(Secret::of("cleared")), &mut desk);
        lock.update(Message::Clear, &mut desk);

        assert!(lock.typed.is_empty());

        lock.update(Message::Typed(Secret::of("wrong")), &mut desk);
        lock.update(Message::Try, &mut desk);

        assert!(lock.typed.is_empty());

        for _ in 0..40 {
            if !way.is_being_checked.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(!unlocked.load(Ordering::Acquire));

        lock.update(Message::Typed(Secret::of("open")), &mut desk);
        lock.update(Message::Try, &mut desk);

        assert!(lock.typed.is_empty());

        for _ in 0..40 {
            if unlocked.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(unlocked.load(Ordering::Acquire));

        let anew = Lock::new(way, None);

        assert!(anew.typed.is_empty());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn an_enrolled_finger_opens_the_lock_once_it_covers_and_not_before() {
        let mut fingered = Fingered::locked("lock-match");

        thread::sleep(Duration::from_millis(300));

        assert!(fingered.fprintd.calls().is_empty());
        assert_eq!(fingered.told(), "");

        fingered.way.finger.is_covered();
        fingered.sees(Touched::Listening(Scan::Press));

        assert_eq!(fingered.told(), words::or_touch_the_reader());
        assert!(!fingered.is_open());

        fingered.fprintd.touches("verify-match");
        fingered.sees(Touched::Matched);

        assert!(fingered.is_open());
        assert_eq!(fingered.told(), "");
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn wrong_fingers_and_slips_are_told_and_never_open_the_lock() {
        let mut fingered = Fingered::covered("lock-wrong");

        fingered.fprintd.touches("verify-swipe-too-short");
        fingered.sees(Touched::Slipped(Slip::TooShort));

        assert_eq!(fingered.told(), words::finger_too_short());

        for tried in 1..=4 {
            fingered.fprintd.touches("verify-no-match");
            fingered.fprintd.waits_for("VerifyStart(any)", tried + 1);
        }

        fingered.sees(Touched::NotThatOne);

        assert_eq!(fingered.told(), words::finger_not_that_one());

        fingered.fprintd.touches("verify-no-match");
        fingered.sees(Touched::GivenUp);

        assert_eq!(fingered.told(), words::finger_given_up());
        assert!(!fingered.is_open());
        assert!(!fingered.fprintd.is_claimed());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_reader_that_goes_a_daemon_that_dies_or_a_stranger_never_open_the_lock() {
        let mut fingered = Fingered::covered("lock-gone");

        fingered.fprintd.stranger_says("verify-match");
        thread::sleep(Duration::from_millis(300));

        assert!(!fingered.is_open());

        fingered.fprintd.dies();
        fingered.sees(Touched::Silent);

        assert!(!fingered.is_open());

        fingered.fprintd.comes_back();
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.unplugs();
        fingered.sees(Touched::Silent);

        assert_eq!(fingered.told(), "");
        assert!(!fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn the_reader_is_taken_again_after_sleep() {
        let mut fingered = Fingered::covered("lock-sleep");

        fingered.fprintd.falls_asleep(true);
        fingered.sees(Touched::Silent);

        assert!(!fingered.fprintd.is_claimed());

        fingered.fprintd.falls_asleep(false);
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.touches("verify-match");
        fingered.sees(Touched::Matched);

        assert!(fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn the_password_works_while_a_finger_is_waited_for() {
        let mut fingered = Fingered::covered("lock-password");
        let mut desk = Desk::default();

        fingered
            .lock
            .update(Message::Typed(Secret::of("open")), &mut desk);
        fingered.lock.update(Message::Try, &mut desk);

        for _ in 0..200 {
            if fingered.is_open() {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(fingered.is_open());

        fingered.way.finger.ends(fingered.turn);
        fingered.fprintd.waits_for("Release", 1);
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn switched_off_in_the_settings_the_reader_is_not_asked_or_given_back() {
        let mut fingered = Fingered::covered("lock-off");
        let off = Rest {
            finger_opens: false,
            ..Rest::default()
        };

        fingered.way.finger.is_wanted(&off);
        fingered.sees(Touched::Silent);
        fingered.fprintd.waits_for("Release", 1);

        assert_eq!(fingered.told(), "");
        assert!(!fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn switching_the_finger_off_and_on_does_not_start_the_count_of_wrong_ones_over() {
        let mut fingered = Fingered::covered("lock-off-and-on");
        let off = Rest {
            finger_opens: false,
            ..Rest::default()
        };

        for tried in 1..=4 {
            fingered.fprintd.touches("verify-no-match");
            fingered.fprintd.waits_for("VerifyStart(any)", tried + 1);
        }

        fingered.sees(Touched::NotThatOne);
        fingered.way.finger.is_wanted(&off);
        fingered.sees(Touched::Silent);
        fingered.way.finger.is_wanted(&Rest::default());
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.touches("verify-no-match");
        fingered.sees(Touched::GivenUp);

        assert!(!fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_lock_that_ends_late_leaves_the_one_that_came_after_it_its_reader() {
        let mut fingered = Fingered::covered("lock-after-lock");

        let first = fingered.turn;

        let (way, opened, folder) = test_way("lock-after-lock-second", "false");
        let way = Way {
            finger: Arc::clone(&fingered.way.finger),
            ..way
        };

        fingered.turn = opens_by_finger(&way, || {});
        fingered.way.finger.is_covered();
        fingered.way.finger.ends(first);
        fingered.fprintd.waits_for("VerifyStart(any)", 2);
        fingered.fprintd.touches("verify-match");

        for _ in 0..200 {
            if opened.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(opened.load(Ordering::Acquire));
        assert!(!fingered.is_open());

        fs::remove_dir_all(folder).unwrap();
    }
}
