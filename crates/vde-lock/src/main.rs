mod around;
mod error;
mod keyring;
mod notice;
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
use vde_status::{Clock, Guard, Guarded, Held};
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
                    way.is_open.store(true, Ordering::Release);
                    (way.unlocks)();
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

impl Lock {
    fn word(&self) -> Option<Word> {
        let (icon, text, tone) = match self.answer {
            Answer::Awaited if self.has_caps_lock => (
                Some(Icon::Warning),
                common::caps_lock_is_on(),
                Tone::Warning,
            ),

            Answer::Awaited => return None,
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
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let post = desk.post();
        let wall = settings.wallpaper.for_screen(self.screen.as_deref());

        self.dates = Dates::of_the_person(settings.time.hours);
        self.scenery.show(&wall, move || post.send(Message::Ready));
        self.around
            .hears_what_plays(settings.rest.shows_what_plays, &desk.post());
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

    loop {
        for gated in gate.wait()? {
            match gated {
                Gated::IsLocked => {
                    open_the_lock(checker.clone(), person.clone(), gate.latch(), &is_locked);
                }

                Gated::IsCovered => {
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

fn open_the_lock(checker: Checker, person: Person, latch: Latch, is_locked: &Arc<AtomicBool>) {
    let is_locked = Arc::clone(is_locked);
    let way = Way {
        checker,
        person,
        unlocks: Arc::new(move || latch.unlocks()),
        opens_the_keyring: keyring::opens_with,
        is_open: Arc::default(),
        is_being_checked: Arc::default(),
        wrong: Arc::default(),
    };

    thread::spawn(move || {
        let is_open = Arc::clone(&way.is_open);
        let shown =
            vde_toolkit::run_on_each_named_screen(move |screen| Lock::new(way.clone(), screen))
                .map_err(Error::from)
                .and_then(|()| {
                    is_open
                        .load(Ordering::Acquire)
                        .then_some(())
                        .ok_or(Error::Closed)
                });

        if let Err(error) = shown {
            let _ = vde_core::outcome("vde-lock", Err(error));

            process::exit(1);
        }

        is_locked.store(false, Ordering::Release);
        Guard::is_locked(false);
    });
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
        },
        thread,
        time::Duration,
    };

    use vde_core::Secret;
    use vde_password::{Checker, People};
    use vde_toolkit::{App, Desk};

    use super::{Lock, Message, Way, checkable};
    use crate::error::Error;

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
}
