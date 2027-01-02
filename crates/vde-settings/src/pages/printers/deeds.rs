use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use vde_printing::{Chosen, For, Found, Job, Place, Printer, Printing, Service, Subject};
use vde_work::{
    PrintingErrand, PrintingTrouble, SystemErrand, SystemTrouble, UsualChoice, Verb, printing_does,
    system_does,
};

const SERVICE: &str = "cups.service";

type Helps = dyn Fn(&PrintingErrand) -> Result<(), PrintingTrouble> + Send + Sync;
type Starts = dyn Fn() -> Result<(), SystemTrouble> + Send + Sync;

#[derive(Clone)]
pub struct Door {
    pub printing: Printing,
    pub helps: Arc<Helps>,
    pub starts: Arc<Starts>,
    order: Arc<AtomicU64>,
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub number: u64,
    pub service: Service,
    pub printers: Result<Vec<Printer>, PrintingTrouble>,
    pub jobs: Vec<Job>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForMe {
    Choose(String, Chosen),
    Forget(String, Subject),
    MakeDefault(String),
    ForgetDefault,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deed {
    ForMe(ForMe),
    ForEveryone(PrintingErrand),
    TestPage { name: String, document: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Concern {
    Adding(String),
    Removing(String),
    Naming(String),
    Pausing(String),
    Taking(String),
    Default,
    Choice(String, Subject),
    MyDefault,
    MyChoice(String, Subject),
    Job(u32),
    TestPage(String),
}

impl Door {
    pub fn of_this_computer() -> Self {
        Self::through(
            Printing::at(Place::of_this_computer()),
            printing_does,
            || {
                let start = SystemErrand::Turn(Verb::Start, SERVICE.to_owned());

                system_does(start).map(drop)
            },
        )
    }

    pub fn through(
        printing: Printing,
        helps: impl Fn(&PrintingErrand) -> Result<(), PrintingTrouble> + Send + Sync + 'static,
        starts: impl Fn() -> Result<(), SystemTrouble> + Send + Sync + 'static,
    ) -> Self {
        Self {
            printing,
            helps: Arc::new(helps),
            starts: Arc::new(starts),
            order: Arc::default(),
        }
    }

    pub fn sees(&self) -> Seen {
        let number = self.order.fetch_add(1, Ordering::Relaxed) + 1;
        let service = self.printing.service();

        if service != Service::There {
            return Seen {
                number,
                service,
                printers: Ok(Vec::new()),
                jobs: Vec::new(),
            };
        }

        Seen {
            number,
            service,
            printers: self.printing.printers().map_err(PrintingTrouble::from),
            jobs: self.printing.jobs().unwrap_or_default(),
        }
    }

    pub fn looks_at_the_cables(&self) -> Vec<Found> {
        self.printing.look_at_the_cables().unwrap_or_default()
    }

    pub fn does(&self, deed: &Deed) -> Result<(), PrintingTrouble> {
        let printing = &self.printing;

        let done = match deed {
            Deed::ForEveryone(errand) => return self.does_for_everyone(errand),

            Deed::ForMe(ForMe::Choose(name, chosen)) => printing.choose(name, chosen, For::Me),
            Deed::ForMe(ForMe::Forget(name, about)) => printing.forget_my_choice(name, *about),
            Deed::ForMe(ForMe::MakeDefault(name)) => printing.make_default(name, For::Me),
            Deed::ForMe(ForMe::ForgetDefault) => printing.forget_my_default(),

            Deed::TestPage { name, document } => printing.print_test_page(name, document).map(drop),
        };

        done.map_err(PrintingTrouble::from)
    }

    fn does_for_everyone(&self, errand: &PrintingErrand) -> Result<(), PrintingTrouble> {
        match errand.done_by(&self.printing) {
            Err(PrintingTrouble::SignInNeeded) => {}
            told => return told,
        }

        (self.helps)(errand)?;

        if let PrintingErrand::Remove { name } = errand {
            self.printing.forget_what_is_gone(name)?;
        }

        Ok(())
    }
}

impl Seen {
    pub fn all(&self) -> &[Printer] {
        self.printers.as_deref().unwrap_or_default()
    }

    pub fn named(&self, name: &str) -> Option<&Printer> {
        self.all().iter().find(|printer| printer.name == name)
    }
}

impl Deed {
    pub fn concern(&self) -> Concern {
        let errand = match self {
            Self::ForMe(ForMe::Choose(name, chosen)) => {
                return Concern::MyChoice(name.clone(), chosen.subject());
            }

            Self::ForMe(ForMe::Forget(name, about)) => {
                return Concern::MyChoice(name.clone(), *about);
            }

            Self::ForMe(ForMe::MakeDefault(_) | ForMe::ForgetDefault) => return Concern::MyDefault,
            Self::TestPage { name, .. } => return Concern::TestPage(name.clone()),
            Self::ForEveryone(errand) => errand,
        };

        match errand {
            PrintingErrand::Add { address, .. } => Concern::Adding(address.clone()),
            PrintingErrand::Remove { name } => Concern::Removing(name.clone()),
            PrintingErrand::Rename { name, .. } => Concern::Naming(name.clone()),

            PrintingErrand::Pause { name } | PrintingErrand::GoOn { name } => {
                Concern::Pausing(name.clone())
            }

            PrintingErrand::TakeJobs { name, .. } => Concern::Taking(name.clone()),
            PrintingErrand::UsualForEveryone { .. } => Concern::Default,

            PrintingErrand::ChooseForEveryone { name, choice } => {
                let about = match choice {
                    UsualChoice::Paper(_) => Subject::Paper,
                    UsualChoice::Sides(_) => Subject::Sides,
                    UsualChoice::Colour(_) => Subject::Colour,
                    UsualChoice::Quality(_) => Subject::Quality,
                    UsualChoice::Tray(_) => Subject::Tray,
                };

                Concern::Choice(name.clone(), about)
            }

            PrintingErrand::CancelJob(number)
            | PrintingErrand::HoldJob(number)
            | PrintingErrand::ReleaseJob(number) => Concern::Job(*number),
        }
    }
}
