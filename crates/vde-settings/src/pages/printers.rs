mod deeds;
mod one;
mod said;
#[cfg(test)]
pub mod stage;
#[cfg(test)]
mod tests;
mod top;

use std::{
    mem,
    sync::mpsc::{Sender, channel},
    thread,
};

use vde_printing::{
    Address, Around, Chosen, Found, Listening, Printer, Reached, Service, Told, fitting_name,
    is_plain_text,
};
use vde_toolkit::{Desk, Element, Post, Tone, in_a_card, widgets::Question};
use vde_words::common;
use vde_work::{LONGEST_PRINTER_TEXT, PrintingErrand, PrintingTrouble, SystemTrouble, UsualChoice};

use self::deeds::Concern;
pub use self::deeds::{Deed, Door, ForMe, Seen};
use crate::{Message, sheet::Sheet, words};

#[derive(Clone, Debug)]
pub enum Asked {
    Seen(Box<Seen>),
    Around(Around),
    NotLooked,
    AtTheCables(Vec<Found>),
    ReadAgain,
    Open(String),
    Back,
    Add(Box<Found>),
    UnfoldTheAddress,
    TypeAddress(String),
    TypeNameOfTheAddress(String),
    AddByAddress,
    TypeName(String),
    KeepName,
    AskToRemove,
    UnfoldForEveryone,
    Do(Box<Deed>),
    Done(Box<Done>),
    Start,
    Started(Result<(), SystemTrouble>, Box<Seen>),
}

#[derive(Clone, Debug)]
pub struct Done {
    turn: u64,
    deed: Deed,
    how: Result<(), PrintingTrouble>,
    seen: Seen,
}

#[derive(Debug, Default)]
struct ByAddress {
    is_open: bool,
    address: String,
    name: String,
    failed: Option<&'static str>,
}

#[derive(Debug, Default)]
enum Nearby {
    #[default]
    NotYet,
    Known(Around),
    NotLooked,
}

#[derive(Debug)]
struct Waiting {
    turn: u64,
    deed: Deed,
}

#[derive(Default)]
pub struct Printers {
    door: Option<Door>,
    is_in_sight: bool,
    seen: Option<Box<Seen>>,
    nearby: Nearby,
    at_the_cables: Vec<Found>,
    has_looked_at_the_cables: bool,
    news: Option<Listening>,
    looking: Option<Listening>,
    for_me: Option<Sender<Waiting>>,
    turns: u64,
    waiting: Vec<Waiting>,
    open: Option<String>,
    typed_name: Option<String>,
    shows_everyone: bool,
    by_address: ByAddress,
    is_starting: bool,
}

fn message(asked: Asked) -> Message {
    Message::Printers(asked)
}

fn does(deed: Deed) -> Message {
    message(Asked::Do(Box::new(deed)))
}

fn for_everyone(errand: PrintingErrand) -> Message {
    does(Deed::ForEveryone(errand))
}

fn fitted(text: &str) -> String {
    let mut fitted = String::new();

    for letter in text.trim().chars() {
        if fitted.len() + letter.len_utf8() > LONGEST_PRINTER_TEXT {
            break;
        }

        fitted.push(letter);
    }

    fitted.trim_end().to_owned()
}

impl Printers {
    pub fn of_this_computer() -> Self {
        Self::through(Door::of_this_computer())
    }

    pub fn through(door: Door) -> Self {
        Self {
            door: Some(door),
            ..Self::default()
        }
    }

    pub fn leave(&mut self) {
        self.open = None;
        self.typed_name = None;
        self.shows_everyone = false;
        self.by_address = ByAddress::default();
        self.has_looked_at_the_cables = false;
    }

    pub fn turn_to(&mut self, is_in_sight: bool, post: &Post<Message>) {
        self.is_in_sight = is_in_sight;
        self.listen(post);
    }

    pub fn depth(&self) -> &'static str {
        if self.opened().is_some() {
            "printer"
        } else {
            ""
        }
    }

    pub fn goes_back(&self) -> Option<Message> {
        self.opened().map(|_| message(Asked::Back))
    }

    fn opened(&self) -> Option<&Printer> {
        self.seen.as_ref()?.named(self.open.as_deref()?)
    }

    fn awaited(&self, concern: &Concern) -> Option<&Deed> {
        self.waiting
            .iter()
            .map(|waiting| &waiting.deed)
            .find(|deed| deed.concern() == *concern)
    }

    fn listen(&mut self, post: &Post<Message>) {
        let Some(door) = self.door.clone().filter(|_| self.is_in_sight) else {
            self.news = None;
            self.looking = None;
            return;
        };

        if self.news.is_none() {
            reads(&door, post);
            self.news = Some(hears(&door, post));
        }

        let is_there = self
            .seen
            .as_ref()
            .is_some_and(|seen| seen.service == Service::There);

        if !is_there || self.open.is_some() {
            self.looking = None;
        } else if self.looking.is_none() {
            self.looking = Some(looks(&door, post));

            if !mem::replace(&mut self.has_looked_at_the_cables, true) {
                let post = post.clone();

                thread::spawn(move || {
                    post.send(message(Asked::AtTheCables(door.looks_at_the_cables())))
                });
            }
        }
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Seen(seen) => self.sees(seen),
            Asked::Around(around) => self.sees_around(around),
            Asked::NotLooked => self.nearby = Nearby::NotLooked,
            Asked::AtTheCables(found) => self.at_the_cables = found,

            Asked::ReadAgain => {
                if let Some(door) = &self.door {
                    reads(door, &desk.post());
                }
            }

            Asked::Open(name) => {
                self.open = Some(name);
                self.typed_name = None;
                self.shows_everyone = false;
            }

            Asked::Back => {
                self.open = None;
                self.typed_name = None;
            }

            Asked::Add(found) => self.add(&found, desk),

            Asked::UnfoldTheAddress => {
                self.by_address = ByAddress {
                    is_open: !self.by_address.is_open,
                    ..ByAddress::default()
                };
            }

            Asked::TypeAddress(address) => {
                self.by_address.address = address;
                self.by_address.failed = None;
            }

            Asked::TypeNameOfTheAddress(name) => self.by_address.name = name,
            Asked::AddByAddress => self.add_by_address(desk),
            Asked::TypeName(name) => self.typed_name = Some(name),

            Asked::KeepName => {
                if let Some(errand) = self.renaming() {
                    self.does(Deed::ForEveryone(errand), desk);
                }
            }

            Asked::AskToRemove => {
                if let Some(printer) = self.opened() {
                    desk.ask(question_before_removing(printer));
                }
            }

            Asked::UnfoldForEveryone => self.shows_everyone = !self.shows_everyone,
            Asked::Do(deed) => self.does(*deed, desk),
            Asked::Done(done) => self.hears_of(*done, desk),
            Asked::Start => self.start(&desk.post()),

            Asked::Started(how, seen) => {
                self.is_starting = false;
                self.sees(seen);

                match how {
                    Ok(()) | Err(SystemTrouble::Dismissed) => {}

                    Err(trouble) => {
                        eprintln!("vde-settings: the print service was not started: {trouble}");
                        desk.say(words::printers_not_started());
                    }
                }
            }
        }

        self.listen(&desk.post());
    }

    fn sees(&mut self, seen: Box<Seen>) {
        if self
            .seen
            .as_ref()
            .is_some_and(|known| known.number > seen.number)
        {
            return;
        }

        self.seen = Some(seen);

        if self.opened().is_none() {
            self.open = None;
            self.typed_name = None;
        }
    }

    fn sees_around(&mut self, around: Around) {
        match &mut self.nearby {
            Nearby::Known(known)
                if around.still_looking && known.printers.len() > around.printers.len() =>
            {
                known.still_looking = true;
            }

            nearby => *nearby = Nearby::Known(around),
        }
    }

    fn offered(&self) -> Vec<&Found> {
        let around = match &self.nearby {
            Nearby::Known(around) => around.printers.as_slice(),
            Nearby::NotYet | Nearby::NotLooked => &[],
        };

        let is_the_same = |one: &Found, other: &Found| {
            let names = |found: &Found| [Some(found.called.clone()), found.model.clone()];

            names(one)
                .iter()
                .flatten()
                .any(|name| names(other).iter().flatten().any(|known| known == name))
        };
        let at_the_cables = self.at_the_cables.iter().filter(|found| {
            found.reached == Reached::ByCable
                && !found.works_without_a_driver
                && !around.iter().any(|known| is_the_same(known, found))
        });

        let added = self.seen.as_ref().map_or(&[][..], |seen| seen.all());
        let mut all: Vec<&Found> = around
            .iter()
            .chain(at_the_cables)
            .filter(|found| !added.iter().any(|printer| found.is(printer)))
            .collect();

        all.sort_by_key(|found| !found.works_without_a_driver);
        all
    }

    fn free_name(&self, called: &str) -> String {
        let known = self.seen.as_ref().map_or(&[][..], |seen| seen.all());
        let on_their_way = self
            .waiting
            .iter()
            .filter_map(|waiting| match &waiting.deed {
                Deed::ForEveryone(PrintingErrand::Add { name, .. }) => Some(name.clone()),
                _ => None,
            });

        let taken: Vec<String> = known
            .iter()
            .map(|printer| printer.name.clone())
            .chain(on_their_way)
            .collect();

        fitting_name(called, &taken)
    }

    fn adds(&mut self, called: &str, place: &str, address: &Address, desk: &mut Desk<Message>) {
        let called = match fitted(called) {
            called if called.is_empty() => words::printers_unnamed().to_owned(),
            called => called,
        };

        self.does(
            Deed::ForEveryone(PrintingErrand::Add {
                name: self.free_name(&called),
                called,
                place: fitted(place),
                address: address.to_string(),
            }),
            desk,
        );
    }

    fn add(&mut self, found: &Found, desk: &mut Desk<Message>) {
        if found.works_without_a_driver {
            let place = found.place.as_deref().unwrap_or_default();

            self.adds(&found.called, place, &found.address, desk);
        }
    }

    fn add_by_address(&mut self, desk: &mut Desk<Message>) {
        let Some(address) = Address::typed(&self.by_address.address) else {
            self.by_address.failed = Some(words::printers_address_wrong());
            return;
        };
        let called = self.by_address.name.clone();

        self.by_address.failed = None;
        self.adds(&called, "", &address, desk);
    }

    fn is_adding_by_address(&self) -> bool {
        Address::typed(&self.by_address.address).is_some_and(|address| {
            self.awaited(&Concern::Adding(address.to_string()))
                .is_some()
        })
    }

    fn renaming(&self) -> Option<PrintingErrand> {
        let printer = self.opened()?;
        let called = self.typed_name.as_deref()?.trim();

        let fits = !called.is_empty()
            && called != printer.called
            && called.len() <= LONGEST_PRINTER_TEXT
            && is_plain_text(called);

        fits.then(|| PrintingErrand::Rename {
            name: printer.name.clone(),
            called: called.to_owned(),
        })
    }

    fn start(&mut self, post: &Post<Message>) {
        let Some(door) = self.door.clone().filter(|_| !self.is_starting) else {
            return;
        };
        let post = post.clone();

        self.is_starting = true;

        thread::spawn(move || {
            let how = (door.starts)();

            post.send(message(Asked::Started(how, Box::new(door.sees()))))
        });
    }

    fn does(&mut self, deed: Deed, desk: &mut Desk<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };
        let concern = deed.concern();
        let is_for_me = matches!(deed, Deed::ForMe(_));

        if !is_for_me && self.awaited(&concern).is_some() {
            return;
        }

        self.turns += 1;

        let turn = self.turns;
        let post = desk.post();
        let asked = Waiting {
            turn,
            deed: deed.clone(),
        };

        self.waiting
            .retain(|waiting| waiting.deed.concern() != concern);
        self.waiting.push(Waiting { turn, deed });

        if is_for_me {
            let in_order = self.for_me.get_or_insert_with(|| {
                let (sender, asked) = channel();

                thread::spawn(move || {
                    for waiting in asked {
                        post.send(done(&door, waiting));
                    }
                });
                sender
            });

            let _ = in_order.send(asked);
        } else {
            thread::spawn(move || post.send(done(&door, asked)));
        }
    }

    fn hears_of(&mut self, done: Done, desk: &mut Desk<Message>) {
        let Done {
            turn,
            deed,
            how,
            seen,
        } = done;
        let concern = deed.concern();
        let was_by_address = match &concern {
            Concern::Adding(address) => Address::typed(&self.by_address.address)
                .is_some_and(|typed| self.by_address.is_open && typed.to_string() == *address),
            _ => false,
        };

        self.waiting.retain(|waiting| waiting.turn != turn);
        self.sees(Box::new(seen));

        let Err(trouble) = how else {
            if was_by_address {
                self.by_address = ByAddress::default();
            }

            if matches!(concern, Concern::Naming(_)) {
                self.typed_name = None;
            }

            return;
        };

        eprintln!("vde-settings: {concern:?} was not done: {trouble}");

        match said::failed(&trouble) {
            Some(why) if was_by_address => self.by_address.failed = Some(why),
            Some(why) => desk.say(why),
            None => {}
        }
    }
}

fn reads(door: &Door, post: &Post<Message>) {
    let (door, post) = (door.clone(), post.clone());

    thread::spawn(move || post.send(message(Asked::Seen(Box::new(door.sees())))));
}

fn hears(door: &Door, post: &Post<Message>) -> Listening {
    let (reads, post) = (door.clone(), post.clone());

    door.printing
        .news(move |_| post.send(message(Asked::Seen(Box::new(reads.sees())))))
}

fn looks(door: &Door, post: &Post<Message>) -> Listening {
    let post = post.clone();

    door.printing.look_around(move |told| {
        post.send(message(match told {
            Told::Now(around) => Asked::Around(around),
            Told::Ended(_) => Asked::NotLooked,
        }))
    })
}

fn done(door: &Door, Waiting { turn, deed }: Waiting) -> Message {
    let how = door.does(&deed);
    let seen = door.sees();

    message(Asked::Done(Box::new(Done {
        turn,
        deed,
        how,
        seen,
    })))
}

fn question_before_removing(printer: &Printer) -> Question<Message> {
    Question::new(
        words::printers_remove_ask(said::shortened(&printer.called)),
        words::printers_remove_about().to_owned(),
        words::printers_remove(),
        for_everyone(PrintingErrand::Remove {
            name: printer.name.clone(),
        }),
    )
    .or(common::cancel())
    .deletes()
}

pub fn fill(sheet: &mut Sheet, page: &Printers, is_narrow: bool) {
    match page.opened() {
        Some(printer) => one::fill(sheet, page, printer, is_narrow),
        None => top::fill(sheet, page),
    }
}

pub fn head(page: &Printers) -> Option<Element<Message>> {
    let printer = page.opened()?;
    let is_removed = page
        .awaited(&Concern::Removing(printer.name.clone()))
        .is_some();

    let remove = in_a_card::button(
        "remove the printer",
        if is_removed {
            words::printers_removing()
        } else {
            words::printers_remove()
        },
        (Tone::Danger, None),
        (!is_removed).then(|| message(Asked::AskToRemove)),
    );

    Some(in_a_card::back_head(
        message(Asked::Back),
        words::printers_back(),
        &printer.called,
        Some(remove),
    ))
}

fn chosen_for_everyone(name: &str, chosen: &Chosen) -> Deed {
    Deed::ForEveryone(PrintingErrand::ChooseForEveryone {
        name: name.to_owned(),
        choice: UsualChoice::from(chosen),
    })
}
