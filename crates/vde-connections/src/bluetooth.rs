use std::{fmt, rc::Rc, sync::Arc};

use vde_core::Secret;
use vde_status::{Answer, Asking, Bluetooth, ListeningMode, Peer, Question, Radio, Sort, Told};
use vde_toolkit::{
    Awaited, Beside, Button, Element, End, Menus, Plate, Post, Quick, Row, RowEnd, SecretTyping,
    Sign, Title, Tone,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    buds,
    shared::{blank, framed, heading, opened, said},
    words,
};

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Told),
    Turn(bool),
    Join(Box<Peer>),
    Leave(Box<Peer>),
    Forget(Box<Peer>),
    Hear(Box<Peer>, ListeningMode),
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
    failed: Option<String>,
    unfolded: Option<String>,
    turning: Awaited,
    tells: Option<Tells>,
    is_open: bool,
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

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub const fn turning(&self) -> &Awaited {
        &self.turning
    }

    pub fn turned(&mut self, is_open: bool) {
        self.is_open = is_open;
        self.failed = None;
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

            Asked::Heard(Told::Failed(why)) => {
                if !self.turning.fail_now(why.clone()) {
                    self.failed = Some(why);
                }

                self.joining = None;
                self.typed.clear();
                self.question = None;
            }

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
                self.unfolded = None;

                if let Some(radio) = &self.radio {
                    radio.leave(*peer);
                }
            }

            Asked::Forget(peer) => {
                self.unfolded = None;

                if let Some(radio) = &self.radio {
                    radio.forget(*peer);
                }
            }

            Asked::Hear(peer, mode) => {
                self.failed = None;

                if let Some(radio) = &self.radio {
                    radio.hear(*peer, mode);
                }
            }

            Asked::Join(peer) => {
                self.failed = None;
                self.unfolded = None;
                self.joining = Some(peer.name.clone());

                if let Some(radio) = &self.radio {
                    radio.join(*peer);
                }
            }
        }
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

    fn what_failed(&self) -> Option<&str> {
        self.failed.as_deref().or_else(|| self.turning.failed())
    }

    fn heard(&mut self, state: Option<Bluetooth>) {
        let was_on = self.state.as_ref().is_some_and(|state| state.is_on);
        let is_on = state.as_ref().is_some_and(|state| state.is_on);

        self.state = state;
        self.turning.hear(is_on);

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
        let mut parts = vec![Quick::Title(title).into()];

        if let Some(why) = self.what_failed() {
            parts.push(said(why, Tone::Danger));
        }

        match &self.state {
            None => parts.push(blank(Icon::NoBluetooth, words::no_bluetooth(), "")),

            Some(state) => {
                if let Some(question) = &self.question {
                    parts.push(self.box_for(question));
                } else if self.turning.is_on(state.is_on) {
                    parts.push(Element::no_taller_than(
                        TALLEST_LIST,
                        "devices",
                        Element::close(self.rows(state)),
                    ));
                } else {
                    parts.push(blank(
                        Icon::NoBluetooth,
                        words::bluetooth_is_off(),
                        words::connect_again_once_on(),
                    ));
                }
            }
        }

        framed(parts, words::bluetooth_settings(), settings)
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
        let is_joining = self.joining.as_ref() == Some(&peer.name);
        let join = || M::from(Asked::Join(Box::new(peer.clone())));
        let leave = || M::from(Asked::Leave(Box::new(peer.clone())));
        let can_join = self.joining.is_none() && !peer.is_joined;
        let about = match (is_joining, peer.is_joined) {
            (true, _) => words::connecting(),
            (false, true) => words::connected(),
            (false, false) => "",
        };

        let end = match (is_joining, peer.is_joined, peer.is_known) {
            (true, ..) => RowEnd::Working,
            (false, true, _) => peer
                .battery
                .filter(|_| !buds::tells_its_charges(peer))
                .map_or(RowEnd::Nothing, RowEnd::Charge),
            (false, false, true) => RowEnd::More {
                at_rest: words::not_connected().to_owned(),
                means: M::from(Asked::Unfold(Box::new(peer.clone()))),
            },
            (false, false, false) if can_join => RowEnd::Press(words::pair().to_owned(), join()),
            (false, false, false) => RowEnd::Nothing,
        };
        let means = if peer.is_joined {
            Some(leave())
        } else {
            can_join.then(join)
        };

        let row: Element<M> = Quick::Row(Row {
            about: about.to_owned(),
            end,
            is_chosen: peer.is_joined,
            means,
            menu: menu_of(peer),
            ..Row::of(icon_of(peer.sort), &peer.name)
        })
        .into();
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

    pub fn view<M: Clone + From<Asked> + 'static>(&self) -> Element<M> {
        let Some(state) = &self.state else {
            return self.found();
        };
        let switch = Element::setting(
            common::bluetooth(),
            self.turning.word().unwrap_or_default(),
            self.turning
                .switch(state.is_on, |is_on| M::from(Asked::Turn(is_on))),
            None,
        );

        Element::column(vec![Element::Rows(vec![switch]), self.found()])
    }

    fn found<M: Clone + From<Asked> + 'static>(&self) -> Element<M> {
        let Some(state) = &self.state else {
            return Element::Hollow(
                Icon::NoBluetooth,
                words::no_bluetooth().to_owned(),
                words::no_bluetooth_about().to_owned(),
            );
        };
        let failed = self
            .what_failed()
            .map(|why| Element::prose(why, Tone::Danger));
        let rest = if let Some(question) = &self.question {
            let name = self.name_in(question);

            self.asked(question, name)
        } else if self.turning.is_on(state.is_on) {
            self.peers(state)
        } else {
            vec![Element::toned(words::turned_off(), Tone::Faint)]
        };

        Element::column(failed.into_iter().chain(rest).collect())
    }

    fn peers<M: Clone + From<Asked> + 'static>(&self, state: &Bluetooth) -> Vec<Element<M>> {
        let listed = |is_known: bool| -> Vec<Element<M>> {
            state
                .peers
                .iter()
                .filter(|peer| peer.is_known == is_known)
                .flat_map(|peer| std::iter::once(self.plate(peer)).chain(buds::card_of(peer)))
                .collect()
        };
        let mut parts = Vec::new();
        let (known, new) = (listed(true), listed(false));

        if !known.is_empty() {
            parts.push(Element::column(known));
        }

        parts.push(heading(words::nearby()));
        parts.push(if new.is_empty() {
            Element::toned(words::looking_for_devices(), Tone::Faint)
        } else {
            Element::column(new)
        });
        parts
    }

    fn plate<M: Clone + From<Asked> + 'static>(&self, peer: &Peer) -> Element<M> {
        let is_joining = self.joining.as_ref() == Some(&peer.name);
        let join = || M::from(Asked::Join(Box::new(peer.clone())));
        let can_join = self.joining.is_none() && !peer.is_joined;
        let battery = peer.battery.filter(|_| !buds::tells_its_charges(peer));
        let about = match (peer.is_joined, battery) {
            (true, Some(share)) => words::connected_charged(share),
            (true, None) => words::connected().to_owned(),
            (false, _) => String::new(),
        };

        let end = match (is_joining, peer.is_joined, peer.is_known) {
            (true, ..) => End::Told(words::connecting().to_owned()),
            (false, true, _) => End::Nothing,
            (false, false, true) => End::Told(words::not_connected().to_owned()),
            (false, false, false) if can_join => End::Press(words::pair().to_owned(), join()),
            (false, false, false) => End::Nothing,
        };
        let means = if peer.is_joined {
            Some(M::from(Asked::Leave(Box::new(peer.clone()))))
        } else {
            can_join.then(join)
        };

        Element::Plate(Plate {
            about,
            end,
            is_chosen: peer.is_joined,
            means,
            menu: menu_of(peer),
            ..Plate::of(icon_of(peer.sort), &peer.name)
        })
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

const fn icon_of(sort: Sort) -> Icon {
    match sort {
        Sort::Headphones => Icon::Headphones,
        Sort::Keyboard => Icon::Keys,
        Sort::Mouse => Icon::Mouse,
        Sort::Phone => Icon::Phone,
        Sort::Other => Icon::Bluetooth,
    }
}

fn menu_of<M: Clone + From<Asked> + 'static>(peer: &Peer) -> Option<Menus<M>> {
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
    use vde_status::{Answer, Asking, Bluetooth, Question, Told};
    use vde_toolkit::{Element, Quick};

    use super::{Asked, Teeth};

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

        teeth.take(Asked::Heard(Told::Failed("Blocked".to_owned())));

        assert!(!teeth.turning().is_on(false));
        assert_eq!(teeth.what_failed(), Some("Blocked"));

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

        let view: Element<Asked> = teeth.view();
        let mut texts = Vec::new();

        collect_prose(&view, &mut texts);

        assert!(texts.iter().any(|text| text == "Enter a PIN for Speaker"));
        assert!(has_typing(&view));
        assert_eq!(main_button_enabled(&view), Some(false));

        teeth.take(Asked::Answer(true));

        assert!(heard.try_recv().is_err());

        teeth.take(Asked::Typed(Secret::of("12345678901234567")));

        assert_eq!(main_button_enabled(&teeth.view::<Asked>()), Some(false));

        teeth.take(Asked::Typed(Secret::of("0482")));

        assert_eq!(main_button_enabled(&teeth.view::<Asked>()), Some(true));

        teeth.take(Asked::Answer(true));

        assert_eq!(heard.try_recv(), Ok(Answer::Text(Secret::of("0482"))));
        assert!(teeth.question.is_none());
        assert!(teeth.typed.is_empty());

        let (question, heard) = Question::asked(Some("Keyboard".to_owned()), Asking::Passkey);

        teeth.take(Asked::Heard(Told::Asked(question)));
        teeth.take(Asked::Typed(Secret::of("1000000")));

        assert_eq!(main_button_enabled(&teeth.view::<Asked>()), Some(false));

        teeth.take(Asked::Typed(Secret::of("004215")));

        assert_eq!(main_button_enabled(&teeth.view::<Asked>()), Some(true));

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
        teeth.take(Asked::Heard(Told::Failed("Wrong".to_owned())));

        assert!(teeth.typed.is_empty());
    }

    #[test]
    fn service_and_confirm_and_type_there_name_the_device_and_closing_answers_no() {
        let mut teeth = on_teeth();
        let (question, heard) =
            Question::asked(Some("Headphones".to_owned()), Asking::Service("sound"));

        teeth.take(Asked::Heard(Told::Asked(question)));

        let view: Element<Asked> = teeth.view();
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

        let view: Element<Asked> = teeth.view();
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

        let view: Element<Asked> = teeth.view();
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

        let view: Element<Asked> = teeth.view();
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
