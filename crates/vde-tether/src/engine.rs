mod announcing;
mod browse;
mod carrying;
mod computer;
mod dial;
mod events;
mod hub;
mod line;
mod phone;
mod pictures;
mod searching;
mod speaking;
mod transfers;
mod wires;

use std::{
    net::SocketAddr,
    ops::Deref,
    path::Path,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use parking_lot::Mutex;
use smol::{
    Executor, Timer, block_on,
    channel::{Sender, bounded, unbounded},
};

#[cfg(test)]
pub(crate) use self::announcing::service;
#[cfg(unix)]
pub use self::browse::PendingBrowse;
use self::hub::{Founded, Hub, number};
pub use self::{
    computer::Invitation,
    events::{
        CannotStart, CarryEnded, CodeEnded, Event, Listener, NotPaired, Refused, Settings, Store,
    },
    hub::Attention,
    transfers::Sending,
};
use crate::{
    carry::{Destination, IntoFolder},
    code::Code,
    coding::{Blob, Text, TooLong},
    frames::Goodbye,
    kept::{Kept, Known},
    keys::{PictureId, PublicKey, TransferId},
    powers::{Power, Powers},
    pulse::Part,
    sftp::BrowseProvider,
    shake::Seat,
    words::{LARGEST_PICTURE, Refusal, Word},
};

pub struct Engine {
    hub: Arc<Hub>,
    threads: Mutex<Option<Threads>>,
}

struct Threads {
    stop: Sender<()>,
    works: JoinHandle<()>,
    tells: JoinHandle<()>,
}

pub struct Phone(Engine);

pub struct Computer(Engine);

impl Deref for Phone {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.0
    }
}

impl Deref for Computer {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.0
    }
}

impl Phone {
    pub fn start(
        settings: Settings,
        store: Arc<dyn Store>,
        listener: Arc<dyn Listener>,
    ) -> Result<Self, CannotStart> {
        let engine = Engine::start(Part::Leads, Seat::Main, settings, store, listener)?;

        engine.hub.keeps_all();
        engine.hub.looks_around();
        Ok(Self(engine))
    }

    pub fn on_an_errand(
        settings: Settings,
        store: Arc<dyn Store>,
        listener: Arc<dyn Listener>,
    ) -> Result<Self, CannotStart> {
        let seat = Seat::Errand(number()?);
        let engine = Engine::start(Part::Leads, seat, settings, store, listener)?;

        engine.hub.looks_around();
        Ok(Self(engine))
    }

    pub fn reach(&self, computer: &PublicKey) -> Result<(), Refused> {
        if self.hub.state().known(computer).is_none() {
            return Err(Refused::Unknown);
        }

        self.hub.reaches(computer);
        Ok(())
    }

    pub fn pair(&self, code: Code) {
        self.hub.pairs(code);
    }

    pub fn call_pairing_off(&self) {
        self.hub.calls_pairing_off();
    }

    pub fn found(&self, name: &str, places: Vec<SocketAddr>) {
        self.hub.found(name, places);
    }

    pub fn lost(&self, name: &str) {
        self.hub.lost(name);
    }

    pub fn add_place(&self, computer: &PublicKey, typed: &str) -> Result<(), Refused> {
        self.hub.types_a_place(computer, typed)
    }

    pub fn set_browse_provider(&self, provider: Option<Arc<dyn BrowseProvider>>) {
        self.hub.set_browse_provider(provider);
    }
}

impl Computer {
    pub fn start(
        settings: Settings,
        store: Arc<dyn Store>,
        listener: Arc<dyn Listener>,
    ) -> Result<Self, CannotStart> {
        let engine = Engine::start(Part::Follows, Seat::Main, settings, store, listener)?;

        engine.hub.hosts()?;
        Ok(Self(engine))
    }

    pub fn port(&self) -> u16 {
        self.hub.port()
    }

    pub fn invite(&self) -> Result<Invitation, Refused> {
        self.hub.invites()
    }

    pub fn take_invitation_back(&self) {
        self.hub.ends_invitation(None, CodeEnded::TakenBack);
    }

    #[cfg(unix)]
    pub fn start_open_files(&self, phone: &PublicKey) -> Result<PendingBrowse, Refused> {
        self.hub.start_open_files(phone)
    }

    #[cfg(unix)]
    pub fn open_files(
        &self,
        phone: &PublicKey,
        timeout: Duration,
    ) -> Result<std::os::unix::net::UnixStream, Refused> {
        self.start_open_files(phone)?.wait(timeout)
    }
}

impl Engine {
    fn start(
        part: Part,
        seat: Seat,
        settings: Settings,
        store: Arc<dyn Store>,
        listener: Arc<dyn Listener>,
    ) -> Result<Self, CannotStart> {
        let kept = loaded(&*store, seat)?;
        let executor = Arc::new(Executor::new());
        let (jobs, told) = unbounded();
        let (stop, stopped) = bounded::<()>(1);

        let hub = Arc::new(Hub::new(Founded {
            part,
            seat,
            settings,
            kept,
            jobs,
            executor: Arc::downgrade(&executor),
        }));

        let tells = thread::Builder::new()
            .name("vde-tether-told".to_owned())
            .spawn(move || events::tell_all(&told, &*listener, &store))
            .map_err(CannotStart::NoThread)?;
        let works = thread::Builder::new()
            .name("vde-tether".to_owned())
            .spawn(move || {
                block_on(executor.run(async {
                    let _ = stopped.recv().await;
                }));
            })
            .map_err(CannotStart::NoThread)?;

        Ok(Self {
            hub,
            threads: Mutex::new(Some(Threads { stop, works, tells })),
        })
    }

    pub fn key(&self) -> PublicKey {
        self.hub.identity.public()
    }

    pub fn known(&self) -> Vec<Known> {
        self.hub.state().kept.others.iter().cloned().collect()
    }

    pub fn is_near(&self, other: &PublicKey) -> bool {
        self.hub
            .state()
            .ends
            .get(&(*other, self.hub.seat))
            .is_some_and(|end| end.is_near)
    }

    pub fn place_of(&self, other: &PublicKey) -> Option<SocketAddr> {
        self.hub.state().place_of(other, self.hub.seat)
    }

    pub fn rename(&self, name: &str) {
        self.hub.state().name = Text::cut(name);
        self.hub.say_who_to_all();
    }

    pub fn allow(&self, other: &PublicKey, may: Powers) -> Result<(), Refused> {
        let mut state = self.hub.state();

        let known = state.known_mut(other).ok_or(Refused::Unknown)?;

        known.may = may;

        if !may.has(Power::BrowseFiles) {
            state.browse.cancel_for(other);
        }

        self.hub.save(&state);
        self.hub.say_who(&mut state, other);
        Ok(())
    }

    pub fn forget(&self, other: &PublicKey) -> Result<(), Refused> {
        if self.hub.forget(other, Some(Goodbye::Forgets)) {
            Ok(())
        } else {
            Err(Refused::Unknown)
        }
    }

    pub fn tell(&self, other: &PublicKey, word: impl Into<Word>) -> Result<(), Refused> {
        self.hub.tell(other, word.into())?;
        self.hub.reaches(other);
        Ok(())
    }

    pub fn send(&self, other: &PublicKey, sending: Sending) -> Result<(), Refused> {
        self.hub.offer(other, sending)?;
        self.hub.reaches(other);
        Ok(())
    }

    pub fn accept(&self, transfer: TransferId, into: Box<dyn Destination>) -> Result<(), Refused> {
        self.hub.accept(transfer, into)
    }

    pub fn accept_into(&self, transfer: TransferId, folder: &Path) -> Result<(), Refused> {
        let into = IntoFolder::new(folder, transfer);

        if let Some(needed) = self.hub.bytes_offered(transfer)
            && !into.has_begun()
            && let Ok(free) = IntoFolder::room(folder)
            && free < needed
        {
            return Err(Refused::NoRoom { free, needed });
        }

        self.hub.accept(transfer, Box::new(into))
    }

    pub fn refuse(&self, transfer: TransferId, why: Refusal) -> Result<(), Refused> {
        self.hub.refuse(transfer, why)
    }

    pub fn call_off(&self, transfer: TransferId) -> Result<(), Refused> {
        self.hub.call_off(transfer)
    }

    pub fn keep_picture(&self, bytes: &[u8]) -> Result<PictureId, TooLong> {
        let bytes = Blob::<LARGEST_PICTURE>::new(bytes.to_vec())?;

        Ok(self
            .hub
            .state()
            .pictures
            .keep(Arc::from(bytes.into_bytes())))
    }

    pub fn picture(&self, picture: PictureId) -> Option<Arc<[u8]>> {
        self.hub.state().pictures.get(picture)
    }

    pub fn attend(&self, attention: Attention) {
        self.hub.attend(attention);

        if attention != Attention::Resting {
            self.look_up();
        }
    }

    pub fn look_up(&self) {
        self.hub.ask_all();
        self.hub.poke();
        self.hub.all_transfers_look_up();
    }

    pub fn stop(&self) {
        const SAYS_GOODBYE_WITHIN: Duration = Duration::from_millis(600);
        const AT_LEAST: Duration = Duration::from_millis(20);

        let Some(Threads { stop, works, tells }) = self.threads.lock().take() else {
            return;
        };

        self.hub.say_goodbye_to_all();

        block_on(smol::future::or(
            async {
                Timer::after(AT_LEAST).await;

                while self.hub.has_lines() {
                    Timer::after(AT_LEAST / 4).await;
                }
            },
            async {
                Timer::after(SAYS_GOODBYE_WITHIN).await;
            },
        ));

        drop(stop);
        joined(works);
        self.hub.tells_no_more();
        joined(tells);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn joined(thread: JoinHandle<()>) {
    if thread.thread().id() != thread::current().id() && thread.join().is_err() {
        tracing::error!("a thread of the line to phones panicked");
    }
}

fn loaded(store: &dyn Store, seat: Seat) -> Result<Kept, CannotStart> {
    if let Some(bytes) = store.load().map_err(CannotStart::NotLoaded)? {
        return Ok(Kept::read(&bytes)?);
    }

    if seat != Seat::Main {
        return Err(CannotStart::NothingKept);
    }

    let kept = Kept::by_chance()?;

    store.save(&kept.written()).map_err(CannotStart::NotSaved)?;
    Ok(kept)
}
