use std::{
    collections::VecDeque,
    env, fs, io,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_tether::{
    Code, Computer, Engine, Event, Phone, PublicKey, Settings, Store, Text,
    words::{Clip, Kind, Link, Word},
};
use zeroize::Zeroizing;

use crate::between::Between;

pub const LONG: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Shelf(Mutex<Option<Vec<u8>>>);

impl Store for Shelf {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().clone().map(Zeroizing::new))
    }

    fn save(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.lock() = Some(bytes.to_vec());
        Ok(())
    }
}

pub struct Side<E> {
    pub engine: E,
    pub shelf: Arc<Shelf>,
    events: Mutex<(Receiver<Event>, VecDeque<Event>)>,
}

impl<E> Side<E> {
    fn new(engine: E, shelf: Arc<Shelf>, events: Receiver<Event>) -> Self {
        Self {
            engine,
            shelf,
            events: Mutex::new((events, VecDeque::new())),
        }
    }

    pub fn waits<T>(&self, mut wanted: impl FnMut(&Event) -> Option<T>) -> T {
        self.waits_for(LONG, &mut wanted).unwrap_or_else(|| {
            panic!(
                "it never happened; instead: {:#?}",
                self.events
                    .lock()
                    .1
                    .iter()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
            )
        })
    }

    pub fn waits_for<T>(
        &self,
        patience: Duration,
        mut wanted: impl FnMut(&Event) -> Option<T>,
    ) -> Option<T> {
        let (events, before) = &mut *self.events.lock();
        let until = Instant::now() + patience;

        for at in 0..before.len() {
            if let Some(found) = wanted(&before[at]) {
                before.drain(..=at);
                return Some(found);
            }
        }

        loop {
            let event = events
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .ok()?;

            if let Some(found) = wanted(&event) {
                before.clear();
                return Some(found);
            }

            before.push_back(event);
        }
    }

    pub fn comes_near(&self) {
        self.waits(|event| matches!(event, Event::Near { .. }).then_some(()));
    }

    pub fn goes_away(&self) {
        self.waits(|event| matches!(event, Event::Away { .. }).then_some(()));
    }

    pub fn hears_link(&self) -> String {
        self.waits(|event| match event {
            Event::Told {
                word: Word::Link(link),
                ..
            } => Some(link.address.as_str().to_owned()),
            _ => None,
        })
    }
}

fn told() -> (Sender<Event>, Receiver<Event>) {
    channel()
}

pub fn settings(name: &str, kind: Kind) -> Settings {
    Settings {
        port: 0,
        is_on_the_network: false,
        places: Some(Vec::new()),
        grace: Duration::from_millis(900),
        ..Settings::new(name, kind)
    }
}

pub fn phone_with(settings: Settings) -> Side<Phone> {
    phone_from_with(Arc::default(), settings)
}

pub fn phone_from(shelf: Arc<Shelf>, name: &str) -> Side<Phone> {
    phone_from_with(shelf, settings(name, Kind::Phone))
}

fn phone_from_with(shelf: Arc<Shelf>, settings: Settings) -> Side<Phone> {
    let (teller, events) = told();
    let engine = Phone::start(
        settings,
        Arc::clone(&shelf) as _,
        Arc::new(move |event| {
            let _ = teller.send(event);
        }),
    )
    .unwrap();

    Side::new(engine, shelf, events)
}

pub fn errand_from(shelf: Arc<Shelf>, errand: u64) -> Side<Phone> {
    let (teller, events) = told();
    let engine = Phone::on_an_errand(
        errand,
        settings("Errand", Kind::Phone),
        Arc::clone(&shelf) as _,
        Arc::new(move |event| {
            let _ = teller.send(event);
        }),
    )
    .unwrap();

    Side::new(engine, shelf, events)
}

pub fn phone(name: &str) -> Side<Phone> {
    phone_from(Arc::default(), name)
}

pub fn computer_with(shelf: Arc<Shelf>, settings: Settings) -> Side<Computer> {
    let (teller, events) = told();
    let engine = Computer::start(
        settings,
        Arc::clone(&shelf) as _,
        Arc::new(move |event| {
            let _ = teller.send(event);
        }),
    )
    .unwrap();

    Side::new(engine, shelf, events)
}

pub fn computer_behind(between: &Between, name: &str) -> Side<Computer> {
    computer_again(Arc::default(), between, name)
}

pub fn computer_again(shelf: Arc<Shelf>, between: &Between, name: &str) -> Side<Computer> {
    let computer = computer_with(
        shelf,
        Settings {
            places: Some(vec![between.place()]),
            ..settings(name, Kind::Computer)
        },
    );

    between.leads_to(computer.engine.port());
    computer
}

pub fn code_of(computer: &Side<Computer>) -> Code {
    Code::read(&computer.engine.invite().unwrap().text).unwrap()
}

pub fn pair(phone: &Side<Phone>, computer: &Side<Computer>) {
    phone.engine.pair(code_of(computer));
    computer.waits(|event| matches!(event, Event::Paired { .. }).then_some(()));
    phone.waits(|event| matches!(event, Event::Paired { .. }).then_some(()));
    phone.comes_near();
    computer.comes_near();
    knows_what_is_allowed(&phone.engine, &computer.engine.key());
    knows_what_is_allowed(&computer.engine, &phone.engine.key());
}

fn knows_what_is_allowed(engine: &Engine, other: &PublicKey) {
    eventually("what is allowed is known", || {
        engine
            .known()
            .iter()
            .any(|known| known.key == *other && known.allows != vde_tether::Powers::NONE)
    });
}

pub fn eventually(what: &str, is_so: impl Fn() -> bool) {
    let until = Instant::now() + LONG;

    while !is_so() {
        assert!(Instant::now() < until, "never: {what}");

        std::thread::sleep(Duration::from_millis(5));
    }
}

pub struct Three {
    pub phone: Side<Phone>,
    pub between: Arc<Between>,
    pub computer: Side<Computer>,
}

impl Three {
    pub fn paired() -> Self {
        let between = Between::new();
        let computer = computer_behind(&between, "Desk");
        let phone = phone("Pocket");

        pair(&phone, &computer);
        Self {
            phone,
            between,
            computer,
        }
    }

    pub fn phone_tells(&self, word: impl Into<Word>) {
        self.phone
            .engine
            .tell(&self.computer.engine.key(), word)
            .unwrap();
    }

    pub fn computer_tells(&self, word: impl Into<Word>) {
        self.computer
            .engine
            .tell(&self.phone.engine.key(), word)
            .unwrap();
    }
}

pub fn link(address: impl ToString) -> Link {
    Link {
        address: Text::new(address.to_string()).unwrap(),
    }
}

pub fn clip(text: &str) -> Clip {
    Clip {
        text: Text::new(text).unwrap(),
    }
}

pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let count = COUNT.fetch_add(1, Relaxed);
        let folder = env::temp_dir().join(format!("vde-tether-suite-{}-{count}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();

        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
