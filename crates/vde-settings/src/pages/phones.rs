mod deeds;
mod one;
mod said;
#[cfg(test)]
pub mod stage;
#[cfg(test)]
mod tests;
mod top;

use std::{path::PathBuf, thread};

use vde_core::{Picture, Secret};
use vde_phones_client::{Device, DeviceKey, State, Watching};
use vde_toolkit::{Desk, Element, Post, Tone, in_a_card, widgets::Question};
use vde_words::common;

use self::deeds::Concern;
pub use self::deeds::{Deed, Door, Seen, Trouble};
use crate::{Message, pages::networks::qr, sheet::Sheet, words};

#[derive(Clone, Debug)]
pub enum Asked {
    Seen(Box<Seen>),
    ReadAgain,
    Open(DeviceKey),
    Back,
    CopyCode,
    ChooseFiles(DeviceKey),
    ChosenFiles(DeviceKey, Vec<PathBuf>),
    TypeName(String),
    KeepName,
    AskToRemove,
    Do(Box<Deed>),
    Done(Box<Done>),
}

#[derive(Clone, Debug)]
pub struct Done {
    turn: u64,
    deed: Deed,
    how: Result<(), Trouble>,
    seen: Seen,
}

#[derive(Debug)]
struct Waiting {
    turn: u64,
    deed: Deed,
}

#[derive(Default)]
pub struct Phones {
    door: Option<Door>,
    is_in_sight: bool,
    seen: Option<Box<Seen>>,
    watching: Option<Watching>,
    turns: u64,
    waiting: Vec<Waiting>,
    open: Option<DeviceKey>,
    typed_name: Option<String>,
    qr_for: Option<String>,
    qr_picture: Option<Picture>,
    copied_code: bool,
    just_copied: bool,
}

fn message(asked: Asked) -> Message {
    Message::Phones(asked)
}

fn does(deed: Deed) -> Message {
    message(Asked::Do(Box::new(deed)))
}

impl Phones {
    pub fn of_this_computer() -> Self {
        Self::through(Door::of_this_computer())
    }

    pub fn through(door: Door) -> Self {
        Self {
            door: Some(door),
            ..Self::default()
        }
    }

    pub fn leave(&mut self, desk: &mut Desk<Message>) {
        self.open = None;
        self.typed_name = None;
        self.clear_copied_secret(desk);
    }

    pub fn turn_to(&mut self, is_in_sight: bool, post: &Post<Message>) {
        self.is_in_sight = is_in_sight;
        self.listen(post);
    }

    pub fn depth(&self) -> &'static str {
        if self.opened().is_some() {
            "device"
        } else {
            ""
        }
    }

    pub fn goes_back(&self) -> Option<Message> {
        self.opened().map(|_| message(Asked::Back))
    }

    fn state(&self) -> Option<&State> {
        self.seen.as_ref()?.state.as_ref().ok()
    }

    fn opened(&self) -> Option<(&State, &Device)> {
        let state = self.state()?;
        let open = self.open?;

        let device = state.devices.iter().find(|device| device.key == open)?;

        Some((state, device))
    }

    fn awaited(&self, concern: &Concern) -> Option<&Deed> {
        self.waiting
            .iter()
            .map(|waiting| &waiting.deed)
            .find(|deed| deed.concern() == *concern)
    }

    fn listen(&mut self, post: &Post<Message>) {
        let Some(door) = self.door.clone().filter(|_| self.is_in_sight) else {
            self.watching = None;
            return;
        };

        if self.watching.is_none() {
            reads(&door, post);

            let watch_door = door.clone();
            let watch_post = post.clone();

            self.watching = door.watch(move |state| {
                let seen = Seen {
                    number: watch_door.next_number(),
                    state: Ok(state),
                };

                watch_post.send(message(Asked::Seen(Box::new(seen))));
            });
        }
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Seen(seen) => {
                self.sees(seen, desk);
                return;
            }

            Asked::ReadAgain => {
                self.watching = None;

                if let Some(door) = &self.door {
                    reads(door, &desk.post());
                }
            }

            Asked::Open(device) => {
                self.open = Some(device);
                self.typed_name = None;
            }

            Asked::Back => {
                self.open = None;
                self.typed_name = None;
            }

            Asked::CopyCode => {
                if let Some(code) = self.state().and_then(|state| state.code.as_ref()) {
                    desk.copy_a_secret(Secret::of(&code.text));
                    self.copied_code = true;
                    self.just_copied = true;
                }
            }

            Asked::ChooseFiles(device) => self.choose_files(device, desk),

            Asked::ChosenFiles(device, paths) => {
                if !paths.is_empty() {
                    self.does(Deed::SendFiles { device, paths }, desk);
                }
            }

            Asked::TypeName(name) => self.typed_name = Some(name),

            Asked::KeepName => {
                if let Some(deed) = self.renaming() {
                    self.does(deed, desk);
                }
            }

            Asked::AskToRemove => {
                if let Some((_, device)) = self.opened() {
                    desk.ask(question_before_removing(device));
                }
            }

            Asked::Do(deed) => {
                if matches!(*deed, Deed::EndCode) {
                    self.clear_copied_secret(desk);
                }

                self.does(*deed, desk);
            }

            Asked::Done(done) => self.hears_of(*done, desk),
        }

        self.listen(&desk.post());
    }

    fn clear_copied_secret(&mut self, desk: &mut Desk<Message>) {
        if std::mem::take(&mut self.copied_code) {
            desk.take_back_the_secret();
        }

        self.just_copied = false;
    }

    fn sees(&mut self, seen: Box<Seen>, desk: &mut Desk<Message>) {
        if self
            .seen
            .as_ref()
            .is_some_and(|known| known.number > seen.number)
        {
            return;
        }

        let next_code = seen
            .state
            .as_ref()
            .ok()
            .and_then(|state| state.code.as_ref().map(|code| code.text.clone()));

        if next_code != self.qr_for {
            if self.qr_for.is_some() {
                self.clear_copied_secret(desk);
            }

            self.qr_picture = next_code
                .as_deref()
                .and_then(|text| qr::drawn(&Secret::of(text)));
            self.qr_for = next_code;
        }

        self.seen = Some(seen);

        if self.opened().is_none() {
            self.open = None;
            self.typed_name = None;
        }
    }

    fn renaming(&self) -> Option<Deed> {
        let (_, device) = self.opened()?;
        let typed = self.typed_name.as_deref()?;
        let cleaned = said::clean_shown(typed, 64);
        let current = said::clean_shown(&device.name, 64);

        (!cleaned.is_empty() && cleaned != current).then_some(Deed::Rename {
            device: device.key,
            name: cleaned,
        })
    }

    fn choose_files(&self, device: DeviceKey, desk: &Desk<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(paths) = door.pick_files(post.name_of_the_window())
                && !paths.is_empty()
            {
                post.send(message(Asked::ChosenFiles(device, paths)));
            }
        });
    }

    fn does(&mut self, deed: Deed, desk: &mut Desk<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };
        let concern = deed.concern();

        if self.awaited(&concern).is_some() {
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

        thread::spawn(move || post.send(done(&door, asked)));
    }

    fn hears_of(&mut self, done: Done, desk: &mut Desk<Message>) {
        let Done {
            turn,
            deed,
            how,
            seen,
        } = done;
        let concern = deed.concern();

        self.waiting.retain(|waiting| waiting.turn != turn);
        self.sees(Box::new(seen), desk);

        match how {
            Ok(()) => {
                if matches!(concern, Concern::Naming(_)) {
                    self.typed_name = None;
                }
            }

            Err(trouble) => {
                eprintln!("vde-settings: {concern:?} failed: {trouble:?}");
                desk.say(said::failed(&trouble));
            }
        }
    }
}

fn reads(door: &Door, post: &Post<Message>) {
    let (door, post) = (door.clone(), post.clone());

    thread::spawn(move || post.send(message(Asked::Seen(Box::new(door.sees())))));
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

fn question_before_removing(device: &Device) -> Question<Message> {
    Question::new(
        words::phones_remove_ask(said::shortened(&device.name)),
        words::phones_remove_about().to_owned(),
        words::phones_remove(),
        does(Deed::Forget(device.key)),
    )
    .or(common::cancel())
    .deletes()
}

pub fn fill(sheet: &mut Sheet, page: &Phones, is_narrow: bool) {
    match page.opened() {
        Some((state, device)) => one::fill(sheet, page, state, device, is_narrow),
        None => top::fill(sheet, page, is_narrow),
    }
}

pub fn head(page: &Phones) -> Option<Element<Message>> {
    let (_, device) = page.opened()?;
    let is_removed = page.awaited(&Concern::Removing(device.key)).is_some();
    let remove = in_a_card::button(
        "remove device",
        if is_removed {
            words::phones_removing()
        } else {
            words::phones_remove()
        },
        (Tone::Danger, None),
        (!is_removed).then(|| message(Asked::AskToRemove)),
    );

    Some(in_a_card::back_head(
        message(Asked::Back),
        words::phones_back(),
        said::clean_shown(&device.name, 64),
        Some(remove),
    ))
}
