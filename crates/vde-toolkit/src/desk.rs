use std::{
    fmt,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

use vde_core::{Edge, Picture, Secret};
use vde_wayland::{Files, Nameplate, Sides, Waker};
use vde_widgets::{Entry, Question};

use crate::{
    element::Look,
    face::Lifted,
    house::{Door, RoomKey},
    picking::Carried,
};

#[derive(Clone)]
pub struct DeferredCarry {
    pub make: Arc<dyn Fn() -> Vec<PathBuf> + Send + Sync>,
    pub seen: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Copy(String),
    CopyFiles(Files),
    ForgetTheCut,
    LeaveCut(Vec<PathBuf>),
    Carry(Carried),
    CarryLater(DeferredCarry),
    CarryACard(String, Edge),
    CarryText(String),
    Paste,
    CopySecret(Secret),
    CopyAPicture(Arc<[u8]>),
    TakeBackTheSecret,
    CopyPrimary(String),
    PastePrimary,
    PasteFiles,
    Close,
    Move,
    Resize(Sides),
    Minimize,
    Maximize,
    ShowTheMenu,
    ComeForward(String),
    CarryATab(Lifted),
    RaiseAnother(RoomKey),
    FillTheScreen(bool),
    TakeTheKeys(bool),
    Stay(bool),
    Announce(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fitted {
    pub skips: usize,
    pub text: String,
}

pub(crate) type Fits = Box<dyn FnOnce(&str, &str) -> Fitted>;

pub(crate) enum Put {
    Text(String),
    Fitted(Fits),
    Erasure,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Keys {
    #[default]
    Nowhere,
    Area(String),
    Field(String),
    Elsewhere,
}

#[derive(Debug)]
pub struct Post<M> {
    sender: Sender<M>,
    waker: Option<Waker>,
    nameplate: Nameplate,
}

#[derive(Debug)]
pub struct Offered<M> {
    pub menu: Vec<Vec<Entry<M>>>,
    pub at: Option<(i32, i32)>,
    pub is_only_a_submenu: bool,
}

#[derive(Debug)]
pub(crate) enum Looks<M> {
    As(Look),
    Aside { by: (f32, f32), otherwise: M },
}

#[derive(Debug)]
pub struct Desk<M> {
    pub(crate) wishes: Vec<Wish>,
    pub(crate) said: Option<String>,
    pub(crate) asked: Option<Question<M>>,
    pub(crate) offered: Option<Offered<M>>,
    pub(crate) shows_the_commands: bool,
    pub(crate) shows_the_about: bool,
    pub(crate) has_new_pictures: bool,
    pub(crate) has_other_commands: bool,
    pub(crate) leaves_the_leaf: bool,
    pub(crate) is_taken_away: bool,
    pub(crate) answers_a_press: bool,
    pub(crate) raises: Option<&'static str>,
    pub(crate) wanted: Option<Keys>,
    pub(crate) brings_into_view: Option<String>,
    pub(crate) looks: Vec<(String, Looks<M>)>,
    pub(crate) keys: Keys,
    pub(crate) is_marked: bool,
    pub(crate) is_covered: bool,
    pub(crate) put_into: Option<(String, Put)>,
    pub(crate) posted: Receiver<M>,
    post: Post<M>,
    adapter: Option<String>,
    driver: Option<String>,
    pub(crate) door: Option<Door>,
}

impl fmt::Debug for DeferredCarry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeferredCarry")
            .field("seen", &self.seen)
            .finish()
    }
}

impl fmt::Debug for Put {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => formatter.debug_tuple("Text").field(text).finish(),
            Self::Fitted(_) => formatter.debug_struct("Fitted").finish_non_exhaustive(),
            Self::Erasure => formatter.write_str("Erasure"),
        }
    }
}

impl PartialEq for DeferredCarry {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.make, &other.make) && self.seen == other.seen
    }
}

impl<M> Clone for Post<M> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            waker: self.waker.clone(),
            nameplate: self.nameplate.clone(),
        }
    }
}

impl<M> Post<M> {
    pub fn send(&self, message: M) -> bool {
        let is_heard = self.sender.send(message).is_ok();

        if is_heard && let Some(waker) = &self.waker {
            waker.wake();
        }

        is_heard
    }

    pub fn name_of_the_window(&self) -> Option<String> {
        self.nameplate.name()
    }
}

impl<M> Default for Desk<M> {
    fn default() -> Self {
        Self::woken_by(None)
    }
}

impl<M> Desk<M> {
    pub(crate) fn woken_by(waker: Option<Waker>) -> Self {
        let (sender, posted) = channel();

        Self {
            wishes: Vec::new(),
            said: None,
            asked: None,
            offered: None,
            shows_the_commands: false,
            shows_the_about: false,
            has_new_pictures: false,
            has_other_commands: false,
            leaves_the_leaf: false,
            is_taken_away: false,
            answers_a_press: false,
            raises: None,
            wanted: None,
            brings_into_view: None,
            looks: Vec::new(),
            keys: Keys::Nowhere,
            is_marked: false,
            is_covered: false,
            put_into: None,
            posted,
            post: Post {
                sender,
                waker,
                nameplate: Nameplate::default(),
            },
            adapter: None,
            driver: None,
            door: None,
        }
    }

    pub(crate) fn with_adapter(mut self, adapter: String, driver: String) -> Self {
        self.adapter = Some(adapter);
        self.driver = Some(driver);
        self
    }

    pub(crate) fn with_nameplate(mut self, nameplate: Nameplate) -> Self {
        self.post.nameplate = nameplate;
        self
    }

    pub(crate) fn with_door(mut self, door: Option<Door>) -> Self {
        self.door = door;
        self
    }

    pub fn door(&self) -> Option<&Door> {
        self.door.as_ref()
    }

    pub fn adapter(&self) -> Option<&str> {
        self.adapter.as_deref()
    }

    pub fn driver(&self) -> Option<&str> {
        self.driver.as_deref()
    }

    pub const fn has_marked_text(&self) -> bool {
        self.is_marked
    }

    pub const fn has_a_dialog(&self) -> bool {
        self.is_covered
    }

    pub fn takes_the_keys(&mut self, wanted: bool) {
        self.wishes.push(Wish::TakeTheKeys(wanted));
    }

    pub fn stays(&mut self, wanted: bool) {
        self.wishes.push(Wish::Stay(wanted));
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.said = Some(as_a_sentence(text.into()));
    }

    pub fn ask(&mut self, question: Question<M>) {
        self.asked = Some(question);
    }

    pub fn offer(&mut self, menu: Vec<Vec<Entry<M>>>) {
        self.offered = Some(Offered {
            menu,
            at: None,
            is_only_a_submenu: false,
        });
    }

    pub fn offer_at(&mut self, menu: Vec<Vec<Entry<M>>>, at: (i32, i32)) {
        self.offered = Some(Offered {
            menu,
            at: Some(at),
            is_only_a_submenu: false,
        });
    }

    pub fn offer_as_a_submenu(&mut self, menu: Vec<Vec<Entry<M>>>) {
        self.offered = Some(Offered {
            menu,
            at: None,
            is_only_a_submenu: true,
        });
    }

    pub fn announce(&mut self, words: impl Into<String>) {
        self.wishes.push(Wish::Announce(words.into()));
    }

    pub fn copy_files(&mut self, files: Files) {
        self.wishes.push(Wish::CopyFiles(files));
    }

    pub fn carry(&mut self, carried: Carried) {
        self.wishes.push(Wish::Carry(carried));
    }

    pub fn carry_files_later(
        &mut self,
        make: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static,
        seen: Option<Picture>,
    ) {
        self.wishes.push(Wish::CarryLater(DeferredCarry {
            make: Arc::new(make),
            seen,
        }));
    }

    pub fn paste_files(&mut self) {
        self.wishes.push(Wish::PasteFiles);
    }

    pub fn forget_the_cut(&mut self) {
        self.wishes.push(Wish::ForgetTheCut);
    }

    pub fn leave_cut(&mut self, paths: Vec<PathBuf>) {
        self.wishes.push(Wish::LeaveCut(paths));
    }

    pub fn copy(&mut self, text: impl Into<String>) {
        self.wishes.push(Wish::Copy(text.into()));
    }

    pub fn paste(&mut self) {
        self.wishes.push(Wish::Paste);
    }

    pub fn copy_as_primary(&mut self, text: impl Into<String>) {
        self.wishes.push(Wish::CopyPrimary(text.into()));
    }

    pub fn paste_the_primary(&mut self) {
        self.wishes.push(Wish::PastePrimary);
    }

    pub fn copy_a_secret(&mut self, secret: Secret) {
        self.wishes.push(Wish::CopySecret(secret));
    }

    pub fn copy_a_picture(&mut self, png: Arc<[u8]>) {
        self.wishes.push(Wish::CopyAPicture(png));
    }

    pub fn take_back_the_secret(&mut self) {
        self.wishes.push(Wish::TakeBackTheSecret);
    }

    pub const fn who_has_the_keys(&self) -> &Keys {
        &self.keys
    }

    pub fn give_the_keys_to_an_area(&mut self, key: impl Into<String>) {
        self.wanted = Some(Keys::Area(key.into()));
    }

    pub fn write_into(&mut self, field: impl Into<String>, text: impl Into<String>) {
        self.put_into = Some((field.into(), Put::Text(text.into())));
    }

    pub fn write_fitted(
        &mut self,
        field: impl Into<String>,
        fits: impl FnOnce(&str, &str) -> Fitted + 'static,
    ) {
        self.put_into = Some((field.into(), Put::Fitted(Box::new(fits))));
    }

    pub fn erase_in(&mut self, field: impl Into<String>) {
        self.put_into = Some((field.into(), Put::Erasure));
    }

    pub fn give_the_keys_to_a_field(&mut self, key: impl Into<String>) {
        self.wanted = Some(Keys::Field(key.into()));
    }

    pub fn bring_into_view(&mut self, area: impl Into<String>) {
        self.brings_into_view = Some(area.into());
    }

    pub fn look(&mut self, canvas: impl Into<String>, look: Look) {
        self.looks.push((canvas.into(), Looks::As(look)));
    }

    pub fn look_aside(&mut self, canvas: impl Into<String>, by: (f32, f32), otherwise: M) {
        self.looks
            .push((canvas.into(), Looks::Aside { by, otherwise }));
    }

    pub const fn wanted_keys(&self) -> Option<&Keys> {
        self.wanted.as_ref()
    }

    pub fn close(&mut self) {
        self.wishes.push(Wish::Close);
    }

    pub fn come_forward(&mut self, token: String) {
        self.wishes.push(Wish::ComeForward(token));
    }

    pub fn minimize(&mut self) {
        self.wishes.push(Wish::Minimize);
    }

    pub fn fill_the_screen(&mut self, on: bool) {
        self.wishes.push(Wish::FillTheScreen(on));
    }

    pub const fn answer_a_press(&mut self) {
        self.answers_a_press = true;
    }

    pub const fn is_answering_a_press(&self) -> bool {
        self.answers_a_press
    }

    pub const fn show_the_commands(&mut self) {
        self.shows_the_commands = true;
    }

    pub const fn show_the_about(&mut self) {
        self.shows_the_about = true;
    }

    pub const fn asks_for_the_about(&self) -> bool {
        self.shows_the_about
    }

    pub const fn renew_the_commands(&mut self) {
        self.has_other_commands = true;
    }

    pub const fn picture_the_commands(&mut self) {
        self.has_new_pictures = true;
    }

    pub const fn raise(&mut self, leaf: &'static str) {
        self.raises = Some(leaf);
    }

    pub const fn is_taken_away(&self) -> bool {
        self.is_taken_away
    }

    pub const fn leave_the_leaf(&mut self) {
        self.leaves_the_leaf = true;
    }

    pub fn post(&self) -> Post<M> {
        self.post.clone()
    }

    pub fn next_posted(&self, within: Duration) -> Option<M> {
        self.posted.recv_timeout(within).ok()
    }

    pub const fn is_asking(&self) -> bool {
        self.asked.is_some()
    }

    pub const fn question(&self) -> Option<&Question<M>> {
        self.asked.as_ref()
    }

    pub fn wishes(&self) -> &[Wish] {
        &self.wishes
    }

    pub fn take_wishes(&mut self) -> Vec<Wish> {
        std::mem::take(&mut self.wishes)
    }
}

fn as_a_sentence(text: String) -> String {
    let first = text.split_whitespace().next().unwrap_or_default();
    let is_a_word = first
        .trim_end_matches([',', ':', ';', '.'])
        .chars()
        .all(char::is_alphabetic);
    let mut letters = text.chars();

    match letters.next() {
        Some(letter) if is_a_word && letter.is_lowercase() => {
            letter.to_uppercase().chain(letters).collect()
        }

        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::as_a_sentence;

    #[test]
    fn a_message_begins_as_a_sentence_and_leaves_the_name_of_a_file_as_it_is() {
        let said = |text: &str| as_a_sentence(text.to_owned());

        assert_eq!(said("could not read /tmp/a"), "Could not read /tmp/a");
        assert_eq!(said("öffnen, bitte"), "Öffnen, bitte");
        assert_eq!(said("notes.txt is no file"), "notes.txt is no file");
        assert_eq!(said("/tmp/a is gone"), "/tmp/a is gone");
        assert_eq!(said("لم يعد موجودًا"), "لم يعد موجودًا");
        assert_eq!(said(""), "");
    }
}
