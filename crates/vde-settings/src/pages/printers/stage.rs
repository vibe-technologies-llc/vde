use std::{sync::Arc, thread, time::Duration};

use parking_lot::Mutex;
use vde_config::{Page, Settings};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_printing::{
    Place, Printing,
    stand_in::{
        ADD_PRINTER, Asked as AskedOfCups, CANCEL_JOB, Cups, DELETE_PRINTER, FINE, GET_DEVICES,
        GET_FILE, GET_JOBS, GET_NOTIFICATIONS, GET_PRINTERS, Network, PAUSE_PRINTER, RENEW,
        RESUME_PRINTER, SUBSCRIBE, UNSUBSCRIBE, WIRE,
    },
};
use vde_toolkit::{Offscreen, widgets::Measure};
use vde_work::{PrintingErrand, PrintingTrouble};

use super::{Asked, Door, Nearby, Printers};
use crate::{Message, SettingsApp, pictures::Drawing};

pub const STUDY: &str = "
[printer]
printer-name name Study
printer-info text Study
printer-location text By the window
printer-make-and-model text Example Jet 4000
printer-state enum 3
printer-type integer 131072
printer-is-accepting-jobs boolean true
queued-job-count integer 0
marker-names name Black | Cyan | Magenta | Yellow
marker-types keyword ink | ink | ink | ink
marker-colors name #000000 | #00FFFF | #FF00FF | #FFFF00
marker-levels integer 64 | 81 | 8 | 47
marker-low-levels integer 10 | 10 | 10 | 10
media-supported keyword iso_a4_210x297mm | iso_a5_148x210mm | na_letter_8.5x11in
media-default keyword iso_a4_210x297mm
media-ready keyword iso_a4_210x297mm
sides-supported keyword one-sided | two-sided-long-edge | two-sided-short-edge
sides-default keyword one-sided
print-color-mode-supported keyword color | monochrome
print-color-mode-default keyword color
print-quality-supported enum 3 | 4 | 5
print-quality-default enum 4
media-source-supported keyword auto | main | photo
";

pub const HALL: &str = "
[printer]
printer-name name Hall
printer-info text Hall
printer-location text First floor
printer-make-and-model text Example LaserJet 1
printer-state enum 5
printer-state-reasons keyword media-empty-error | toner-low-warning
printer-state-message text Load paper into tray 2.
printer-is-accepting-jobs boolean true
marker-names name Black
marker-types keyword toner
marker-colors name #000000
marker-levels integer 9
marker-low-levels integer 10
";

pub const ATTIC: &str = "
[printer]
printer-name name Attic
printer-info text Attic
printer-state enum 4
printer-state-reasons keyword none
printer-is-accepting-jobs boolean true
queued-job-count integer 1
";

pub const JOBS: &str = "
[job]
job-id integer 11
job-printer-uri uri ipp://localhost/printers/Study
job-name name Holiday plans.odt
job-originating-user-name name person
job-state enum 5
job-impressions integer 12
job-impressions-completed integer 3
[job]
job-id integer 12
job-printer-uri uri ipp://localhost/printers/Study
job-name name Invoice 2026-114.pdf
job-originating-user-name name anna
job-state enum 3
[job]
job-id integer 13
job-printer-uri uri ipp://localhost/printers/Study
job-state enum 4
job-hold-until keyword indefinite
";

const NOT_AUTHORIZED: u16 = 0x0403;
const LONG: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, Default)]
pub struct World {
    pub printers: String,
    pub jobs: String,
    pub devices: String,
    pub events: u32,
    pub needs_an_administrator: bool,
}

pub struct Stage {
    pub world: Arc<Mutex<World>>,
    pub cups: Cups,
    pub network: Network,
    pub helped: Arc<Mutex<Vec<PrintingErrand>>>,
    pub answers: Arc<Mutex<Option<PrintingTrouble>>>,
}

pub struct Window {
    pub shown: Offscreen<Drawing>,
}

impl World {
    pub fn having(printers: &[&str]) -> Self {
        Self {
            printers: printers.concat(),
            ..Self::default()
        }
    }

    fn changes(&mut self, asked: &AskedOfCups) {
        let name = asked
            .one("printer-uri")
            .rsplit_once('/')
            .map(|(_, name)| name.to_owned())
            .unwrap_or_default();
        let swapped = |printers: &str, from: &str, to: &str| -> String {
            printers
                .split_inclusive("[printer]")
                .map(|one| {
                    if one.contains(&format!("printer-name name {name}\n")) {
                        one.replace(from, to)
                    } else {
                        one.to_owned()
                    }
                })
                .collect()
        };

        match asked.operation {
            PAUSE_PRINTER => {
                self.printers = swapped(
                    &self.printers,
                    "printer-state enum 3",
                    "printer-state enum 5",
                );
            }

            RESUME_PRINTER => {
                self.printers = swapped(
                    &self.printers,
                    "printer-state enum 5",
                    "printer-state enum 3",
                );
            }

            DELETE_PRINTER => {
                let gone = format!("printer-name name {name}\n");

                self.printers = self
                    .printers
                    .split("[printer]")
                    .filter(|one| !one.trim().is_empty() && !one.contains(&gone))
                    .map(|one| format!("[printer]{one}"))
                    .collect();
            }

            ADD_PRINTER if !asked.one("device-uri").is_empty() => {
                self.printers.push_str(&format!(
                    "\n[printer]\nprinter-name name {name}\nprinter-info text {}\n\
                     device-uri uri {}\nprinter-state enum 3\n\
                     printer-is-accepting-jobs boolean true\n",
                    asked.one("printer-info"),
                    asked.one("device-uri"),
                ));
            }

            CANCEL_JOB => self.jobs.clear(),
            _ => {}
        }
    }

    fn answers(&mut self, asked: &AskedOfCups) -> (u16, String) {
        let is_root = asked.one("requesting-user-name") == "root";

        match asked.operation {
            GET_PRINTERS => (FINE, self.printers.clone()),
            GET_JOBS => (FINE, self.jobs.clone()),
            GET_DEVICES => (FINE, self.devices.clone()),
            SUBSCRIBE => (
                FINE,
                "[subscription]\nnotify-subscription-id integer 7".to_owned(),
            ),

            GET_NOTIFICATIONS => (
                FINE,
                (1..=self.events)
                    .map(|number| {
                        format!(
                            "[event]\nnotify-sequence-number integer {number}\n\
                             notify-subscribed-event keyword printer-state-changed\n"
                        )
                    })
                    .collect(),
            ),

            RENEW | UNSUBSCRIBE | GET_FILE => (FINE, String::new()),
            _ if self.needs_an_administrator && !is_root => (NOT_AUTHORIZED, String::new()),

            _ => {
                self.changes(asked);
                (FINE, "[job]\njob-id integer 21".to_owned())
            }
        }
    }
}

impl Stage {
    pub fn with(world: World) -> Self {
        let world = Arc::new(Mutex::new(world));
        let answers = Arc::clone(&world);

        Self {
            cups: Cups::answering(move |asked| answers.lock().answers(asked)),
            network: Network::new(),
            world,
            helped: Arc::default(),
            answers: Arc::default(),
        }
    }

    pub fn place(&self) -> Place {
        Place {
            bus: self.network.place().bus,
            ..self.cups.folder.place()
        }
    }

    pub fn door(&self) -> Door {
        self.door_at(self.place())
    }

    pub fn door_at(&self, place: Place) -> Door {
        let (helped, answers) = (Arc::clone(&self.helped), Arc::clone(&self.answers));
        let of_the_system = Printing::at(Place {
            person: Some("root".to_owned()),
            own_options: None,
            ..place.clone()
        });

        Door::through(
            Printing::at(place),
            move |errand| {
                helped.lock().push(errand.clone());

                match answers.lock().clone() {
                    Some(trouble) => Err(trouble),
                    None => errand.done_by(&of_the_system),
                }
            },
            || Ok(()),
        )
    }

    pub fn finds(&self, names: &[&str]) {
        for name in names {
            self.network.says("ItemNew", name, "_ipp._tcp", WIRE);
        }
    }

    pub fn has_found_all(&self) {
        self.network.has_told_all("_ipp._tcp");
        self.network.has_told_all("_ipps._tcp");
    }

    pub fn was_asked_by(&self, operation: u16) -> Vec<String> {
        self.cups
            .asked
            .lock()
            .iter()
            .filter(|asked| asked.operation == operation)
            .map(|asked| asked.one("requesting-user-name").to_owned())
            .collect()
    }

    pub fn waits_until_nobody_listens(&self) {
        for _ in 0..1000 {
            if self.cups.was_asked(UNSUBSCRIBE) && !self.network.is_listened_to() {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("somebody still listens");
    }
}

impl Printers {
    pub fn has_read(&self) -> bool {
        self.seen.is_some()
    }

    pub fn is_looking(&self) -> bool {
        matches!(&self.nearby, Nearby::Known(around) if around.still_looking)
    }

    pub fn has_an_own_choice(&self) -> bool {
        self.seen.as_ref().is_some_and(|seen| {
            seen.all()
                .iter()
                .any(|printer| printer.choices.sides.mine.is_some())
        })
    }

    pub fn offers(&self) -> usize {
        self.offered().len()
    }
}

impl Window {
    pub fn open(door: Door) -> Self {
        Self::sized(
            door,
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
            (1060, 1600),
        )
    }

    pub fn sized(
        door: Door,
        settings: &Settings,
        measure: Measure,
        (wide, tall): (u32, u32),
    ) -> Self {
        let app = SettingsApp {
            settings: settings.clone(),
            printers: Printers::through(door),
            ..SettingsApp::default()
        };
        let mut shown = Offscreen::of(Drawing(app), settings, measure);

        shown.is_sized(wide, tall);
        shown.says(Message::Turn(Page::Printers));

        Self { shown }
    }

    pub fn page(&self) -> &Printers {
        &self.shown.app().0.printers
    }

    pub fn reads(&mut self) -> String {
        self.shown.reads_aloud().join("\n")
    }

    pub fn says(&mut self, asked: Asked) {
        self.shown.says(Message::Printers(asked));
    }

    pub fn until(&mut self, what: &str, is_so: impl Fn(&Printers) -> bool) {
        for _ in 0..1000 {
            self.shown.hears_what_is_posted();

            if is_so(self.page()) {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("{what} never came to be");
    }

    pub fn until_it_says(&mut self, words: &str) {
        for _ in 0..1000 {
            self.shown.hears_what_is_posted();

            if self.reads().contains(words) {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("{words:?} is not in {}", self.reads());
    }

    pub fn types(&mut self, key: Key) {
        self.shown.types(&KeyEvent::pressed(key, Modifiers::NONE));
    }

    pub fn goes_by_keys_to(&mut self, name: &str) {
        const STEPS: usize = 300;
        const LAST: &str = "Sidebar edge";

        let mut way = Modifiers::NONE;

        for _ in 0..STEPS {
            let focused = self.shown.name_of_the_focused();

            if focused.as_deref() == Some(name) {
                return;
            }

            if focused.as_deref() == Some(LAST) {
                way = Modifiers::SHIFT;
            }

            self.shown.types(&KeyEvent::pressed(Key::Tab, way));
        }

        panic!("the keys do not come to {name:?} in {}", self.reads());
    }

    pub fn presses(&mut self, name: &str) {
        self.goes_by_keys_to(name);
        self.types(Key::Enter);
    }

    pub fn is_walked_through(&mut self) {
        self.goes_by_keys_to("Search settings");

        let walked = self.shown.walks_by_keys();

        assert!(walked.stops > 20, "{walked:#?}");
        assert_eq!(walked.nameless, Vec::<String>::new());
        assert_eq!(walked.unreached, Vec::<String>::new());
    }

    pub fn rests(&mut self) {
        self.until("rest", |page| page.waiting.is_empty());
    }
}
