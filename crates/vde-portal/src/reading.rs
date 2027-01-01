use std::{
    collections::HashMap, future::poll_fn, path::PathBuf, pin::Pin, process::Child, sync::Arc,
    thread, time::Duration,
};

use futures_core::Stream;
use parking_lot::Mutex;
use rustix::process::{Pid, Signal, kill_process};
use vde_config::Settings;
use vde_wayland::{ForTheReader, Grabbing, KeyRead, Reader};
use zbus::{
    Connection, MatchRule, MessageStream, Variant, block_on,
    fdo::{DBusProxy, RequestNameFlags},
    interface,
    message::{Header, Type},
};

use crate::{
    error::{Error, Result},
    notification::{SERVICE, SERVICE_AT},
    words,
};

const NAME: &str = "org.freedesktop.a11y.Manager";
const AT: &str = "/org/freedesktop/a11y/Manager";
const MONITOR: &str = "org.freedesktop.a11y.KeyboardMonitor";
const SCREEN_READER: &str = "org.gnome.Orca.KeyboardMonitor";

#[derive(Clone, Copy, Debug)]
pub struct Finds {
    pub is_the_screen_reader: fn(u32) -> bool,
    pub program: fn() -> Option<PathBuf>,
    pub can_speak: fn() -> bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Wanted {
    watches: bool,
    grabs_all: bool,
    modifiers: Vec<u32>,
    strokes: Vec<(u32, u32)>,
}

#[derive(Default)]
struct Heard {
    is_on: bool,
    client: Option<String>,
    wanted: Wanted,
    grabbing: Option<Grabbing>,
    program: Option<Child>,
}

pub struct Reading {
    heard: Mutex<Heard>,
    bus: Connection,
    finds: Finds,
}

struct Monitor(Arc<Reading>);

impl Finds {
    pub const HERE: Self = Self {
        is_the_screen_reader: vde_programs::is_the_screen_reader,
        program: vde_programs::screen_reader,
        can_speak: vde_programs::can_speak,
    };
}

impl Wanted {
    fn told_to(&self, grabbing: &Grabbing) {
        grabbing.watches(self.watches);
        grabbing.grabs_all(self.grabs_all);
        grabbing.grabs(&self.modifiers, &self.strokes);
    }
}

impl Heard {
    fn tells_the_compositor(&self) {
        if let Some(grabbing) = &self.grabbing {
            self.wanted.told_to(grabbing);
        }
    }

    fn forgets_the_client(&mut self) {
        if self.client.take().is_some() {
            self.wanted = Wanted::default();
            self.tells_the_compositor();
        }
    }

    fn ends_the_program(&mut self) {
        let Some(mut program) = self.program.take() else {
            return;
        };

        if matches!(program.try_wait(), Ok(None))
            && let Some(pid) = Pid::from_raw(program.id().cast_signed())
            && let Err(errno) = kill_process(pid, Signal::TERM)
        {
            eprintln!("vde-portal: the screen reader is not ended: {errno}");
        }

        thread::spawn(move || program.wait());
    }
}

impl Reading {
    pub fn over(bus: &Connection, finds: Finds) -> Result<Arc<Self>> {
        let not_watched = |source| Error::ReaderNotWatched {
            source: Box::new(source),
        };
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")
            .interface("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .arg(0, SCREEN_READER)
            .build()
            .map_err(not_watched)?;

        let mut owners =
            block_on(MessageStream::for_match_rule(rule, bus, None)).map_err(not_watched)?;

        let reading = Arc::new(Self {
            heard: Mutex::default(),
            bus: bus.clone(),
            finds,
        });
        let watching = Arc::clone(&reading);

        thread::spawn(move || {
            block_on(async move {
                while poll_fn(|context| Pin::new(&mut owners).poll_next(context))
                    .await
                    .is_some()
                {
                    watching.forgets_who_lost_the_name().await;
                }
            });
        });

        Ok(reading)
    }

    pub fn hears_the_compositor(self: &Arc<Self>) {
        const UNTIL_ANOTHER_IS_THERE: Duration = Duration::from_millis(500);

        let reading = Arc::clone(self);

        thread::spawn(move || {
            loop {
                if let Err(error) = reading.hears() {
                    eprintln!("vde-portal: no keys are heard for a screen reader for now: {error}");
                }

                reading.heard.lock().grabbing = None;
                thread::sleep(UNTIL_ANOTHER_IS_THERE);
            }
        });
    }

    fn hears(&self) -> vde_wayland::Result<()> {
        let mut reader = Reader::taken()?;

        {
            let mut heard = self.heard.lock();

            heard.grabbing = Some(reader.grabbing());
            heard.tells_the_compositor();
        }

        loop {
            for told in reader.wait()? {
                match told {
                    ForTheReader::Key(key) => self.tells(key),
                    ForTheReader::Asked => turns_the_screen_reader(),
                }
            }
        }
    }

    pub fn settled(self: &Arc<Self>, is_on: bool) {
        if std::mem::replace(&mut self.heard.lock().is_on, is_on) == is_on {
            return;
        }

        if is_on {
            self.begins();
        } else {
            self.ends();
        }
    }

    fn begins(self: &Arc<Self>) {
        let offered = block_on(async {
            self.bus
                .object_server()
                .at(AT, Monitor(Arc::clone(self)))
                .await?;
            self.bus
                .request_name_with_flags(NAME, RequestNameFlags::DO_NOT_QUEUE)
                .await
        });

        if let Err(error) = offered {
            eprintln!("vde-portal: a screen reader hears no keys: {error}");
        }

        self.says_that_one_reads(true);

        let Some(program) = (self.finds.program)() else {
            self.says_why_not(words::orca_is_not_installed());
            return;
        };

        if !(self.finds.can_speak)() {
            self.says_why_not(words::speech_is_not_installed());
        }

        match vde_programs::begin_the_screen_reader(&program, &[]) {
            Ok(program) => self.heard.lock().program = Some(program),

            Err(error) => {
                eprintln!("vde-portal: the screen reader did not start: {error}");
                self.says_why_not(words::orca_did_not_start());
            }
        }
    }

    fn ends(&self) {
        let removed = block_on(async {
            self.bus.release_name(NAME).await?;
            self.bus.object_server().remove::<Monitor, _>(AT).await
        });

        if let Err(error) = removed {
            eprintln!("vde-portal: the keys of the screen reader stay offered: {error}");
        }

        {
            let mut heard = self.heard.lock();

            heard.forgets_the_client();
            heard.ends_the_program();
        }

        self.says_that_one_reads(false);
    }

    fn says_that_one_reads(&self, is_on: bool) {
        let said = block_on(self.bus.call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(
                "org.a11y.Status",
                "ScreenReaderEnabled",
                Variant::from(is_on),
            ),
        ));

        if let Err(error) = said {
            eprintln!("vde-portal: programs do not hear of the screen reader: {error}");
        }
    }

    fn says_why_not(&self, why: &str) {
        const UNTIL_CLOSED: i32 = 0;

        let actions: [&str; 0] = [];
        let notice = (
            "VDE",
            0_u32,
            "dialog-warning",
            words::screen_reader_cannot_speak(),
            why,
            actions,
            HashMap::<&str, Variant<'_>>::new(),
            UNTIL_CLOSED,
        );
        let posted = block_on(self.bus.call_method(
            Some(SERVICE),
            SERVICE_AT,
            Some(SERVICE),
            "Notify",
            &notice,
        ));

        if let Err(error) = posted {
            eprintln!("vde-portal: {why}, and nobody was told: {error}");
        }
    }

    async fn holder_of_the_name(&self) -> Option<String> {
        let daemon = DBusProxy::new(&self.bus).await.ok()?;
        let holder = daemon
            .get_name_owner(SCREEN_READER.try_into().ok()?)
            .await
            .ok()?;

        Some(holder.to_string())
    }

    async fn forgets_who_lost_the_name(&self) {
        let holder = self.holder_of_the_name().await;
        let mut heard = self.heard.lock();

        if heard.client != holder {
            heard.forgets_the_client();
        }
    }

    fn tells(&self, key: KeyRead) {
        let Some(client) = self.heard.lock().client.clone() else {
            return;
        };

        let told = block_on(self.bus.emit_signal(
            Some(client.as_str()),
            AT,
            MONITOR,
            "KeyEvent",
            &(
                !key.is_pressed,
                key.modifiers,
                key.keysym,
                key.unichar,
                u16::try_from(key.keycode).unwrap_or_default(),
            ),
        ));

        if let Err(error) = told {
            eprintln!("vde-portal: a screen reader was not told of a key: {error}");
        }
    }

    async fn admits(&self, header: &Header<'_>) -> Option<String> {
        let sender = header.sender()?;

        if self.holder_of_the_name().await.as_deref() != Some(sender.as_str()) {
            return None;
        }

        let process = DBusProxy::new(&self.bus)
            .await
            .ok()?
            .get_connection_credentials(sender.to_owned().into())
            .await
            .ok()?
            .process_id()?;
        let is_the_screen_reader = self.finds.is_the_screen_reader;

        smol::unblock(move || is_the_screen_reader(process))
            .await
            .then(|| sender.to_string())
    }

    async fn asks(
        &self,
        header: &Header<'_>,
        change: impl FnOnce(&mut Wanted),
    ) -> zbus::fdo::Result<()> {
        let refused = || zbus::fdo::Error::AccessDenied("only a screen reader is told".to_owned());
        let Some(asker) = self.admits(header).await else {
            eprintln!("vde-portal: somebody who is no screen reader asked for the keys");
            return Err(refused());
        };

        {
            let mut heard = self.heard.lock();

            if !heard.is_on {
                return Err(refused());
            }

            if heard.client.as_ref() != Some(&asker) {
                heard.client = Some(asker);
                heard.wanted = Wanted::default();
            }

            change(&mut heard.wanted);
            heard.tells_the_compositor();
        }

        self.forgets_who_lost_the_name().await;
        Ok(())
    }
}

#[interface(name = "org.freedesktop.a11y.KeyboardMonitor")]
impl Monitor {
    async fn grab_keyboard(&self, #[zbus(header)] header: Header<'_>) -> zbus::fdo::Result<()> {
        self.0.asks(&header, |wanted| wanted.grabs_all = true).await
    }

    async fn ungrab_keyboard(&self, #[zbus(header)] header: Header<'_>) -> zbus::fdo::Result<()> {
        self.0
            .asks(&header, |wanted| wanted.grabs_all = false)
            .await
    }

    async fn watch_keyboard(&self, #[zbus(header)] header: Header<'_>) -> zbus::fdo::Result<()> {
        self.0.asks(&header, |wanted| wanted.watches = true).await
    }

    async fn unwatch_keyboard(&self, #[zbus(header)] header: Header<'_>) -> zbus::fdo::Result<()> {
        self.0.asks(&header, |wanted| wanted.watches = false).await
    }

    async fn set_key_grabs(
        &self,
        modifiers: Vec<u32>,
        keystrokes: Vec<(u32, u32)>,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<()> {
        const MOST_MODIFIERS: usize = 32;
        const MOST_STROKES: usize = 16384;

        if modifiers.len() > MOST_MODIFIERS || keystrokes.len() > MOST_STROKES {
            return Err(zbus::fdo::Error::LimitsExceeded(
                "more keys than are ever grabbed".to_owned(),
            ));
        }

        self.0
            .asks(&header, |wanted| {
                wanted.modifiers = modifiers;
                wanted.strokes = keystrokes;
            })
            .await
    }
}

fn turns_the_screen_reader() {
    let turned = Settings::change(|settings| {
        settings.ease.reads_the_screen = !settings.ease.reads_the_screen;
    });

    if let Err(error) = turned {
        eprintln!("vde-portal: the screen reader is not turned: {error}");
    }
}

#[cfg(test)]
mod tests;
