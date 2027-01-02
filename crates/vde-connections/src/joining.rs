use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use vde_core::Secret;
use vde_status::{Domain, EapWay, Joining, Lock, Login, Nearby, Protection, Server};
use vde_toolkit::{
    Area, Button, Choice, Drops, Element, Password, Quick, Room, SecretTyping, Setting, Tone,
    Typing,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{network::Asked, shared::small, words};

const LONGEST_NAME: usize = 32;
const SHORTEST_PASSWORD: usize = 8;
const LONGEST_PASSWORD: usize = 63;
const FIELD: f32 = 32.0;
const BESIDE_A_NAME: u16 = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Open,
    #[default]
    Password,
    Account,
    AccountWithLongKeys,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WayIn {
    #[default]
    Peap,
    TtlsPap,
    TtlsMschapv2,
    Certificate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Identity,
    Domain,
    Anonymous,
    Authority,
    Certificate,
    Key,
}

#[derive(Clone, Debug)]
pub enum Told {
    Kind(Kind),
    WayIn(WayIn),
    Typed(Field, String),
    Password(Secret),
    KeyPassword(Secret),
    ShowThePassword,
    ShowMore(bool),
    OwnAuthority(bool),
    Unchecked(bool),
}

#[derive(Clone, Debug, Default)]
pub struct Form {
    pub seen: Option<Box<Nearby>>,
    pub kind: Kind,
    pub way: WayIn,
    name: String,
    identity: String,
    password: Secret,
    domain: String,
    is_domain_typed: bool,
    anonymous: String,
    authority: String,
    certificate: String,
    key: String,
    key_password: Secret,
    has_an_own_authority: bool,
    is_unchecked: bool,
    shows_more: bool,
    shows_the_password: bool,
    pub is_joining: bool,
    pub failed: Option<String>,
}

impl Form {
    pub fn hidden() -> Self {
        Self::default()
    }

    pub fn of(seen: Nearby) -> Self {
        let way = match seen.lock {
            Lock::StrongAccount => WayIn::Certificate,
            _ => WayIn::default(),
        };

        Self {
            seen: Some(Box::new(seen)),
            kind: Kind::Account,
            way,
            ..Self::default()
        }
    }

    fn takes_only_a_certificate(&self) -> bool {
        let is_seen_to = self
            .seen
            .as_ref()
            .is_some_and(|seen| seen.lock == Lock::StrongAccount);

        is_seen_to || self.kind == Kind::AccountWithLongKeys
    }

    pub fn name(&self) -> &str {
        self.seen.as_ref().map_or(&self.name, |seen| &seen.name)
    }

    pub fn take(&mut self, told: Told) {
        match told {
            Told::Kind(kind) => {
                let had_to_be_a_certificate = self.takes_only_a_certificate();

                self.kind = kind;

                if self.takes_only_a_certificate() {
                    self.way = WayIn::Certificate;
                } else if had_to_be_a_certificate {
                    self.way = WayIn::default();
                }
            }

            Told::WayIn(way) => self.way = way,
            Told::Typed(field, text) => self.typed(field, text),
            Told::Password(password) => self.password = password,
            Told::KeyPassword(password) => self.key_password = password,
            Told::ShowThePassword => self.shows_the_password = !self.shows_the_password,
            Told::ShowMore(shows) => self.shows_more = shows,
            Told::OwnAuthority(has_one) => self.has_an_own_authority = has_one,
            Told::Unchecked(is_unchecked) => self.is_unchecked = is_unchecked,
        }

        self.failed = None;
    }

    pub fn choose(&mut self, field: Field, path: &Path) {
        self.typed(field, path.to_string_lossy().into_owned());
    }

    pub fn forget_the_secrets(&mut self) {
        self.password.clear();
        self.key_password.clear();
        self.shows_the_password = false;
    }

    fn typed(&mut self, field: Field, text: String) {
        match field {
            Field::Name => self.name = text,

            Field::Identity => {
                if !self.is_domain_typed {
                    self.domain = Domain::of_the_account(&text)
                        .map(|domain| domain.name().to_owned())
                        .unwrap_or_default();
                }

                self.identity = text;
            }

            Field::Domain => {
                self.is_domain_typed = !text.is_empty();
                self.domain = text;
            }

            Field::Anonymous => self.anonymous = text,
            Field::Authority => self.authority = text,
            Field::Certificate => self.certificate = text,
            Field::Key => self.key = text,
        }
    }

    pub fn trouble(&self, field: Field) -> Option<&'static str> {
        match field {
            Field::Name => (self.name.len() > LONGEST_NAME).then(words::name_too_long),

            Field::Domain => (!self.domain.is_empty()
                && Domain::of_a_server(&self.domain).is_none())
            .then(words::not_a_domain),

            Field::Authority => not_a_whole_path(&self.authority),
            Field::Certificate => not_a_whole_path(&self.certificate),
            Field::Key => not_a_whole_path(&self.key),
            Field::Identity | Field::Anonymous => None,
        }
    }

    fn password_trouble(&self) -> Option<&'static str> {
        is_too_long(self.password.reveal()).then(words::password_too_long)
    }

    fn server(&self) -> Option<Server> {
        if self.is_unchecked {
            return Some(Server::Unchecked);
        }

        if !self.has_an_own_authority {
            return Domain::of_a_server(&self.domain).map(Server::System);
        }

        let domain = match self.domain.trim() {
            "" => None,
            typed => Some(Domain::of_a_server(typed)?),
        };

        Some(Server::Own {
            authority: a_whole_path(&self.authority)?,
            domain,
        })
    }

    fn login(&self) -> Option<Login> {
        let identity = self.identity.trim();
        let password = || (!self.password.is_empty()).then(|| self.password.clone());
        let way = match self.way {
            WayIn::Peap => EapWay::Peap(password()?),
            WayIn::TtlsPap => EapWay::TtlsPap(password()?),
            WayIn::TtlsMschapv2 => EapWay::TtlsMschapv2(password()?),
            WayIn::Certificate => EapWay::Certificate {
                certificate: a_whole_path(&self.certificate)?,
                key: a_whole_path(&self.key)?,
                key_password: self.key_password.clone(),
            },
        };

        Some(Login {
            identity: (!identity.is_empty()).then(|| identity.to_owned())?,
            anonymous: self.anonymous.trim().to_owned(),
            way,
            server: self.server()?,
        })
    }

    pub fn joining(&self) -> Option<Joining> {
        let name = self.name();

        if name.is_empty() || (self.seen.is_none() && name.len() > LONGEST_NAME) {
            return None;
        }

        let protection = match self.kind {
            Kind::Open => Protection::Open,

            Kind::Password => can_be_a_password(self.password.reveal())
                .then(|| Protection::Password(self.password.clone()))?,

            Kind::Account => Protection::Account(Box::new(self.login()?)),

            Kind::AccountWithLongKeys => Protection::AccountWithLongKeys(Box::new(self.login()?)),
        };

        Some(Joining {
            name: name.to_owned(),
            seen: self.seen.clone(),
            protection,
        })
    }

    pub fn view<M: Clone + From<Asked> + 'static>(&self) -> Element<M> {
        let mut parts = Vec::new();

        if self.seen.is_none() {
            let protections = [
                (common::none(), Kind::Open),
                (words::password(), Kind::Password),
                (words::account(), Kind::Account),
            ];

            parts.push(self.field(words::network_name(), Field::Name, true));
            parts.push(labelled(
                words::protection(),
                switcher(&protections, self.kind, Told::Kind),
            ));
        }

        match self.kind {
            Kind::Open => {}
            Kind::Password => parts.push(self.secret(words::password(), true)),
            Kind::Account | Kind::AccountWithLongKeys => self.account(&mut parts),
        }

        if let Some(why) = &self.failed {
            parts.push(Element::prose(why, Tone::Danger));
        }

        let connect = Element::Button(Button {
            text: if self.is_joining {
                words::connecting().to_owned()
            } else {
                common::connect().to_owned()
            },
            icon: None,
            is_main: true,
            means: self.can_join().then(|| M::from(Asked::Submit)),
        });

        parts.push(Element::answers(vec![
            Element::button(common::not_now(), M::from(Asked::NotNow)),
            connect,
        ]));

        Element::column(parts)
    }

    fn can_join(&self) -> bool {
        !self.is_joining && self.joining().is_some()
    }

    fn account<M: Clone + From<Asked> + 'static>(&self, parts: &mut Vec<Element<M>>) {
        parts.push(self.field(words::account_name(), Field::Identity, self.seen.is_some()));

        if self.way == WayIn::Certificate {
            parts.push(self.path(words::certificate_of_yours(), Field::Certificate));
            parts.push(self.path(words::key_of_yours(), Field::Key));
            parts.push(self.secret(words::key_password(), false));
        } else {
            parts.push(self.secret(words::password(), false));
        }

        if !self.is_unchecked {
            parts.push(Element::close(vec![
                self.field(words::server_domain(), Field::Domain, false),
                Element::prose(words::server_domain_hint(), Tone::Faint),
            ]));
        }
    }

    pub fn lines<M: Clone + From<Asked> + 'static>(&self, is_narrow: bool) -> Vec<Element<M>> {
        const BETWEEN: f32 = 8.0;
        const ABOVE_THE_ANSWERS: f32 = 4.0;

        let mut lines = Vec::new();

        if self.seen.is_none() {
            let securities = [
                (common::none(), Kind::Open),
                (words::by_a_password(), Kind::Password),
                (words::by_an_account(), Kind::Account),
                (
                    words::by_an_account_with_long_keys(),
                    Kind::AccountWithLongKeys,
                ),
            ];

            lines.push(self.typed_line(is_narrow, words::network_name(), Field::Name, true));
            lines.push(self.line(
                is_narrow,
                words::protection(),
                drop_down(&securities, self.kind, Told::Kind),
            ));
        }

        match self.kind {
            Kind::Open => {}
            Kind::Password => lines.push(self.secret_line(is_narrow, words::password())),

            Kind::Account | Kind::AccountWithLongKeys => {
                self.lines_of_an_account(is_narrow, &mut lines);
            }
        }

        if let Some(why) = &self.failed {
            lines.push(small(why, Tone::Danger));
        }

        let connect = Element::Button(Button {
            text: if self.is_joining {
                words::connecting().to_owned()
            } else {
                common::connect().to_owned()
            },
            icon: None,
            is_main: true,
            means: self.can_join().then(|| M::from(Asked::Submit)),
        });
        let answers = Element::apart(
            8,
            vec![
                Element::Spread,
                Element::button(common::cancel(), M::from(Asked::NotNow)),
                connect,
            ],
        );

        lines.push(Element::stacked(vec![
            Element::gap(ABOVE_THE_ANSWERS),
            answers,
        ]));

        let mut parted = Vec::with_capacity(lines.len() * 2);

        for (place, line) in lines.into_iter().enumerate() {
            if place > 0 {
                parted.push(Element::gap(BETWEEN));
            }

            parted.push(line);
        }

        parted
    }

    fn lines_of_an_account<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        lines: &mut Vec<Element<M>>,
    ) {
        let takes_the_keys = self.seen.is_some();

        lines.push(self.typed_line(
            is_narrow,
            words::account_name(),
            Field::Identity,
            takes_the_keys,
        ));

        if self.way == WayIn::Certificate {
            lines.push(self.path_line(
                is_narrow,
                words::certificate_of_yours(),
                Field::Certificate,
            ));
            lines.push(self.path_line(is_narrow, words::key_of_yours(), Field::Key));
            lines.push(self.secret_line(is_narrow, words::key_password()));
        } else {
            lines.push(self.secret_line(is_narrow, words::password()));
        }

        if !self.is_unchecked {
            let by = [(words::by_the_system(), false), (words::by_a_file(), true)];

            lines.push(self.line(
                is_narrow,
                words::check_the_server(),
                drop_down(&by, self.has_an_own_authority, Told::OwnAuthority),
            ));

            if self.has_an_own_authority {
                lines.push(self.path_line(is_narrow, words::authority_file(), Field::Authority));
            }

            lines.push(Element::stacked(vec![
                self.typed_line(is_narrow, words::server_domain(), Field::Domain, false),
                self.below(is_narrow, small(words::server_domain_hint(), Tone::Faint)),
            ]));
        }

        let fold = Setting::Folds {
            is_open: self.shows_more,
            turned: told(Told::ShowMore(!self.shows_more)),
        };

        lines.push(Element::setting(words::more(), "", fold, None));

        if self.shows_more {
            self.further_lines(is_narrow, lines);
        } else if self.is_unchecked {
            lines.push(small(words::unchecked_warning(), Tone::Danger));
        }
    }

    fn further_lines<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        lines: &mut Vec<Element<M>>,
    ) {
        let ways = [
            ("PEAP", WayIn::Peap),
            ("TTLS · PAP", WayIn::TtlsPap),
            ("TTLS · MSCHAPv2", WayIn::TtlsMschapv2),
            ("TLS", WayIn::Certificate),
        ];

        if !self.takes_only_a_certificate() {
            lines.push(self.line(
                is_narrow,
                words::way_in(),
                drop_down(&ways, self.way, Told::WayIn),
            ));
        }

        lines.push(self.typed_line(is_narrow, words::anonymous_name(), Field::Anonymous, false));
        lines.push(Element::setting(
            words::do_not_check(),
            words::unchecked_warning(),
            Setting::Switch {
                is_on: self.is_unchecked,
                turned: told(Told::Unchecked(!self.is_unchecked)),
            },
            None,
        ));
    }

    const fn room_for_a_name(&self) -> f32 {
        match self.kind {
            Kind::Open | Kind::Password => 104.0,
            Kind::Account | Kind::AccountWithLongKeys => 144.0,
        }
    }

    fn line<M>(&self, is_narrow: bool, name: &str, control: Element<M>) -> Element<M> {
        const BELOW_A_NAME: f32 = 4.0;

        let control = Element::as_tall_as(FIELD, control);

        if is_narrow {
            return Element::stacked(vec![
                small(name, Tone::Faint),
                Element::gap(BELOW_A_NAME),
                control,
            ]);
        }

        let name = Element::row(vec![Element::toned(name, Tone::Faint), Element::Spread]);

        Element::apart(
            BESIDE_A_NAME,
            vec![Element::at_most(self.room_for_a_name(), name), control],
        )
    }

    fn below<M>(&self, is_narrow: bool, element: Element<M>) -> Element<M> {
        let room = Room {
            before: if is_narrow {
                0.0
            } else {
                self.room_for_a_name() + f32::from(BESIDE_A_NAME)
            },
            above: 4.0,
            ..Room::default()
        };

        Element::with_room(room, element)
    }

    fn with_trouble_below<M>(
        &self,
        is_narrow: bool,
        line: Element<M>,
        trouble: Option<&'static str>,
    ) -> Element<M> {
        match trouble {
            Some(trouble) => Element::stacked(vec![
                line,
                self.below(is_narrow, small(trouble, Tone::Danger)),
            ]),

            None => line,
        }
    }

    fn typed_line<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        name: &str,
        field: Field,
        takes_the_keys: bool,
    ) -> Element<M> {
        let typing = Element::Typing(self.typing(field, takes_the_keys));

        self.with_trouble_below(
            is_narrow,
            self.line(is_narrow, name, typing),
            self.trouble(field),
        )
    }

    fn path_line<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        name: &str,
        field: Field,
    ) -> Element<M> {
        let typing = Element::as_tall_as(FIELD, Element::Typing(self.typing(field, false)));
        let choose = Element::button(words::choose_a_file(), M::from(Asked::Choose(field)));

        let both = Element::apart(8, vec![typing, choose]);

        self.with_trouble_below(
            is_narrow,
            self.line(is_narrow, name, both),
            self.trouble(field),
        )
    }

    fn secret_line<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        name: &str,
    ) -> Element<M> {
        let (secret, is_of_the_key) = self.secret_typing(false);
        let typing = SecretTyping {
            icon: None,
            unless_typed: if self.kind == Kind::Password {
                words::password_hint().to_owned()
            } else {
                String::new()
            },
            ..secret
        };
        let field = Element::from(Quick::Password(Password {
            typing,
            is_wrong: self.failed.is_some(),
            is_busy: false,
            show: Some(told(Told::ShowThePassword)),
        }));
        let trouble = self.password_trouble().filter(|_| !is_of_the_key);

        self.with_trouble_below(is_narrow, self.line(is_narrow, name, field), trouble)
    }

    fn typing<M: Clone + From<Asked> + 'static>(
        &self,
        field: Field,
        takes_the_keys: bool,
    ) -> Typing<M> {
        let (key, text) = match field {
            Field::Name => ("join name", &self.name),
            Field::Identity => ("join identity", &self.identity),
            Field::Domain => ("join domain", &self.domain),
            Field::Anonymous => ("join anonymous name", &self.anonymous),
            Field::Authority => ("join authority", &self.authority),
            Field::Certificate => ("join certificate", &self.certificate),
            Field::Key => ("join key", &self.key),
        };

        Typing {
            key: key.to_owned(),
            text: text.clone(),
            unless_typed: String::new(),
            icon: None,
            takes_the_keys,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| told(Told::Typed(field, text))),
            entered: self.can_join().then(|| M::from(Asked::Submit)),
        }
    }

    fn field<M: Clone + From<Asked> + 'static>(
        &self,
        name: &str,
        field: Field,
        takes_the_keys: bool,
    ) -> Element<M> {
        let typing = as_tall_as_a_password(Element::Typing(self.typing(field, takes_the_keys)));

        with_trouble(labelled(name, typing), self.trouble(field))
    }

    fn path<M: Clone + From<Asked> + 'static>(&self, name: &str, field: Field) -> Element<M> {
        let choose = Element::button(words::choose_a_file(), M::from(Asked::Choose(field)));

        let typing = as_tall_as_a_password(Element::Typing(self.typing(field, false)));
        let typed = Element::row(vec![typing, choose]);

        with_trouble(labelled(name, typed), self.trouble(field))
    }

    fn secret<M: Clone + From<Asked> + 'static>(
        &self,
        name: &str,
        takes_the_keys: bool,
    ) -> Element<M> {
        let (typing, is_of_the_key) = self.secret_typing(takes_the_keys);
        let typed = Quick::Password(Password {
            typing,
            is_wrong: self.failed.is_some(),
            is_busy: false,
            show: Some(told(Told::ShowThePassword)),
        });
        let trouble = self.password_trouble().filter(|_| !is_of_the_key);

        with_trouble(labelled(name, typed.into()), trouble)
    }

    fn secret_typing<M: Clone + From<Asked> + 'static>(
        &self,
        takes_the_keys: bool,
    ) -> (SecretTyping<M>, bool) {
        let is_of_the_key = matches!(self.kind, Kind::Account | Kind::AccountWithLongKeys)
            && self.way == WayIn::Certificate;
        let (key, text, typed): (_, _, fn(Secret) -> Told) = if is_of_the_key {
            ("join key password", &self.key_password, Told::KeyPassword)
        } else {
            ("join password", &self.password, Told::Password)
        };

        let typing = SecretTyping {
            key: key.to_owned(),
            text: text.clone(),
            unless_typed: String::new(),
            icon: Some(Icon::Lock),
            takes_the_keys,
            is_wide: true,
            is_hidden: !self.shows_the_password,
            typed: Rc::new(move |secret| self::told(typed(secret))),
            entered: self.can_join().then(|| M::from(Asked::Submit)),
        };

        (typing, is_of_the_key)
    }
}

fn told<M: From<Asked>>(told: Told) -> M {
    M::from(Asked::Told(told))
}

fn switcher<M: Clone + From<Asked> + 'static, T: Copy + PartialEq>(
    options: &[(&str, T)],
    chosen: T,
    means: fn(T) -> Told,
) -> Element<M> {
    let choices = options
        .iter()
        .map(|(text, value)| Choice {
            text: (*text).to_owned(),
            tone: Tone::Plain,
            means: told(means(*value)),
        })
        .collect();
    let chosen = options.iter().position(|(_, value)| *value == chosen);

    Element::Switcher(choices, chosen)
}

fn drop_down<M: Clone + From<Asked> + 'static, T: Copy + PartialEq + 'static>(
    options: &[(&str, T)],
    chosen: T,
    means: fn(T) -> Told,
) -> Element<M> {
    let text = options
        .iter()
        .find(|(_, value)| *value == chosen)
        .map(|(name, _)| (*name).to_owned())
        .unwrap_or_default();
    let entries: Vec<Entry<M>> = options
        .iter()
        .map(|(name, value)| Entry {
            means: told(means(*value)),
            icon: if *value == chosen {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: (*name).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();
    let drops = Drops::Menu(Rc::new(move || vec![entries.clone()]));

    let drop = Element::setting("", "", Setting::Drops { text, drops }, None);

    Area::of(
        format!("options {}", options[0].0),
        Element::as_tall_as(FIELD, drop),
    )
    .into()
}

fn as_tall_as_a_password<M>(typing: Element<M>) -> Element<M> {
    const PASSWORD: f32 = 34.0;

    Element::as_tall_as(PASSWORD, typing)
}

fn labelled<M>(name: &str, control: Element<M>) -> Element<M> {
    Element::close(vec![Element::label(name), control])
}

fn with_trouble<M>(control: Element<M>, trouble: Option<&'static str>) -> Element<M> {
    match trouble {
        Some(trouble) => Element::close(vec![control, Element::prose(trouble, Tone::Danger)]),
        None => control,
    }
}

fn a_whole_path(typed: &str) -> Option<PathBuf> {
    let path = Path::new(typed.trim());

    path.is_absolute().then(|| path.to_path_buf())
}

fn not_a_whole_path(typed: &str) -> Option<&'static str> {
    (!typed.is_empty() && a_whole_path(typed).is_none()).then(words::not_a_whole_path)
}

pub fn can_be_a_password(typed: &str) -> bool {
    typed.len() >= SHORTEST_PASSWORD && !is_too_long(typed)
}

fn is_too_long(typed: &str) -> bool {
    let is_a_key = typed.len() == 64 && typed.bytes().all(|byte| byte.is_ascii_hexdigit());

    typed.len() > LONGEST_PASSWORD && !is_a_key
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;
    use vde_status::{Domain, EapWay, Lock, Nearby, Protection, Server};

    use super::{Field, Form, Kind, Told, WayIn};

    fn typed(form: &mut Form, field: Field, text: &str) {
        form.take(Told::Typed(field, text.to_owned()));
    }

    fn password(form: &mut Form, text: &str) {
        form.take(Told::Password(Secret::of(text)));
    }

    fn account() -> Form {
        let mut form = Form::of(Nearby::unknown("eduroam", 80, Lock::Account));

        typed(&mut form, Field::Identity, "person@example.edu");
        password(&mut form, "secret");
        form
    }

    fn server(form: &Form) -> Server {
        match form.joining().unwrap().protection {
            Protection::Account(login) => login.server,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_domain_after_the_at_is_proposed_until_one_is_typed() {
        let mut form = account();

        assert_eq!(form.domain, "example.edu");

        typed(&mut form, Field::Identity, "person@other.edu");

        assert_eq!(form.domain, "other.edu");

        typed(&mut form, Field::Domain, "radius.other.edu");
        typed(&mut form, Field::Identity, "person@third.edu");

        assert_eq!(form.domain, "radius.other.edu");

        typed(&mut form, Field::Domain, "");
        typed(&mut form, Field::Identity, "person@fourth.edu");

        assert_eq!(form.domain, "fourth.edu");
    }

    #[test]
    fn an_account_cannot_be_joined_without_a_check_unless_that_was_switched_on() {
        let mut form = account();

        assert_eq!(
            server(&form),
            Server::System(Domain::of_a_server("example.edu").unwrap())
        );

        typed(&mut form, Field::Domain, "");

        assert!(form.joining().is_none());

        typed(&mut form, Field::Identity, "person");

        assert!(form.joining().is_none());

        typed(&mut form, Field::Domain, "edu");

        assert!(form.joining().is_none());
        assert!(form.trouble(Field::Domain).is_some());

        form.take(Told::OwnAuthority(true));

        assert!(form.joining().is_none());

        typed(&mut form, Field::Authority, "eduroam.pem");
        typed(&mut form, Field::Domain, "");

        assert!(form.joining().is_none());
        assert!(form.trouble(Field::Authority).is_some());

        typed(&mut form, Field::Authority, "/home/x/eduroam.pem");

        assert!(matches!(server(&form), Server::Own { domain: None, .. }));

        form.take(Told::OwnAuthority(false));

        assert!(form.joining().is_none());

        form.take(Told::Unchecked(true));

        assert_eq!(server(&form), Server::Unchecked);

        form.take(Told::Unchecked(false));

        assert!(form.joining().is_none());
    }

    #[test]
    fn a_certificate_of_the_person_needs_both_files_and_no_password() {
        let mut form = account();

        form.take(Told::WayIn(WayIn::Certificate));
        password(&mut form, "");

        assert!(form.joining().is_none());

        typed(&mut form, Field::Certificate, "/c.pem");
        typed(&mut form, Field::Key, "/k.pem");

        let Protection::Account(login) = form.joining().unwrap().protection else {
            panic!("an account");
        };

        assert!(matches!(
            login.way,
            EapWay::Certificate { ref key_password, .. } if key_password.is_empty()
        ));
    }

    #[test]
    fn a_network_with_keys_of_192_bits_is_joined_with_a_certificate_alone() {
        let mut form = Form::of(Nearby::unknown("Vault", 80, Lock::StrongAccount));

        typed(&mut form, Field::Identity, "person@example.edu");
        password(&mut form, "secret");

        assert_eq!(form.way, WayIn::Certificate);
        assert!(form.joining().is_none());

        typed(&mut form, Field::Certificate, "/c.pem");
        typed(&mut form, Field::Key, "/k.pem");

        assert!(matches!(
            form.joining().unwrap().protection,
            Protection::Account(login) if matches!(login.way, EapWay::Certificate { .. })
        ));
    }

    #[test]
    fn a_hidden_network_with_keys_of_192_bits_is_joined_once_both_files_are_there() {
        let mut form = Form::hidden();

        typed(&mut form, Field::Name, "Vault");
        form.take(Told::Kind(Kind::AccountWithLongKeys));
        typed(&mut form, Field::Identity, "person@example.edu");
        password(&mut form, "secret");

        assert_eq!(form.way, WayIn::Certificate);
        assert!(form.takes_only_a_certificate() && form.joining().is_none());

        typed(&mut form, Field::Certificate, "/c.pem");
        typed(&mut form, Field::Key, "/k.pem");

        let joining = form.joining().unwrap();

        assert!(joining.seen.is_none());
        assert!(matches!(
            joining.protection,
            Protection::AccountWithLongKeys(login)
                if matches!(login.way, EapWay::Certificate { .. })
        ));

        form.take(Told::Kind(Kind::Account));

        assert_eq!(form.way, WayIn::Peap);
    }

    #[test]
    fn a_hidden_network_needs_a_name_and_a_password_that_fits() {
        let mut form = Form::hidden();

        assert!(form.joining().is_none());

        typed(&mut form, Field::Name, "Cellar");

        assert!(form.joining().is_none());

        password(&mut form, "seven77");

        assert!(form.joining().is_none());

        password(&mut form, "eight888");

        assert!(form.joining().is_some());

        password(&mut form, &"x".repeat(64));

        assert!(form.joining().is_none());
        assert!(form.password_trouble().is_some());

        password(&mut form, &"a".repeat(64));

        assert!(form.joining().is_some());

        typed(&mut form, Field::Name, &"n".repeat(33));

        assert!(form.joining().is_none());
        assert!(form.trouble(Field::Name).is_some());

        typed(&mut form, Field::Name, "Cellar");
        form.take(Told::Kind(Kind::Open));

        let joining = form.joining().unwrap();

        assert_eq!(joining.protection, Protection::Open);
        assert!(joining.seen.is_none());
    }

    #[test]
    fn nothing_that_is_shown_of_the_form_says_a_secret_and_they_are_forgotten() {
        let mut form = account();

        form.take(Told::KeyPassword(Secret::of("hunter2")));
        password(&mut form, "hunter2");

        assert!(!format!("{form:?}").contains("hunter2"));
        assert!(!format!("{:?}", Told::Password(Secret::of("hunter2"))).contains("hunter2"));

        form.forget_the_secrets();

        assert!(form.password.is_empty() && form.key_password.is_empty());
    }
}
