use std::{
    cell::{Cell, RefCell},
    env,
    future::poll_fn,
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_config::{Settings, Watch};
use vde_theme::Appearance;
use vde_wayland::Waker;
use zbus::{Connection, MatchRule, Message, MessageStream, OwnedVariant, message::Type};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_AT: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const COLOUR_SCHEME: &str = "color-scheme";
const LESS_MOTION: &str = "reduced-motion";
const OUR_OWN: &str = "VDE";

#[derive(Clone, Debug, PartialEq)]
enum Wanted {
    Looks(Option<Appearance>),
    IsStill(bool),
    AllIsSaid,
    Settled(Box<Settings>),
}

type Sleeper = Arc<Mutex<Option<Waker>>>;

#[derive(Clone)]
struct Listener {
    sender: Sender<Wanted>,
    sleeper: Sleeper,
}

pub struct Desktop {
    said: Receiver<Wanted>,
    sleeper: Sleeper,
    looks: Cell<Option<Appearance>>,
    is_still: Cell<bool>,
    is_all_said: Cell<bool>,
    settings: RefCell<Rc<Settings>>,
}

impl Desktop {
    pub fn heard(settings: Settings) -> Self {
        let (sender, said) = channel();
        let sleeper = Sleeper::default();

        let listener = Listener {
            sender,
            sleeper: Arc::clone(&sleeper),
        };

        let watcher = listener.clone();
        let known = settings.clone();

        thread::spawn(move || watcher.watch(known));

        if is_on_our_own_desktop() {
            listener.tell(Wanted::AllIsSaid);
        } else {
            thread::spawn(move || {
                if zbus::block_on(listener.listen()).is_err() {
                    listener.tell(Wanted::AllIsSaid);
                }
            });
        }

        Self::of(said, sleeper, settings)
    }

    fn of(said: Receiver<Wanted>, sleeper: Sleeper, settings: Settings) -> Self {
        Self {
            said,
            sleeper,
            looks: Cell::new(None),
            is_still: Cell::new(false),
            is_all_said: Cell::new(false),
            settings: RefCell::new(Rc::new(settings)),
        }
    }

    pub fn wakes(&self, waker: Waker) {
        *self.sleeper.lock() = Some(waker);
    }

    pub const fn looks(&self) -> Option<Appearance> {
        self.looks.get()
    }

    pub fn settings(&self) -> Rc<Settings> {
        Rc::clone(&self.settings.borrow())
    }

    pub const fn is_still(&self) -> bool {
        self.is_still.get()
    }

    pub fn hear_all(&self, at_most: Duration) {
        let until = Instant::now() + at_most;

        while !self.is_all_said.get()
            && let Ok(wanted) = self
                .said
                .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            self.take(wanted);
        }
    }

    pub fn has_news(&self) -> bool {
        let mut has_news = false;

        while let Ok(wanted) = self.said.try_recv() {
            self.take(wanted);
            has_news = true;
        }

        has_news
    }

    fn take(&self, wanted: Wanted) {
        match wanted {
            Wanted::Looks(looks) => self.looks.set(looks),
            Wanted::IsStill(is_still) => self.is_still.set(is_still),
            Wanted::AllIsSaid => self.is_all_said.set(true),

            Wanted::Settled(settings) => {
                settings.speak();
                *self.settings.borrow_mut() = Rc::from(settings);
            }
        }
    }
}

impl Listener {
    fn tell(&self, wanted: Wanted) {
        if self.sender.send(wanted).is_ok()
            && let Some(waker) = &*self.sleeper.lock()
        {
            waker.wake();
        }
    }

    fn watch(&self, mut known: Settings) {
        let Ok(watch) = Watch::new() else {
            return;
        };

        loop {
            if let Ok(settings) = Settings::load()
                && settings != known
            {
                known = settings.clone();
                self.tell(Wanted::Settled(Box::new(settings)));
            }

            if watch.wait().is_err() {
                return;
            }
        }
    }

    async fn listen(&self) -> zbus::Result<()> {
        let connection = Connection::session().await?;
        let set = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(SETTINGS)
            .path(PORTAL_AT)
            .build()?;

        let mut set = MessageStream::for_match_rule(set, &connection, None).await?;

        for key in [COLOUR_SCHEME, LESS_MOTION] {
            if let Some(wanted) = asked(&connection, key)
                .await
                .and_then(|value| wanted_by(key, value))
            {
                self.tell(wanted);
            }
        }

        self.tell(Wanted::AllIsSaid);

        while let Some(message) = poll_fn(|context| Pin::new(&mut set).poll_next(context)).await {
            if let Some(wanted) = changed(&message?) {
                self.tell(wanted);
            }
        }

        Ok(())
    }
}

fn is_on_our_own_desktop() -> bool {
    env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|desktops| desktops.split(':').any(|desktop| desktop == OUR_OWN))
}

async fn asked(connection: &Connection, key: &str) -> Option<u32> {
    let answer = connection
        .call_method(
            Some(PORTAL),
            PORTAL_AT,
            Some(SETTINGS),
            "ReadOne",
            &(APPEARANCE, key),
        )
        .await
        .ok()?;
    let body = answer.body();
    let said: OwnedVariant = body.deserialize().ok()?;

    u32::try_from(said).ok()
}

fn changed(message: &Message) -> Option<Wanted> {
    let header = message.header();

    if header.member()?.as_str() != "SettingChanged" {
        return None;
    }

    let body = message.body();
    let (group, key, value): (String, String, OwnedVariant) = body.deserialize().ok()?;

    (group == APPEARANCE)
        .then(|| wanted_by(&key, u32::try_from(value).ok()?))
        .flatten()
}

fn wanted_by(key: &str, value: u32) -> Option<Wanted> {
    match (key, value) {
        (COLOUR_SCHEME, 1) => Some(Wanted::Looks(Some(Appearance::Dark))),
        (COLOUR_SCHEME, 2) => Some(Wanted::Looks(Some(Appearance::Light))),
        (COLOUR_SCHEME, _) => Some(Wanted::Looks(None)),
        (LESS_MOTION, value) => Some(Wanted::IsStill(value != 0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_config::Settings;
    use vde_theme::Appearance;
    use zbus::{Message, Variant};

    use super::{
        APPEARANCE, COLOUR_SCHEME, Desktop, PORTAL_AT, SETTINGS, Sleeper, Wanted, changed,
    };

    #[test]
    fn what_the_desktop_said_holds_for_the_next_window_too() {
        let (sender, said) = channel();
        let desktop = Desktop::of(said, Sleeper::default(), Settings::default());

        for wanted in [
            Wanted::Looks(Some(Appearance::Light)),
            Wanted::AllIsSaid,
            Wanted::IsStill(true),
        ] {
            sender.send(wanted).unwrap();
        }

        desktop.hear_all(Duration::from_secs(5));

        assert_eq!(desktop.looks(), Some(Appearance::Light));
        assert!(!desktop.is_still());
        assert!(desktop.has_news());
        assert!(desktop.is_still());
        assert!(!desktop.has_news());

        desktop.hear_all(Duration::from_secs(5));

        assert_eq!(desktop.looks(), Some(Appearance::Light));
    }

    #[test]
    fn a_desktop_that_changes_its_colours_is_heard_and_other_changes_are_not() {
        let told = |group: &str, key: &str, value: u32| {
            let message = Message::signal(PORTAL_AT, SETTINGS, "SettingChanged")
                .build(&(group, key, Variant::from(value)))
                .unwrap();

            changed(&message)
        };

        assert_eq!(
            told(APPEARANCE, COLOUR_SCHEME, 2),
            Some(Wanted::Looks(Some(Appearance::Light)))
        );
        assert_eq!(
            told(APPEARANCE, COLOUR_SCHEME, 0),
            Some(Wanted::Looks(None))
        );
        assert_eq!(told("org.kde.kdeglobals", COLOUR_SCHEME, 2), None);
        assert_eq!(told(APPEARANCE, "accent-color", 2), None);
    }
}
