use std::{fmt, rc::Rc, sync::Arc};

use vde_core::Secret;
use vde_status::{
    AdapterFault, Answer, Asking, Bluetooth, HeadphoneControl, Peer, PeerFault, Question, Radio,
    Sort, Told,
};
use vde_toolkit::{
    Awaited, Beside, Button, Element, Menus, Post, Quick, Room, Row, RowEnd, SecretTyping, Sign,
    Title, Tone,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    buds,
    shared::{blank, framed, opened, said, scrolled, small, stays_in_order},
    words,
};

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Told),
    Turn(bool),
    Join(Box<Peer>),
    Leave(Box<Peer>),
    Forget(Box<Peer>),
    Hear(Box<Peer>, HeadphoneControl),
    Typed(Secret),
    Answer(bool),
    Unfold(Box<Peer>),
    NotTurned(u64),
}

struct Tells(Arc<dyn Fn(Asked) + Send + Sync>);

impl Tells {
    fn by<M: From<Asked> + Send + 'static>(post: &Post<M>) -> Self {
        let post = post.clone();

        Self(Arc::new(move |asked| {
            post.send(M::from(asked));
        }))
    }
}

impl fmt::Debug for Tells {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Tells")
    }
}

#[derive(Debug, Default)]
pub struct Teeth {
    radio: Option<Radio>,
    state: Option<Bluetooth>,
    joining: Option<String>,
    question: Option<Question>,
    typed: Secret,
    declined: Option<String>,
    failed: Option<AdapterFault>,
    faults: Vec<(Peer, PeerFault)>,
    unfolded: Option<String>,
    turning: Awaited,
    tells: Option<Tells>,
    is_open: bool,
    was_listed: bool,
}

impl Teeth {
    pub fn watch<M: From<Asked> + Send + 'static>(&mut self, post: &Post<M>) {
        let post = post.clone();

        self.tells = Some(Tells::by(&post));
        self.radio = Some(Radio::watched(move |told| {
            post.send(M::from(Asked::Heard(told)))
        }));
    }

    pub fn watch_as_default<M: From<Asked> + Send + 'static>(&mut self, post: &Post<M>) {
        let post = post.clone();

        self.tells = Some(Tells::by(&post));
        self.radio = Some(Radio::watched_as_default(move |told| {
            post.send(M::from(Asked::Heard(told)))
        }));
    }

    pub const fn is_open(&self) -> bool {
        self.is_open
    }

    pub const fn state(&self) -> Option<&Bluetooth> {
        self.state.as_ref()
    }

    pub fn joining(&self) -> Option<&str> {
        self.joining.as_deref()
    }

    pub fn fault_of(&self, peer: &Peer) -> Option<String> {
        self.faults
            .iter()
            .find(|(of, fault)| of.is_the_same(peer) && !fault.is_over(peer))
            .map(|(_, fault)| fault.to_string())
    }

    pub const fn turning(&self) -> &Awaited {
        &self.turning
    }

    pub fn turned(&mut self, is_open: bool) {
        self.is_open = is_open;
        self.was_listed = false;
        self.failed = None;
        self.faults.clear();
        self.turning.forget_what_failed();
        self.unfolded = None;

        if !is_open {
            self.answer(false);
        }

        self.look(is_open);
    }

    pub fn take(&mut self, asked: Asked) {
        match asked {
            Asked::Heard(Told::State(state)) => self.heard(state),

            Asked::Heard(Told::Asked(question)) => {
                self.typed.clear();
                self.question = Some(question);
            }

            Asked::Heard(Told::AskedNoMore) => {
                self.typed.clear();
                self.question = None;
            }

            Asked::Heard(Told::Failed(fault)) => self.adapter_failed(fault),
            Asked::Heard(Told::Ended(peer, fault)) => self.ended(peer, fault),

            Asked::Typed(text) => self.typed = text,
            Asked::Answer(is_yes) => self.answer(is_yes),

            Asked::Unfold(peer) => {
                let is_unfolded = self.unfolded.as_deref() == Some(&peer.name);

                self.unfolded = (!is_unfolded).then(|| peer.name.clone());
            }

            Asked::NotTurned(attempt) => {
                self.turning
                    .fail(attempt, words::not_responding(common::bluetooth()));
            }

            Asked::Turn(is_on) => {
                self.failed = None;
                self.begin_to_turn(is_on);

                if let Some(radio) = &self.radio {
                    radio.turn(is_on);
                }
            }

            Asked::Leave(peer) => {
                self.forget_the_fault_of(&peer);
                self.unfolded = None;

                if let Some(radio) = &self.radio {
                    radio.leave(*peer);
                }
            }

            Asked::Forget(peer) => {
                self.forget_the_fault_of(&peer);
                self.unfolded = None;

                if let Some(radio) = &self.radio {
                    radio.forget(*peer);
                }
            }

            Asked::Hear(peer, control) => {
                self.forget_the_fault_of(&peer);

                if let Some(radio) = &self.radio {
                    radio.hear(*peer, control);
                }
            }

            Asked::Join(peer) => {
                self.forget_the_fault_of(&peer);
                self.declined = None;
                self.unfolded = None;
                self.joining = Some(peer.name.clone());

                if let Some(radio) = &self.radio {
                    radio.join(*peer);
                }
            }
        }
    }

    fn adapter_failed(&mut self, fault: AdapterFault) {
        let is_of_turning = fault != AdapterFault::NotSearched;

        if !is_of_turning || !self.turning.fail_now(fault.to_string()) {
            self.failed = Some(fault);
        }
    }

    fn ended(&mut self, peer: Peer, fault: Option<PeerFault>) {
        let is_listed = self
            .peers_while_on()
            .any(|listed| listed.is_the_same(&peer));
        let was_declined = self.declined.as_ref() == Some(&peer.name);

        let fault = fault
            .filter(|fault| is_listed && !fault.is_over(&peer))
            .filter(|fault| !(was_declined && fault.is_of_pairing()));

        self.forget_the_fault_of(&peer);

        if self.joining.as_ref() == Some(&peer.name) {
            let is_asked_by_it = self
                .question
                .as_ref()
                .is_some_and(|question| self.name_in(question) == Some(&peer.name));

            if is_asked_by_it {
                self.typed.clear();
                self.question = None;
            }

            self.joining = None;
            self.declined = None;
        }

        self.faults.extend(fault.map(|fault| (peer, fault)));
    }

    fn forget_the_fault_of(&mut self, peer: &Peer) {
        self.faults.retain(|(of, _)| !of.is_the_same(peer));
    }

    fn peers_while_on(&self) -> impl Iterator<Item = &Peer> {
        self.state
            .iter()
            .filter(|state| state.is_on)
            .flat_map(|state| &state.peers)
    }

    fn begin_to_turn(&mut self, wanted: bool) {
        let is_on = self.state.as_ref().map_or(wanted, |state| state.is_on);

        match &self.tells {
            Some(Tells(tells)) => {
                let tells = Arc::clone(tells);

                self.turning
                    .begin_and_wait((wanted, is_on), Awaited::PATIENCE, move |attempt| {
                        tells(Asked::NotTurned(attempt));
                    });
            }

            None => {
                self.turning.begin(wanted, is_on);
            }
        }
    }

    pub fn what_failed(&self) -> Option<String> {
        self.failed
            .map(|fault| fault.to_string())
            .or_else(|| self.turning.failed().map(str::to_owned))
    }

    fn heard(&mut self, mut state: Option<Bluetooth>) {
        if let (Some(now), Some(before)) =
            (&mut state, self.state.as_ref().filter(|_| self.was_listed))
        {
            stays_in_order(&mut now.peers, &before.peers, |peer| peer.name.clone());
        }

        self.was_listed = self.is_open;

        let was_on = self.state.as_ref().is_some_and(|state| state.is_on);
        let is_on = state.as_ref().is_some_and(|state| state.is_on);
        let is_looking = state.as_ref().is_some_and(|state| state.is_looking);

        self.state = state;
        self.turning.hear(is_on);

        if is_on != was_on || is_looking {
            self.failed = None;
        }

        self.forget_what_is_over();

        if is_on && !was_on && self.is_open {
            self.look(true);
        }

        let has_joined = self.joining.as_ref().is_some_and(|name| {
            self.state
                .iter()
                .flat_map(|state| &state.peers)
                .any(|peer| peer.is_joined && peer.name == *name)
        });

        if has_joined {
            self.joining = None;

            if self
                .question
                .as_ref()
                .is_some_and(|question| !question.asking.wants_an_answer())
            {
                self.question = None;
                self.typed.clear();
            }
        }

        let type_there_paired = self.question.as_ref().is_some_and(|question| {
            !question.asking.wants_an_answer()
                && question.device.as_deref().is_some_and(|name| {
                    self.state
                        .iter()
                        .flat_map(|state| &state.peers)
                        .any(|peer| (peer.is_known || peer.is_joined) && peer.name == name)
                })
        });

        if type_there_paired {
            self.question = None;
            self.typed.clear();
        }
    }

    fn forget_what_is_over(&mut self) {
        let mut faults = std::mem::take(&mut self.faults);

        faults.retain(|(of, fault)| {
            self.peers_while_on()
                .any(|peer| peer.is_the_same(of) && !fault.is_over(peer))
        });
        self.faults = faults;
    }

    fn look(&self, is_looking: bool) {
        if let Some(radio) = &self.radio
            && self.state.as_ref().is_some_and(|state| state.is_on)
        {
            radio.look(is_looking);
        }
    }

    fn answer(&mut self, is_yes: bool) {
        if !is_yes {
            self.typed.clear();

            if let Some(question) = self.question.take() {
                self.declined = self.joining.clone();
                question.answer(Answer::No);
            }

            return;
        }

        let Some(question) = &self.question else {
            return;
        };

        if question.asking.wants_text() {
            if !question.asking.accepts(self.typed.reveal()) {
                return;
            }

            let typed = std::mem::take(&mut self.typed);

            if let Some(question) = self.question.take() {
                question.answer(Answer::Text(typed));
            }
        } else if question.asking.wants_an_answer() {
            self.typed.clear();

            if let Some(question) = self.question.take() {
                question.answer(Answer::Yes);
            }
        }
    }

    pub fn sign<M>(&self) -> Option<(Sign<M>, String)> {
        let state = self.state.as_ref()?;
        let joined: Vec<&str> = state
            .peers
            .iter()
            .filter(|peer| peer.is_joined)
            .map(|peer| peer.name.as_str())
            .collect();

        let told = match (state.is_on, joined.is_empty()) {
            (false, _) => words::bluetooth_is_off().to_owned(),
            (true, true) => common::bluetooth().to_owned(),
            (true, false) => joined.join(words::between_names()),
        };

        Some((
            Sign {
                tone: if joined.is_empty() {
                    Tone::Faint
                } else {
                    Tone::Plain
                },
                ..Sign::of(Icon::Bluetooth)
            },
            told,
        ))
    }

    pub fn page<M: Clone + From<Asked> + 'static>(&self, back: M, settings: M) -> Element<M> {
        const TALLEST_LIST: f32 = 420.0;

        let turned = self
            .state
            .as_ref()
            .map(|state| self.turning.is_on(state.is_on))
            .map(|is_on| (is_on, M::from(Asked::Turn(!is_on))));
        let title = Title {
            name: common::bluetooth().to_owned(),
            back: Some(back),
            turned,
            working: self.turning.word().map(str::to_owned),
        };
        let mut parts = Vec::new();

        if let Some(why) = self.what_failed() {
            parts.push(said(why, Tone::Danger));
        }

        match &self.state {
            None => parts.push(blank(Icon::NoBluetooth, words::no_bluetooth(), "")),

            Some(state) => {
                if let Some(question) = &self.question {
                    parts.push(self.box_for(question));
                } else if self.turning.is_on(state.is_on) {
                    parts.push(scrolled(TALLEST_LIST, "devices", self.rows(state)));
                } else {
                    parts.push(blank(
                        Icon::NoBluetooth,
                        words::bluetooth_is_off(),
                        words::connect_again_once_on(),
                    ));
                }
            }
        }

        framed(title, parts, words::bluetooth_settings(), settings)
    }

    fn rows<M: Clone + From<Asked> + 'static>(&self, state: &Bluetooth) -> Vec<Element<M>> {
        let mut rows: Vec<Element<M>> = state
            .peers
            .iter()
            .filter(|peer| peer.is_known)
            .flat_map(|peer| self.rows_of(peer))
            .collect();
        let beside = if state.is_looking {
            Beside::Working
        } else {
            Beside::Nothing
        };

        rows.push(Quick::Heading(words::nearby().to_owned(), beside).into());

        let new: Vec<Element<M>> = state
            .peers
            .iter()
            .filter(|peer| !peer.is_known)
            .flat_map(|peer| self.rows_of(peer))
            .collect();

        if new.is_empty() {
            rows.push(said(words::looking_for_devices(), Tone::Faint));
        }

        rows.extend(new);
        rows
    }

    fn rows_of<M: Clone + From<Asked> + 'static>(&self, peer: &Peer) -> Vec<Element<M>> {
        const BELOW_THE_NAME: Room = Room {
            before: 40.0,
            after: 10.0,
            above: 0.0,
            below: 6.0,
        };

        let is_joining = self.joining.as_ref() == Some(&peer.name);
        let join = || M::from(Asked::Join(Box::new(peer.clone())));
        let leave = || M::from(Asked::Leave(Box::new(peer.clone())));
        let can_join = self.joining.is_none() && !peer.is_joined;
        let about = match (is_joining, peer.is_joined) {
            (true, _) => words::connecting().to_owned(),
            (false, true) => buds::charges_in_short(peer)
                .or_else(|| peer.battery.map(words::share))
                .unwrap_or_else(|| words::connected().to_owned()),
            (false, false) => String::new(),
        };

        let end = match (is_joining, peer.is_joined, peer.is_known) {
            (true, ..) => RowEnd::Working,
            (false, true, _) => RowEnd::Icon(Icon::Check),
            (false, false, true) => RowEnd::More {
                at_rest: String::new(),
                means: M::from(Asked::Unfold(Box::new(peer.clone()))),
            },
            (false, false, false) => RowEnd::Nothing,
        };
        let means = if peer.is_joined {
            Some(leave())
        } else {
            can_join.then(join)
        };

        let row: Element<M> = Quick::Row(Row {
            about,
            end,
            is_chosen: peer.is_joined,
            means,
            menu: menu_of(peer),
            ..Row::of(icon_of(peer.sort), &peer.name)
        })
        .into();
        let fault = self
            .fault_of(peer)
            .map(|why| Element::with_room(BELOW_THE_NAME, small(why, Tone::Danger)));
        let is_unfolded = self.unfolded.as_ref() == Some(&peer.name);

        let unfolded = is_unfolded.then(|| {
            let forget = M::from(Asked::Forget(Box::new(peer.clone())));
            let mut connect = vde_toolkit::Button {
                text: common::connect().to_owned(),
                icon: None,
                is_main: true,
                means: can_join.then(join),
            };

            if peer.is_joined {
                connect.text = common::disconnect().to_owned();
                connect.means = Some(leave());
            }

            Element::around(
                8.0,
                2.0,
                Element::answers(vec![
                    Element::button(common::forget(), forget),
                    Element::Button(connect),
                ]),
            )
        });

        std::iter::once(row)
            .chain(fault)
            .chain(buds::rows_of(peer))
            .chain(unfolded)
            .collect()
    }

    fn box_for<M: Clone + From<Asked> + 'static>(&self, question: &Question) -> Element<M> {
        let known = self.name_in(question);
        let name = known.unwrap_or(words::other_device());
        let sort = self
            .state
            .iter()
            .flat_map(|state| &state.peers)
            .find(|peer| peer.name == name)
            .map_or(Sort::Other, |peer| peer.sort);
        let about = if self.joining.is_some() {
            words::pairing()
        } else {
            words::asks_to_pair()
        };

        let head = Row {
            about: about.to_owned(),
            end: RowEnd::Working,
            ..Row::of(icon_of(sort), name)
        };

        opened(head, Element::column(self.asked(question, known)))
    }

    fn name_in<'a>(&'a self, question: &'a Question) -> Option<&'a str> {
        question.device.as_deref().or(self.joining.as_deref())
    }

    fn asked<M: Clone + From<Asked> + 'static>(
        &self,
        question: &Question,
        name: Option<&str>,
    ) -> Vec<Element<M>> {
        let prompt = |text: String| Element::from(Quick::Centred(text));
        let said_of = |named: fn(&str) -> String, unnamed: fn() -> &'static str| {
            prompt(name.map_or_else(|| unnamed().to_owned(), named))
        };
        let not_now = || {
            Element::answers(vec![Element::button(
                common::not_now(),
                M::from(Asked::Answer(false)),
            )])
        };

        match &question.asking {
            Asking::Confirm(number) => vec![
                said_of(
                    |name| words::shows_this_number(name),
                    words::other_shows_this_number,
                ),
                Element::middle(Element::title(spaced(number))),
                yes_or_no(),
            ],

            Asking::TypeThere(code) => vec![
                said_of(|name| words::type_this_on(name), words::type_this_on_other),
                Quick::Digits(code.clone()).into(),
                not_now(),
            ],

            Asking::Pin => self.asked_text(
                said_of(|name| words::type_a_pin(name), words::type_a_pin_other),
                "pin",
                words::pin(),
                question.asking.accepts(self.typed.reveal()),
            ),

            Asking::Passkey => self.asked_text(
                said_of(
                    |name| words::type_the_number(name),
                    words::type_the_number_other,
                ),
                "passkey",
                "000000",
                question.asking.accepts(self.typed.reveal()),
            ),

            Asking::Join => vec![
                said_of(|name| words::let_join(name), words::let_other_join),
                yes_or_no(),
            ],

            Asking::Service(service) => {
                let text = name.map_or_else(
                    || words::let_other_use(service),
                    |name| words::let_use(name, service),
                );

                vec![prompt(text), yes_or_no()]
            }
        }
    }

    fn asked_text<M: Clone + From<Asked> + 'static>(
        &self,
        prompt: Element<M>,
        key: &str,
        unless_typed: &str,
        can_be_right: bool,
    ) -> Vec<Element<M>> {
        let send = M::from(Asked::Answer(true));
        let button = Button {
            text: words::pair().to_owned(),
            icon: None,
            is_main: true,
            means: can_be_right.then(|| send.clone()),
        };

        vec![
            prompt,
            Element::Secret(SecretTyping {
                key: key.to_owned(),
                text: self.typed.clone(),
                unless_typed: unless_typed.to_owned(),
                icon: Some(Icon::Lock),
                takes_the_keys: true,
                is_wide: true,
                is_hidden: false,
                typed: Rc::new(|text| M::from(Asked::Typed(text))),
                entered: can_be_right.then_some(send),
            }),
            Element::answers(vec![
                Element::button(common::not_now(), M::from(Asked::Answer(false))),
                Element::Button(button),
            ]),
        ]
    }

    pub fn asks_the_person<M: Clone + From<Asked> + 'static>(&self) -> Option<Element<M>> {
        let question = self.question.as_ref()?;
        let name = self.name_in(question);

        Some(Element::column(self.asked(question, name)))
    }
}

fn yes_or_no<M: Clone + From<Asked> + 'static>() -> Element<M> {
    Element::answers(vec![
        Element::button(words::no(), M::from(Asked::Answer(false))),
        Element::main_button(words::yes(), M::from(Asked::Answer(true))),
    ])
}

fn spaced(number: &str) -> String {
    let middle = number.len() / 2;

    match number.split_at_checked(middle) {
        Some((first, rest)) if number.len() == 6 => format!("{first} {rest}"),
        _ => number.to_owned(),
    }
}

pub const fn icon_of(sort: Sort) -> Icon {
    match sort {
        Sort::Headphones => Icon::Headphones,
        Sort::Keyboard => Icon::Keys,
        Sort::Mouse => Icon::Mouse,
        Sort::Phone => Icon::Phone,
        Sort::Other => Icon::Bluetooth,
    }
}

pub fn menu_of<M: Clone + From<Asked> + 'static>(peer: &Peer) -> Option<Menus<M>> {
    let peer = peer.clone();

    peer.is_known.then(|| {
        let menu: Menus<M> = Rc::new(move || {
            let entry = |icon, text: &str, asked| Entry {
                means: M::from(asked),
                icon,
                text: text.to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            };
            let first = if peer.is_joined {
                entry(
                    Icon::Close,
                    common::disconnect(),
                    Asked::Leave(Box::new(peer.clone())),
                )
            } else {
                entry(
                    Icon::Check,
                    common::connect(),
                    Asked::Join(Box::new(peer.clone())),
                )
            };
            let forget = entry(
                Icon::Trash,
                common::forget(),
                Asked::Forget(Box::new(peer.clone())),
            );

            vec![vec![first, forget]]
        });

        menu
    })
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;
    use vde_status::{
        AdapterFault, Answer, Asking, Bluetooth, Peer, PeerFault, Question, Sort, Told,
    };
    use vde_toolkit::{Element, Quick};

    use super::{Asked, Teeth};

    const SPEAKER: &str = "AC:12:2F:6B:00:01";
    const KEYBOARD: &str = "AC:12:2F:6B:00:02";
    const NO_CONNECTION: &str =
        "Could not connect to Speaker. Turn Bluetooth off and on again, then try again.";

    fn listed(is_on: bool, peers: &[&Peer]) -> Asked {
        let mut state = Bluetooth::default();

        state.is_on = is_on;
        state.peers = peers.iter().map(|peer| (*peer).clone()).collect();
        Asked::Heard(Told::State(Some(state)))
    }

    fn joined(peer: &Peer) -> Peer {
        let mut joined = peer.clone();

        joined.is_joined = true;
        joined
    }

    fn fault() -> PeerFault {
        PeerFault::AdapterFailed {
            name: "Speaker".to_owned(),
        }
    }

    fn fails_to_connect(teeth: &mut Teeth, peer: &Peer) {
        teeth.take(Asked::Join(Box::new(peer.clone())));
        teeth.take(Asked::Heard(Told::Ended(peer.clone(), Some(fault()))));
    }

    fn on_teeth() -> Teeth {
        let mut teeth = Teeth::default();
        let mut bluetooth = Bluetooth::default();

        bluetooth.is_on = true;
        teeth.take(Asked::Heard(Told::State(Some(bluetooth))));
        teeth
    }

    fn collect_prose<M>(element: &Element<M>, out: &mut Vec<String>) {
        match element {
            Element::Quick(quick) => match &**quick {
                Quick::Centred(text) => out.push(text.clone()),
                Quick::Opened(inner) => collect_prose(inner, out),
                _ => {}
            },

            Element::Prose(prose) => out.push(prose.text.clone()),
            Element::Text(text) => out.push(text.text.clone()),

            Element::Several(_, parts) => {
                for part in parts {
                    collect_prose(part, out);
                }
            }

            Element::Around(_, inner) | Element::Middle(inner) | Element::AtMost(_, inner) => {
                collect_prose(inner, out);
            }

            _ => {}
        }
    }

    fn has_typing<M>(element: &Element<M>) -> bool {
        match element {
            Element::Typing(_) | Element::TypedLine(_) | Element::Secret(_) => true,
            Element::Several(_, parts) => parts.iter().any(has_typing),

            Element::Around(_, inner) | Element::Middle(inner) | Element::AtMost(_, inner) => {
                has_typing(inner)
            }

            _ => false,
        }
    }

    fn main_button_enabled<M>(element: &Element<M>) -> Option<bool> {
        match element {
            Element::Button(button) if button.is_main => Some(button.means.is_some()),
            Element::Several(_, parts) => parts.iter().find_map(main_button_enabled),

            Element::Around(_, inner) | Element::Middle(inner) | Element::AtMost(_, inner) => {
                main_button_enabled(inner)
            }

            _ => None,
        }
    }

    #[test]
    fn bluetooth_stands_where_it_is_wished_and_goes_back_with_the_reason() {
        let heard = |is_on| {
            let mut state = Bluetooth::default();

            state.is_on = is_on;
            Asked::Heard(Told::State(Some(state)))
        };
        let mut teeth = Teeth::default();

        teeth.take(heard(false));
        teeth.take(Asked::Turn(true));

        assert!(teeth.turning().is_working() && teeth.turning().is_on(false));

        teeth.take(heard(false));

        assert!(teeth.turning().is_working());

        teeth.take(Asked::Heard(Told::Failed(AdapterFault::NotTurnedOn)));

        assert!(!teeth.turning().is_on(false));
        assert_eq!(
            teeth.what_failed().as_deref(),
            Some("Could not turn on Bluetooth. Try again.")
        );

        teeth.take(Asked::Turn(true));
        teeth.take(heard(true));

        assert!(!teeth.turning().is_working());
        assert_eq!(teeth.what_failed(), None);
    }

    #[test]
    fn debug_of_bluetooth_state_and_message_says_nothing_of_the_pin() {
        let message = Asked::Typed(Secret::of("0482"));
        let mut teeth = on_teeth();

        teeth.take(message.clone());

        for shown in [format!("{message:?}"), format!("{teeth:?}")] {
            assert!(!shown.contains("0482"));
        }
    }

    #[test]
    fn pin_and_passkey_views_check_what_is_typed_before_answering() {
        let mut teeth = on_teeth();
        let (question, heard) = Question::asked(Some("Speaker".to_owned()), Asking::Pin);

        teeth.take(Asked::Heard(Told::Asked(question)));

        let view: Element<Asked> = teeth.asks_the_person().unwrap();
        let mut texts = Vec::new();

        collect_prose(&view, &mut texts);

        assert!(texts.iter().any(|text| text == "Enter a PIN for Speaker"));
        assert!(has_typing(&view));
        assert_eq!(main_button_enabled(&view), Some(false));

        teeth.take(Asked::Answer(true));

        assert!(heard.try_recv().is_err());

        teeth.take(Asked::Typed(Secret::of("12345678901234567")));

        assert_eq!(
            main_button_enabled(&teeth.asks_the_person::<Asked>().unwrap()),
            Some(false)
        );

        teeth.take(Asked::Typed(Secret::of("0482")));

        assert_eq!(
            main_button_enabled(&teeth.asks_the_person::<Asked>().unwrap()),
            Some(true)
        );

        teeth.take(Asked::Answer(true));

        assert_eq!(heard.try_recv(), Ok(Answer::Text(Secret::of("0482"))));
        assert!(teeth.question.is_none());
        assert!(teeth.typed.is_empty());

        let (question, heard) = Question::asked(Some("Keyboard".to_owned()), Asking::Passkey);

        teeth.take(Asked::Heard(Told::Asked(question)));
        teeth.take(Asked::Typed(Secret::of("1000000")));

        assert_eq!(
            main_button_enabled(&teeth.asks_the_person::<Asked>().unwrap()),
            Some(false)
        );

        teeth.take(Asked::Typed(Secret::of("004215")));

        assert_eq!(
            main_button_enabled(&teeth.asks_the_person::<Asked>().unwrap()),
            Some(true)
        );

        teeth.take(Asked::Answer(true));

        assert_eq!(heard.try_recv(), Ok(Answer::Text(Secret::of("004215"))));
        assert!(teeth.typed.is_empty());

        let (question, _heard) = Question::asked(Some("Speaker".to_owned()), Asking::Pin);

        teeth.take(Asked::Heard(Told::Asked(question)));
        teeth.take(Asked::Typed(Secret::of("9999")));
        teeth.take(Asked::Answer(false));

        assert!(teeth.typed.is_empty());

        let (question, _heard) = Question::asked(Some("Speaker".to_owned()), Asking::Pin);

        teeth.take(Asked::Heard(Told::Asked(question)));
        teeth.take(Asked::Typed(Secret::of("9999")));
        teeth.turned(false);

        assert!(teeth.typed.is_empty());

        let (question, _heard) = Question::asked(Some("Speaker".to_owned()), Asking::Pin);

        teeth.take(Asked::Heard(Told::Asked(question)));
        teeth.take(Asked::Typed(Secret::of("9999")));

        let speaker = Peer::unknown("Speaker", Sort::Headphones, SPEAKER);

        teeth.take(Asked::Join(Box::new(speaker.clone())));
        teeth.take(Asked::Heard(Told::Ended(speaker, None)));

        assert!(teeth.typed.is_empty() && teeth.question.is_none());
    }

    #[test]
    fn what_failed_with_a_device_is_told_at_its_row_until_it_connects() {
        let speaker = Peer::unknown("Speaker", Sort::Headphones, SPEAKER);
        let keyboard = Peer::unknown("Keyboard", Sort::Keyboard, KEYBOARD);
        let mut teeth = Teeth::default();

        teeth.take(listed(true, &[&speaker, &keyboard]));
        fails_to_connect(&mut teeth, &speaker);

        assert_eq!(teeth.joining(), None);
        assert_eq!(teeth.what_failed(), None);
        assert_eq!(teeth.fault_of(&speaker).as_deref(), Some(NO_CONNECTION));
        assert_eq!(teeth.fault_of(&keyboard), None);

        let mut told = Vec::new();

        for row in teeth.rows_of::<Asked>(&speaker) {
            collect_prose(&row, &mut told);
        }

        assert_eq!(told, [NO_CONNECTION]);

        teeth.take(listed(true, &[&speaker, &keyboard]));

        assert!(teeth.fault_of(&speaker).is_some());

        teeth.take(listed(true, &[&joined(&speaker), &keyboard]));
        teeth.take(listed(true, &[&speaker, &keyboard]));

        assert_eq!(teeth.fault_of(&speaker), None);
    }

    #[test]
    fn what_failed_with_a_device_goes_when_it_is_tried_again_or_gone_or_bluetooth_is_off() {
        let speaker = Peer::unknown("Speaker", Sort::Headphones, SPEAKER);
        let failed = || {
            let mut teeth = Teeth::default();

            teeth.take(listed(true, &[&speaker]));
            fails_to_connect(&mut teeth, &speaker);

            assert!(teeth.fault_of(&speaker).is_some());

            teeth
        };

        let endings = [
            vec![Asked::Join(Box::new(speaker.clone()))],
            vec![Asked::Forget(Box::new(speaker.clone()))],
            vec![listed(true, &[]), listed(true, &[&speaker])],
            vec![listed(false, &[&speaker]), listed(true, &[&speaker])],
            vec![Asked::Heard(Told::State(None)), listed(true, &[&speaker])],
        ];

        for ending in endings {
            let mut teeth = failed();

            for asked in ending {
                teeth.take(asked);
            }

            assert_eq!(teeth.fault_of(&speaker), None);
        }
    }

    #[test]
    fn a_device_that_is_connected_after_all_shows_no_fault() {
        let speaker = Peer::unknown("Speaker", Sort::Headphones, SPEAKER);
        let mut teeth = Teeth::default();

        teeth.take(listed(true, &[&speaker]));
        teeth.take(Asked::Join(Box::new(speaker.clone())));
        teeth.take(listed(true, &[&joined(&speaker)]));
        teeth.take(Asked::Heard(Told::Ended(speaker.clone(), Some(fault()))));

        assert_eq!(teeth.fault_of(&joined(&speaker)), None);

        teeth.take(Asked::Join(Box::new(speaker.clone())));
        teeth.take(Asked::Heard(Told::Ended(joined(&speaker), Some(fault()))));

        assert_eq!(teeth.joining(), None);
        assert_eq!(teeth.fault_of(&speaker), None);
    }

    #[test]
    fn a_pairing_the_person_said_no_to_did_not_fail() {
        let speaker = Peer::unknown("Speaker", Sort::Headphones, SPEAKER);
        let name = || "Speaker".to_owned();
        let mut teeth = Teeth::default();

        teeth.take(listed(true, &[&speaker]));

        for says_no in [true, false] {
            let (question, _heard) =
                Question::asked(Some(name()), Asking::Confirm("123456".to_owned()));

            teeth.take(Asked::Join(Box::new(speaker.clone())));
            teeth.take(Asked::Heard(Told::Asked(question)));
            teeth.take(Asked::Answer(!says_no));
            teeth.take(Asked::Heard(Told::Ended(
                speaker.clone(),
                Some(PeerFault::PairingFailed { name: name() }),
            )));

            assert_eq!(teeth.fault_of(&speaker).is_none(), says_no);
        }
    }

    #[test]
    fn a_search_that_failed_leaves_the_device_that_is_connecting_alone() {
        let speaker = Peer::unknown("Speaker", Sort::Headphones, SPEAKER);
        let mut teeth = Teeth::default();

        teeth.take(listed(true, &[&speaker]));
        teeth.take(Asked::Join(Box::new(speaker.clone())));
        teeth.take(Asked::Heard(Told::Failed(AdapterFault::NotSearched)));

        assert_eq!(teeth.joining(), Some("Speaker"));
        assert_eq!(
            teeth.what_failed().as_deref(),
            Some("Could not search for devices. Turn Bluetooth off and on again.")
        );

        teeth.take(listed(false, &[&speaker]));

        assert_eq!(teeth.what_failed(), None);
    }

    #[test]
    fn service_and_confirm_and_type_there_name_the_device_and_closing_answers_no() {
        let mut teeth = on_teeth();
        let (question, heard) =
            Question::asked(Some("Headphones".to_owned()), Asking::Service("sound"));

        teeth.take(Asked::Heard(Told::Asked(question)));

        let view: Element<Asked> = teeth.asks_the_person().unwrap();
        let mut texts = Vec::new();

        collect_prose(&view, &mut texts);

        assert!(
            texts
                .iter()
                .any(|text| text == "Allow Headphones to use sound?")
        );
        assert!(!has_typing(&view));

        teeth.turned(false);

        assert_eq!(heard.try_recv(), Ok(Answer::No));
        assert!(teeth.question.is_none());

        let (question, _heard) = Question::asked(
            Some("Phone".to_owned()),
            Asking::TypeThere("012345".to_owned()),
        );

        teeth.take(Asked::Heard(Told::Asked(question)));

        let view: Element<Asked> = teeth.asks_the_person().unwrap();
        let mut texts = Vec::new();

        collect_prose(&view, &mut texts);

        assert!(
            texts
                .iter()
                .any(|text| text == "Type this on Phone and press Enter.")
        );
        assert_eq!(main_button_enabled(&view), None);

        teeth.take(Asked::Heard(Told::AskedNoMore));

        assert!(teeth.question.is_none());

        let (question, heard) = Question::asked(
            Some("Phone".to_owned()),
            Asking::Confirm("123456".to_owned()),
        );

        teeth.take(Asked::Heard(Told::Asked(question)));

        let view: Element<Asked> = teeth.asks_the_person().unwrap();
        let mut texts = Vec::new();

        collect_prose(&view, &mut texts);

        assert!(
            texts
                .iter()
                .any(|text| text == "Does Phone show this number?")
        );
        assert!(texts.iter().any(|text| text == "123 456"));
        assert_eq!(main_button_enabled(&view), Some(true));

        teeth.take(Asked::Answer(true));

        assert_eq!(heard.try_recv(), Ok(Answer::Yes));

        let (question, heard) = Question::asked(None, Asking::Join);

        teeth.take(Asked::Heard(Told::Asked(question)));

        let view: Element<Asked> = teeth.asks_the_person().unwrap();
        let mut texts = Vec::new();

        collect_prose(&view, &mut texts);

        assert!(
            texts
                .iter()
                .any(|text| text == "Pair with the other device?")
        );

        teeth.take(Asked::Answer(false));

        assert_eq!(heard.try_recv(), Ok(Answer::No));
    }
}
