use std::rc::Rc;

use vde_core::Secret;
use vde_status::{KeptOpenVpn, OpenVpnChange, PasswordChange, Tunnel};
use vde_toolkit::{Button, Desk, Element, Post, Setting, Tone, Typing};
use vde_words::common;

use super::{
    Asked as Network, labelled, listed,
    tunnel::{at_the_start, card, number_trouble, number_typed, secret, typed_number},
    with_trouble,
};
use crate::{Message, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Name,
    Servers,
    Port,
    Username,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Read(u64, Box<Result<KeptOpenVpn, String>>),
    Typed(Line, String),
    OverTcp(bool),
    Password(Secret),
    AskEachTime(bool),
    Save,
    Saved(u64, Box<Result<KeptOpenVpn, String>>),
    UseNow,
    Used(u64, Result<(), String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Typed {
    name: String,
    servers: String,
    port: String,
    is_over_tcp: bool,
    username: String,
    password: Secret,
    is_asked_each_time: bool,
}

pub struct Changing {
    tunnel: Tunnel,
    read: Option<Result<KeptOpenVpn, String>>,
    typed: Typed,
    is_saving: bool,
    is_saved: bool,
    is_using: bool,
    failed: Option<String>,
}

impl Typed {
    fn of(tunnel: &KeptOpenVpn) -> Self {
        Self {
            name: tunnel.name.clone(),
            servers: tunnel.servers.join(", "),
            port: typed_number(tunnel.port),
            is_over_tcp: tunnel.is_over_tcp,
            username: tunnel.username.clone(),
            password: Secret::default(),
            is_asked_each_time: false,
        }
    }

    fn trouble(&self, line: Line) -> Option<&'static str> {
        match line {
            Line::Name | Line::Username => None,
            Line::Servers => (!self.servers.trim().is_empty()
                && servers_of(&self.servers).is_none())
            .then(words::vpn_bad_server),
            Line::Port => number_trouble(&self.port),
        }
    }

    fn change(&self) -> Option<OpenVpnChange> {
        let name = self.name.trim();

        if name.is_empty() {
            return None;
        }

        let password = if self.is_asked_each_time {
            PasswordChange::AskedEachTime
        } else if self.password.is_empty() {
            PasswordChange::AsItIs
        } else {
            PasswordChange::Becomes(self.password.clone())
        };

        Some(OpenVpnChange {
            name: name.to_owned(),
            servers: servers_of(&self.servers)?,
            port: number_typed(&self.port)?,
            is_over_tcp: self.is_over_tcp,
            username: self.username.trim().to_owned(),
            password,
        })
    }
}

impl Changing {
    pub fn of(tunnel: Tunnel) -> Self {
        Self {
            tunnel,
            read: None,
            typed: Typed::default(),
            is_saving: false,
            is_saved: false,
            is_using: false,
            failed: None,
        }
    }

    #[cfg(test)]
    pub fn showing(tunnel: Tunnel, read: KeptOpenVpn) -> Self {
        let mut changing = Self::of(tunnel);

        changing.took(Ok(read));
        changing
    }

    pub fn fail(&mut self, why: String) {
        self.failed = Some(why);
    }

    pub fn read(&self, turn: u64, post: Post<Message>) {
        self.tunnel.clone().read_openvpn(move |read| {
            let read = read.map_err(|why| why.to_string());

            post.send(told(Asked::Read(turn, Box::new(read))));
        });
    }

    pub fn take(&mut self, asked: Asked, turn: u64, desk: &mut Desk<Message>) {
        match asked {
            Asked::Read(of, read) if of == turn => self.took(*read),

            Asked::Saved(of, saved) if of == turn => {
                self.is_saving = false;

                match *saved {
                    Ok(saved) => {
                        self.took(Ok(saved));
                        self.is_saved = true;
                    }

                    Err(why) => self.failed = Some(why),
                }
            }

            Asked::Used(of, done) if of == turn => {
                self.is_using = false;

                match done {
                    Ok(()) => self.is_saved = false,
                    Err(why) => self.failed = Some(why),
                }
            }

            Asked::Read(..) | Asked::Saved(..) | Asked::Used(..) => {}

            Asked::Save => self.save(turn, desk.post()),
            Asked::UseNow => self.use_now(turn, desk.post()),
            asked => self.edit(asked),
        }
    }

    fn took(&mut self, read: Result<KeptOpenVpn, String>) {
        if let Ok(tunnel) = &read {
            self.typed = Typed::of(tunnel);
        }

        self.read = Some(read);
    }

    fn edit(&mut self, asked: Asked) {
        let typed = &mut self.typed;

        match asked {
            Asked::Typed(line, text) => {
                let field = match line {
                    Line::Name => &mut typed.name,
                    Line::Servers => &mut typed.servers,
                    Line::Port => &mut typed.port,
                    Line::Username => &mut typed.username,
                };

                *field = text;
            }

            Asked::OverTcp(is_over_tcp) => typed.is_over_tcp = is_over_tcp,
            Asked::Password(password) => typed.password = password,

            Asked::AskEachTime(is_asked_each_time) => {
                typed.is_asked_each_time = is_asked_each_time;
                typed.password.clear();
            }

            _ => return,
        }

        self.failed = None;
        self.is_saved = false;
    }

    fn changed(&self) -> Option<OpenVpnChange> {
        let Some(Ok(read)) = &self.read else {
            return None;
        };

        self.typed
            .change()
            .filter(|_| self.typed != Typed::of(read) && !self.is_saving)
    }

    fn save(&mut self, turn: u64, post: Post<Message>) {
        let (Some(change), Some(Ok(read))) = (self.changed(), &self.read) else {
            return;
        };
        let read = read.clone();

        self.is_saving = true;
        self.failed = None;

        read.save(change, move |saved| {
            let saved = saved.map_err(|why| why.to_string());

            post.send(told(Asked::Saved(turn, Box::new(saved))));
        });
    }

    fn use_now(&mut self, turn: u64, post: Post<Message>) {
        let Some(Ok(read)) = &self.read else {
            return;
        };

        if self.is_using {
            return;
        }

        self.is_using = true;
        self.failed = None;

        read.clone().use_now(move |done| {
            let done = done.map_err(|why| why.to_string());

            post.send(told(Asked::Used(turn, done)));
        });
    }

    pub fn name(&self) -> &str {
        &self.tunnel.name
    }

    pub fn view(&self, is_removed: bool) -> Element<Message> {
        let mut parts = Vec::new();

        match &self.read {
            None => parts.push(Element::toned(words::network_reading(), Tone::Faint)),
            Some(Err(why)) => parts.push(Element::prose(why, Tone::Danger)),
            Some(Ok(read)) => self.fields(read, &mut parts, is_removed),
        }

        Element::column(parts)
    }

    fn fields(&self, read: &KeptOpenVpn, parts: &mut Vec<Element<Message>>, is_removed: bool) {
        let typed = &self.typed;
        let protocols = [("UDP", false), ("TCP", true)];

        let protocol = Setting::Choice {
            options: protocols
                .iter()
                .map(|(name, is_over_tcp)| ((*name).to_owned(), told(Asked::OverTcp(*is_over_tcp))))
                .collect(),
            chosen: protocols
                .iter()
                .position(|(_, is_over_tcp)| *is_over_tcp == typed.is_over_tcp),
        };

        parts.push(card(vec![
            self.field(common::name(), Line::Name, &typed.name, ""),
            self.field(
                words::vpn_server(),
                Line::Servers,
                &typed.servers,
                "vpn.example.com",
            ),
            self.field(words::vpn_server_port(), Line::Port, &typed.port, "1194"),
            Element::setting(words::vpn_protocol(), "", protocol, None),
        ]));

        if read.wants_a_name {
            parts.push(card(self.account(read)));
        }

        if let Some(why) = &self.failed {
            parts.push(Element::prose(why, Tone::Danger));
        }

        if self.is_saved {
            let use_now = Element::Button(Button {
                text: if self.is_using {
                    words::network_connecting().to_owned()
                } else {
                    words::network_use_now().to_owned()
                },
                icon: None,
                is_main: true,
                means: (!self.is_using).then(|| told(Asked::UseNow)),
            });

            parts.push(Element::prose(words::vpn_saved_line(), Tone::Faint));
            parts.push(Element::answers(vec![use_now]));
        }

        let asks_to_remove = Message::Networks(Network::AskToRemove(Box::new(self.tunnel.clone())));
        let remove = Element::Button(Button {
            text: if is_removed {
                words::vpn_removing().to_owned()
            } else {
                words::vpn_remove().to_owned()
            },
            icon: None,
            is_main: false,
            means: (!is_removed).then_some(asks_to_remove),
        });
        let save = Element::Button(Button {
            text: if self.is_saving {
                words::network_saving().to_owned()
            } else {
                common::save().to_owned()
            },
            icon: None,
            is_main: !self.is_saved,
            means: self.changed().map(|_| told(Asked::Save)),
        });

        parts.push(Element::row(vec![remove, Element::Spread, save]));
    }

    fn account(&self, read: &KeptOpenVpn) -> Vec<Element<Message>> {
        const ABOVE_THE_BUTTON: f32 = 8.0;

        let typed = &self.typed;
        let unless_typed = if read.keeps_the_password && !typed.is_asked_each_time {
            words::vpn_password_kept()
        } else {
            words::vpn_password_asked()
        };

        let mut password = vec![secret(
            "openvpn password".to_owned(),
            &typed.password,
            unless_typed,
            |password| told(Asked::Password(password)),
        )];

        if read.keeps_the_password {
            let (text, asks) = if typed.is_asked_each_time {
                (words::vpn_keep_the_key(), false)
            } else {
                (words::vpn_ask_each_time(), true)
            };

            password.push(Element::gap(ABOVE_THE_BUTTON));
            password.push(at_the_start(text, told(Asked::AskEachTime(asks))));
        }

        vec![
            self.field(words::vpn_username(), Line::Username, &typed.username, ""),
            labelled(words::vpn_password(), Element::stacked(password)),
        ]
    }

    fn field(&self, name: &str, line: Line, text: &str, unless_typed: &str) -> Element<Message> {
        let typing = Element::Typing(Typing {
            key: format!("openvpn {line:?}"),
            text: text.to_owned(),
            unless_typed: unless_typed.to_owned(),
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| told(Asked::Typed(line, text))),
            entered: self.changed().map(|_| told(Asked::Save)),
        });

        with_trouble(labelled(name, typing), self.typed.trouble(line))
    }
}

fn told(asked: Asked) -> Message {
    Message::Networks(Network::OpenVpnTunnel(asked))
}

fn servers_of(typed: &str) -> Option<Vec<String>> {
    let servers = listed(typed);
    let is_one = |server: &String| {
        server
            .chars()
            .all(|letter| letter.is_alphanumeric() || ".-_:[]".contains(letter))
    };

    (!servers.is_empty() && servers.iter().all(is_one)).then_some(servers)
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;
    use vde_status::{KeptOpenVpn, PasswordChange, Tunnel};

    use super::{Asked, Changing, Line};

    fn kept() -> KeptOpenVpn {
        let mut kept = KeptOpenVpn::unknown("Work", vec!["vpn.example.com".to_owned()]);

        kept.port = 443;
        kept.is_over_tcp = true;
        kept.wants_a_name = true;
        kept.username = "nora".to_owned();
        kept.keeps_the_password = true;
        kept
    }

    fn page() -> Changing {
        Changing::showing(Tunnel::unknown("Work"), kept())
    }

    fn typed(page: &mut Changing, line: Line, text: &str) {
        page.edit(Asked::Typed(line, text.to_owned()));
    }

    #[test]
    fn what_was_read_and_not_touched_is_nothing_to_save() {
        let page = page();

        assert!(page.changed().is_none());

        let change = page.typed.change().unwrap();

        assert_eq!(
            (change.port, change.is_over_tcp, change.username.as_str()),
            (443, true, "nora")
        );
        assert!(matches!(change.password, PasswordChange::AsItIs));
    }

    #[test]
    fn every_field_is_checked_as_it_is_typed_and_nothing_wrong_is_saved() {
        for (line, wrong) in [
            (Line::Name, "  "),
            (Line::Servers, ""),
            (Line::Servers, "not a server!"),
            (Line::Port, "70000"),
        ] {
            let mut page = page();

            typed(&mut page, line, wrong);

            assert!(page.changed().is_none(), "{line:?} {wrong:?}");
        }

        let mut page = page();

        typed(&mut page, Line::Servers, "one.example.com, [fd00::1]:1194");
        typed(&mut page, Line::Port, "");
        page.edit(Asked::OverTcp(false));

        let change = page.changed().unwrap();

        assert_eq!(change.servers, ["one.example.com", "[fd00::1]:1194"]);
        assert_eq!((change.port, change.is_over_tcp), (0, false));
    }

    #[test]
    fn a_password_is_replaced_or_asked_for_each_time_only_where_that_is_said() {
        let mut page = page();

        page.edit(Asked::Password(Secret::of("new one")));

        assert!(matches!(
            page.changed().unwrap().password,
            PasswordChange::Becomes(password) if password.reveal() == "new one"
        ));

        page.edit(Asked::AskEachTime(true));

        assert!(matches!(
            page.changed().unwrap().password,
            PasswordChange::AskedEachTime
        ));

        page.edit(Asked::AskEachTime(false));

        assert!(page.changed().is_none());
    }
}
