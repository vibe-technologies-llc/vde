use std::{
    collections::HashMap,
    env,
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    rc::Rc,
    thread,
};

use vde_core::{Picture, Secret};
use vde_password::{
    People as Known, administrators, may_log_in_by_themselves, picture_of,
    who_logs_in_by_themselves,
};
use vde_status::{Account, AccountDeed, Asks, Served, accounts};
use vde_toolkit::{
    Awaited, Desk, Dialog, Drawn, Drops, Element, Post, SecretTyping, Setting, Tone, Typing,
    widgets::{Entry, Icon, Ink, Question, mixed},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    password::{Strength, hashed, judged},
    sheet::{Row, Sheet},
    words,
};

#[derive(Clone, Debug)]
pub enum Asked {
    Local(Box<Local>),
    Heard(Served<Vec<Account>, AccountDeed>),
    Faces(HashMap<String, Picture>),
    Unfold(u32),
    TypeName(String),
    KeepName,
    ChoosePicture,
    PictureReady(PathBuf),
    TakeAwayPicture,
    ChangePassword(u32),
    Hashed(Meant, Secret),
    Add,
    Close,
    TypeCalled(String),
    TypeAccount(String),
    TypeFirst(Secret),
    TypeAgain(Secret),
    AddAnAdministrator(bool),
    Confirm,
    SetAdministrator(u32, bool),
    WithFiles(bool),
    AskToRemove(u32),
    Remove(u32, bool),
    Failed(String),
    LogsInByItself(Option<String>),
}

#[derive(Clone, Debug, Default)]
pub struct Local {
    pub me: Option<u32>,
    pub people: Vec<Account>,
    pub by_itself: Option<ByItself>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ByItself {
    pub named: Option<String>,
    pub offered: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
enum Unmade {
    #[error("{}", words::people_picture_not_read(source))]
    NotRead {
        #[source]
        source: vde_picture::Error,
    },
    #[error("{}", words::people_picture_not_made(source))]
    NotWritten {
        #[source]
        source: io::Error,
    },
    #[error("{}", words::people_picture_no_place())]
    NoPlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameTrouble {
    BadStart,
    BadLetter,
    TooLong,
    Taken,
}

#[derive(Clone, Debug, Default)]
struct Twice {
    first: Secret,
    again: Secret,
    is_working: bool,
    failed: Option<String>,
}

#[derive(Clone, Debug)]
enum Form {
    Password {
        of: u32,
        twice: Twice,
    },
    Adding {
        called: String,
        name: String,
        is_name_typed: bool,
        is_administrator: bool,
        twice: Twice,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meant {
    Password(u32),
    Add {
        name: String,
        called: String,
        is_administrator: bool,
    },
}

#[derive(Default)]
pub struct People {
    local: Local,
    service: Option<Option<Vec<Account>>>,
    asks: Option<Asks<AccountDeed>>,
    faces: HashMap<String, Picture>,
    unfolded: Option<u32>,
    typed_name: Option<String>,
    form: Option<Form>,
    takes_the_files: bool,
    administrators: HashMap<u32, Awaited>,
}

impl NameTrouble {
    fn told(self) -> &'static str {
        match self {
            Self::BadStart => words::people_name_start(),
            Self::BadLetter => words::people_name_letters(),
            Self::TooLong => words::people_name_long(),
            Self::Taken => words::people_name_taken(),
        }
    }
}

impl Meant {
    fn deed(self, hash: Secret) -> AccountDeed {
        match self {
            Self::Password(number) => AccountDeed::Password(number, hash),

            Self::Add {
                name,
                called,
                is_administrator,
            } => AccountDeed::Add {
                name,
                called,
                is_administrator,
                hash,
            },
        }
    }
}

impl Form {
    fn twice(&mut self) -> &mut Twice {
        match self {
            Self::Password { twice, .. } | Self::Adding { twice, .. } => twice,
        }
    }

    fn is_answered_by(&self, deed: &AccountDeed) -> bool {
        match (self, deed) {
            (Self::Password { of, .. }, AccountDeed::Password(number, _)) => of == number,
            (Self::Adding { name, .. }, AccountDeed::Add { name: added, .. }) => name == added,
            _ => false,
        }
    }
}

impl People {
    pub fn look(&mut self, post: &Post<Message>) {
        self.typed_name = None;
        look_at_those_known(post.clone());

        if let Some(asks) = &self.asks {
            asks.looks();
            return;
        }

        let post = post.clone();

        self.asks = Some(accounts(numbers_known_here, move |heard| {
            post.send(Message::People(Asked::Heard(heard)))
        }));
    }

    pub fn leave(&mut self) {
        self.form = None;
        self.unfolded = None;
        self.typed_name = None;
        self.takes_the_files = false;
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Local(local) => {
                self.local = *local;
                self.look_at_the_faces(&desk.post());
            }

            Asked::Heard(Served::Now(service)) => {
                self.service = Some(service);
                self.hear_of_the_administrators();
                self.look_at_the_faces(&desk.post());
            }

            Asked::Heard(Served::Answered(deed, outcome)) => {
                self.answered(&deed, outcome, desk);
            }

            Asked::Faces(faces) => self.faces = faces,

            Asked::ChoosePicture => choose_a_picture(desk.post()),

            Asked::Failed(told) => desk.say(told),

            Asked::LogsInByItself(name) => asks_to_log_in_by_itself(name, desk.post()),

            Asked::AskToRemove(number) => {
                if let Some(question) = self.removal(number) {
                    desk.ask(question);
                }
            }

            Asked::Confirm => {
                if let Some((meant, password)) = self.meant() {
                    self.work();
                    hash(meant, password, desk.post());
                }
            }

            asked => {
                if let Some(deed) = self.deed_of(asked)
                    && let Some(asks) = &self.asks
                {
                    asks.does(deed);
                }
            }
        }
    }

    fn deed_of(&mut self, asked: Asked) -> Option<AccountDeed> {
        match asked {
            Asked::Unfold(number) => {
                self.takes_the_files = false;
                self.unfolded = (self.unfolded != Some(number)).then_some(number);
            }

            Asked::TypeName(name) => self.typed_name = Some(name),

            Asked::KeepName => {
                let me = self.local.me?;
                let called = self.typed_name.as_ref()?.trim().to_owned();

                if !is_a_full_name(&called) {
                    return None;
                }

                self.typed_name = None;
                self.known_mut(me)?.called.clone_from(&called);

                return Some(AccountDeed::Call(me, called));
            }

            Asked::PictureReady(path) => {
                return Some(AccountDeed::Picture(self.local.me?, Some(path)));
            }

            Asked::TakeAwayPicture => {
                return Some(AccountDeed::Picture(self.local.me?, None));
            }

            Asked::Hashed(meant, hash) => {
                let (now, twice) = self.said_in_the_form()?;

                return (twice.is_working && now == meant).then(|| meant.deed(hash));
            }

            Asked::ChangePassword(of) => {
                self.form = Some(Form::Password {
                    of,
                    twice: Twice::default(),
                });
            }

            Asked::Add => {
                self.form = Some(Form::Adding {
                    called: String::new(),
                    name: String::new(),
                    is_name_typed: false,
                    is_administrator: false,
                    twice: Twice::default(),
                });
            }

            Asked::Close => self.form = None,

            Asked::TypeCalled(typed) => {
                if let Some(Form::Adding {
                    called,
                    name,
                    is_name_typed,
                    ..
                }) = &mut self.form
                {
                    if !*is_name_typed {
                        *name = suggested_name(&typed);
                    }

                    *called = typed;
                }
            }

            Asked::TypeAccount(typed) => {
                if let Some(Form::Adding {
                    name,
                    is_name_typed,
                    ..
                }) = &mut self.form
                {
                    *is_name_typed = !typed.is_empty();
                    *name = typed;
                }
            }

            Asked::TypeFirst(typed) => {
                let twice = self.form.as_mut()?.twice();

                twice.first = typed;
                twice.failed = None;
            }

            Asked::TypeAgain(typed) => {
                let twice = self.form.as_mut()?.twice();

                twice.again = typed;
                twice.failed = None;
            }

            Asked::AddAnAdministrator(is_one) => {
                if let Some(Form::Adding {
                    is_administrator, ..
                }) = &mut self.form
                {
                    *is_administrator = is_one;
                }
            }

            Asked::SetAdministrator(number, is_one) => {
                let is_so = self.known_mut(number)?.is_administrator;

                self.administrators
                    .entry(number)
                    .or_default()
                    .begin(is_one, is_so);

                return Some(AccountDeed::Administrator(number, is_one));
            }

            Asked::WithFiles(takes_them) => self.takes_the_files = takes_them,

            Asked::Remove(number, with_files) => {
                self.unfolded = None;
                self.takes_the_files = false;

                return Some(AccountDeed::Remove { number, with_files });
            }

            Asked::Local(_)
            | Asked::Heard(_)
            | Asked::Faces(_)
            | Asked::ChoosePicture
            | Asked::AskToRemove(_)
            | Asked::Confirm
            | Asked::Failed(_)
            | Asked::LogsInByItself(_) => {}
        }

        None
    }

    fn hear_of_the_administrators(&mut self) {
        let Some(Some(accounts)) = &self.service else {
            return;
        };

        self.administrators.retain(|number, awaited| {
            let Some(one) = accounts.iter().find(|one| one.number == *number) else {
                return false;
            };

            awaited.hear(one.is_administrator);
            awaited.is_working()
        });
    }

    fn answered(
        &mut self,
        deed: &AccountDeed,
        outcome: Result<(), vde_status::NotDone>,
        desk: &mut Desk<Message>,
    ) {
        if let AccountDeed::Picture(_, Some(made)) = deed {
            let made = made.clone();

            thread::spawn(move || fs::remove_file(made));
        }

        let is_of_the_form = self
            .form
            .as_ref()
            .is_some_and(|form| form.is_answered_by(deed));

        if let AccountDeed::Administrator(number, is_one) = deed {
            if outcome.is_ok()
                && let Some(known) = self.known_mut(*number)
            {
                known.is_administrator = *is_one;
            }

            self.administrators.remove(number);
        }

        match outcome {
            Ok(()) => {
                if is_of_the_form {
                    self.form = None;
                }

                match deed {
                    AccountDeed::Password(..) => desk.say(words::people_password_changed()),
                    AccountDeed::Add { called, .. } => desk.say(words::people_added(called)),
                    AccountDeed::Picture(..) => self.look_at_the_faces(&desk.post()),
                    _ => {}
                }
            }

            Err(why) => {
                let is_added = matches!(why, vde_status::NotDone::PasswordNotSet { .. });

                match &mut self.form {
                    Some(form) if is_of_the_form && !is_added => {
                        let twice = form.twice();

                        twice.is_working = false;
                        twice.failed = Some(why.to_string());
                    }

                    form => {
                        if is_of_the_form {
                            *form = None;
                        }

                        desk.say(why.to_string());
                    }
                }
            }
        }
    }

    fn members(&self) -> Vec<&Account> {
        let mut all: Vec<&Account> = match &self.service {
            Some(Some(accounts)) => accounts.iter().collect(),
            _ => self.local.people.iter().collect(),
        };

        all.sort_by_cached_key(|one| {
            (
                Some(one.number) != self.local.me,
                one.called.to_lowercase(),
                one.number,
            )
        });
        all
    }

    fn member(&self, number: u32) -> Option<&Account> {
        self.members().into_iter().find(|one| one.number == number)
    }

    fn me(&self) -> Option<&Account> {
        self.member(self.local.me?)
    }

    fn known_mut(&mut self, number: u32) -> Option<&mut Account> {
        self.service
            .as_mut()?
            .as_mut()?
            .iter_mut()
            .find(|one| one.number == number)
    }

    fn can_change(&self) -> bool {
        matches!(self.service, Some(Some(_)))
    }

    fn can_manage(&self) -> bool {
        self.can_change() && self.me().is_some_and(|me| me.is_administrator)
    }

    fn look_at_the_faces(&self, post: &Post<Message>) {
        let names: Vec<String> = self
            .members()
            .into_iter()
            .map(|one| one.name.clone())
            .collect();
        let post = post.clone();

        thread::spawn(move || post.send(Message::People(Asked::Faces(faces_of(names)))));
    }

    fn removal(&self, number: u32) -> Option<Question<Message>> {
        let one = self.member(number)?;
        let about = if self.takes_the_files {
            words::people_remove_with_files()
        } else {
            words::people_remove_keeping_files()
        };

        let question = Question::new(
            words::people_remove_title(&one.called),
            about.to_owned(),
            words::people_remove_yes(),
            Message::People(Asked::Remove(number, self.takes_the_files)),
        );

        Some(question.or(common::cancel()).unless_sure())
    }

    fn name_trouble(&self, name: &str) -> Option<NameTrouble> {
        const LONGEST: usize = 32;

        let starts = name
            .chars()
            .next()
            .is_none_or(|first| first.is_ascii_lowercase() || first == '_');

        if !starts {
            Some(NameTrouble::BadStart)
        } else if !name.chars().all(|letter| {
            letter.is_ascii_lowercase() || letter.is_ascii_digit() || "_-".contains(letter)
        }) {
            Some(NameTrouble::BadLetter)
        } else if name.len() > LONGEST {
            Some(NameTrouble::TooLong)
        } else if self.members().iter().any(|one| one.name == name) {
            Some(NameTrouble::Taken)
        } else {
            None
        }
    }

    fn said_in_the_form(&self) -> Option<(Meant, &Twice)> {
        Some(match self.form.as_ref()? {
            Form::Password { of, twice } => (Meant::Password(*of), twice),

            Form::Adding {
                called,
                name,
                is_administrator,
                twice,
                ..
            } => {
                let called = called.trim().to_owned();

                if !is_a_full_name(&called) || name.is_empty() || self.name_trouble(name).is_some()
                {
                    return None;
                }

                let meant = Meant::Add {
                    name: name.clone(),
                    called,
                    is_administrator: *is_administrator,
                };

                (meant, twice)
            }
        })
    }

    fn meant(&self) -> Option<(Meant, Secret)> {
        let (meant, twice) = self.said_in_the_form()?;
        let is_ready = !twice.is_working && !twice.first.is_empty() && twice.first == twice.again;

        is_ready.then(|| (meant, twice.first.clone()))
    }

    fn work(&mut self) {
        if let Some(form) = &mut self.form {
            let twice = form.twice();

            twice.is_working = true;
            twice.failed = None;
        }
    }

    pub fn dialog(&self) -> Option<Dialog<Message>> {
        const WIDE: f32 = 380.0;

        let (title, icon, parts, confirm) = match self.form.as_ref()? {
            Form::Password { of, twice } => {
                let one = self.member(*of)?;
                let title = if Some(*of) == self.local.me {
                    words::people_change_password().to_owned()
                } else {
                    words::people_set_password(&one.called)
                };
                let names = [one.name.as_str(), one.called.as_str()];
                let parts = typed_twice(twice, &names, true);

                (title, Icon::Key, parts, words::people_change())
            }

            Form::Adding {
                called,
                name,
                is_administrator,
                twice,
                ..
            } => {
                let mut parts = vec![
                    Element::toned(words::people_full_name(), Tone::Faint),
                    Element::Typing(typing(
                        "full name of the new person",
                        called,
                        "",
                        true,
                        Asked::TypeCalled,
                    )),
                    Element::toned(words::people_account_name(), Tone::Faint),
                    Element::Typing(typing(
                        "account of the new person",
                        name,
                        "",
                        false,
                        Asked::TypeAccount,
                    )),
                ];

                if let Some(trouble) = self.name_trouble(name) {
                    parts.push(Element::prose(trouble.told(), Tone::Danger));
                }

                parts.extend(typed_twice(twice, &[name, called], false));
                parts.push(Element::Rows(vec![Element::setting(
                    words::people_administrator(),
                    words::people_administrator_about(),
                    Setting::Switch {
                        is_on: *is_administrator,
                        turned: Message::People(Asked::AddAnAdministrator(!is_administrator)),
                    },
                    None,
                )]));

                let title = words::people_add_title().to_owned();

                (title, Icon::Person, parts, words::people_add())
            }
        };
        let confirm = Element::Button(vde_toolkit::Button {
            text: confirm.to_owned(),
            icon: None,
            is_main: true,
            means: self
                .meant()
                .is_some()
                .then_some(Message::People(Asked::Confirm)),
        });
        let answers = Element::answers(vec![
            Element::button(common::not_now(), Message::People(Asked::Close)),
            confirm,
        ]);

        Some(Dialog {
            title,
            icon,
            view: Element::column(parts.into_iter().chain([answers]).collect()),
            wide: WIDE,
            tall: 0.0,
            closed: Message::People(Asked::Close),
        })
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let page = &app.people;

    sheet.group("", own_rows(page));

    let others: Vec<Row> = page
        .members()
        .into_iter()
        .filter(|one| Some(one.number) != page.local.me)
        .flat_map(|one| rows_of(page, one))
        .collect();

    if !others.is_empty() {
        sheet.group(words::people_others(), others);
    }

    if page.can_manage() {
        let add = Setting::Press {
            text: words::people_add_ellipsis().to_owned(),
            means: Some(Message::People(Asked::Add)),
        };

        sheet.group(
            "",
            vec![row(
                words::people_add_title(),
                words::people_add_about(),
                add,
                None,
            )],
        );
    }

    if let Some(by_itself) = &page.local.by_itself {
        sheet.group("", vec![row_of_by_itself(page, by_itself)]);
        sheet.free(
            "",
            Element::prose(words::people_by_itself_means(), Tone::Faint),
        );
    }

    if matches!(page.service, Some(None)) {
        sheet.free("", Element::prose(words::people_no_service(), Tone::Faint));
    }
}

fn row_of_by_itself(page: &People, by_itself: &ByItself) -> Row {
    let called = |name: &str| {
        page.members()
            .into_iter()
            .find(|one| one.name == name)
            .map_or_else(|| name.to_owned(), |one| one.called.clone())
    };
    let choice = |name: Option<&String>| Entry {
        means: Message::People(Asked::LogsInByItself(name.cloned())),
        icon: if name == by_itself.named.as_ref() {
            Icon::Check
        } else {
            Icon::Blank
        },
        text: name.map_or_else(|| words::people_nobody().to_owned(), |name| called(name)),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };
    let entries: Vec<Entry<Message>> = std::iter::once(choice(None))
        .chain(by_itself.offered.iter().map(|name| choice(Some(name))))
        .collect();
    let chosen = by_itself
        .named
        .as_deref()
        .map_or_else(|| words::people_nobody().to_owned(), called);

    row(
        words::people_by_itself(),
        words::people_by_itself_about(),
        Setting::Drops {
            text: chosen,
            drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
        },
        None,
    )
}

fn arguments_of_the_helper(name: Option<&str>) -> Vec<&str> {
    std::iter::once("login").chain(name).collect()
}

fn asks_to_log_in_by_itself(name: Option<String>, post: Post<Message>) {
    const DISMISSED: i32 = 126;

    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        let ended = env::current_exe().and_then(|own| {
            Command::new("pkexec")
                .arg("--disable-internal-agent")
                .arg(own.with_file_name("vde-helper"))
                .args(arguments_of_the_helper(name.as_deref()))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status()
        });
        let is_told = ended
            .as_ref()
            .is_ok_and(|status| status.success() || status.code() == Some(DISMISSED));

        if !is_told {
            post.send(Message::People(Asked::Failed(
                words::people_by_itself_failed().to_owned(),
            )));
        }

        look_at_those_known(post);
    });
}

fn by_itself_here() -> Option<ByItself> {
    const DISPLAY_MANAGER: &str = "/etc/systemd/system/display-manager.service";

    let is_ours = fs::read_link(DISPLAY_MANAGER)
        .is_ok_and(|to| to.file_name().is_some_and(|name| name == "vde-dm.service"));

    if !is_ours {
        return None;
    }

    let offered = Known::here()
        .ok()?
        .who_may_log_in()
        .filter(|person| may_log_in_by_themselves(person))
        .map(|person| person.name.clone())
        .collect();
    let named = who_logs_in_by_themselves().unwrap_or_else(|error| {
        eprintln!("vde-settings: {error}");
        None
    });

    Some(ByItself { named, offered })
}

fn row(name: &str, about: &str, control: Setting<Message>, undo: Option<Message>) -> Row {
    Row::of(name, about, Element::setting(name, about, control, undo))
}

fn own_rows(page: &People) -> Vec<Row> {
    const SIDE: f32 = 56.0;

    let me = page.me();
    let called = me.map(|me| me.called.clone()).unwrap_or_default();
    let name = me.map(|me| me.name.clone()).unwrap_or_default();
    let about = me.map(told_of).unwrap_or_default();
    let has_a_picture = page.faces.contains_key(&name);

    let picture = Element::setting(
        &called,
        &about,
        if page.can_change() {
            Setting::Press {
                text: words::choose_ellipsis().to_owned(),
                means: Some(Message::People(Asked::ChoosePicture)),
            }
        } else {
            Setting::Told(String::new())
        },
        (page.can_change() && has_a_picture).then_some(Message::People(Asked::TakeAwayPicture)),
    );
    let picture = Element::row(vec![face(&called, page.faces.get(&name), SIDE), picture]);
    let picture = Row::of(
        words::people_picture(),
        &format!("{} {called} {about}", words::people_picture_search()),
        picture,
    );

    let full_name = words::people_full_name();
    let full_name = if page.can_change() {
        let typed = page.typed_name.clone().unwrap_or_else(|| called.clone());
        let is_changed = typed.trim() != called;

        let keep = (is_changed && is_a_full_name(typed.trim()))
            .then_some(Message::People(Asked::KeepName));
        let field = Typing {
            entered: keep.clone(),
            is_wide: false,
            ..typing("own full name", &typed, full_name, false, Asked::TypeName)
        };
        let setting = Element::setting(full_name, "", Setting::Typed(field), None);
        let element = match keep {
            Some(keep) => Element::row(vec![setting, Element::button(common::save(), keep)]),
            None => setting,
        };

        Row::of(full_name, "", element)
    } else {
        row(full_name, "", Setting::Told(called.clone()), None)
    };

    let password = words::people_password();
    let password = match me.filter(|_| page.can_change()) {
        Some(me) => row(
            password,
            "",
            Setting::Press {
                text: words::people_change_ellipsis().to_owned(),
                means: Some(Message::People(Asked::ChangePassword(me.number))),
            },
            None,
        ),
        None => row(password, "", Setting::Told(String::new()), None),
    };
    let is_refused = matches!(page.service, Some(None));

    [
        Some(picture),
        Some(full_name),
        (!is_refused).then_some(password),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn rows_of(page: &People, one: &Account) -> Vec<Row> {
    const SIDE: f32 = 32.0;

    let number = one.number;
    let about = told_of(one);
    let is_unfolded = page.unfolded == Some(number) && page.can_manage();

    let control = if page.can_manage() {
        Setting::Folds {
            is_open: is_unfolded,
            turned: Message::People(Asked::Unfold(number)),
        }
    } else {
        Setting::Told(String::new())
    };
    let head = Element::row(vec![
        face(&one.called, page.faces.get(&one.name), SIDE),
        Element::setting(&one.called, &about, control, None),
    ]);
    let head = vec![Row::of(&one.called, &about, head)];

    if !is_unfolded {
        return head;
    }

    let awaited = page
        .administrators
        .get(&number)
        .cloned()
        .unwrap_or_default();
    let mut rows = vec![row(
        words::people_administrator(),
        awaited
            .word()
            .unwrap_or_else(|| words::people_administrator_about()),
        awaited.switch(one.is_administrator, |is_one| {
            Message::People(Asked::SetAdministrator(number, is_one))
        }),
        None,
    )];

    rows.push(row(
        words::people_password(),
        "",
        Setting::Press {
            text: words::people_set_ellipsis().to_owned(),
            means: Some(Message::People(Asked::ChangePassword(number))),
        },
        None,
    ));
    rows.push(row(
        words::people_delete_files(),
        words::people_delete_files_about(),
        Setting::Switch {
            is_on: page.takes_the_files,
            turned: Message::People(Asked::WithFiles(!page.takes_the_files)),
        },
        None,
    ));
    rows.push(row(
        words::people_remove(),
        "",
        Setting::Press {
            text: words::people_remove_ellipsis().to_owned(),
            means: Some(Message::People(Asked::AskToRemove(number))),
        },
        None,
    ));

    head.into_iter()
        .chain(rows.into_iter().map(|row| set_in(row, SIDE)))
        .collect()
}

fn set_in(row: Row, side: f32) -> Row {
    let room = Element::Drawn(Drawn {
        wide: Some(side),
        tall: 0.0,
        draw: Rc::new(|_, _| {}),
    });

    Row {
        element: Element::row(vec![room, row.element]),
        ..row
    }
}

fn told_of(one: &Account) -> String {
    if one.is_administrator {
        format!("{} \u{b7} {}", words::people_administrator(), one.name)
    } else {
        one.name.clone()
    }
}

fn face(called: &str, picture: Option<&Picture>, side: f32) -> Element<Message> {
    const TINTED: f32 = 0.2;

    if let Some(picture) = picture {
        return Element::Picture(picture.clone(), side);
    }

    let letter: String = called
        .chars()
        .next()
        .map(char::to_uppercase)
        .into_iter()
        .flatten()
        .collect();

    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |within, on| {
            let across = on.of(side);
            let circle = within.centered(across, across);
            let ground = mixed(on.wear.ground, on.wear.accent, TINTED);
            let ink = Ink::of(on.wear.accent_ink, ground).bold_if(true);

            on.fill(circle, ground, across / 2.0);
            on.middle(circle, &letter, ink);
        }),
    })
}

fn typing(
    key: &str,
    text: &str,
    unless_typed: &str,
    takes_the_keys: bool,
    typed: fn(String) -> Asked,
) -> Typing<Message> {
    Typing {
        key: key.to_owned(),
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        takes_the_keys,
        is_wide: true,
        selects: None,
        typed: Rc::new(move |text| Message::People(typed(text))),
        entered: Some(Message::People(Asked::Confirm)),
    }
}

fn typed_twice(twice: &Twice, names: &[&str], takes_the_keys: bool) -> Vec<Element<Message>> {
    let secret = |key: &str,
                  text: &Secret,
                  unless_typed: &str,
                  takes_the_keys,
                  typed: fn(Secret) -> Asked| {
        Element::Secret(SecretTyping {
            key: key.to_owned(),
            text: text.clone(),
            unless_typed: unless_typed.to_owned(),
            icon: Some(Icon::Lock),
            takes_the_keys,
            is_wide: true,
            is_hidden: true,
            typed: Rc::new(move |text| Message::People(typed(text))),
            entered: Some(Message::People(Asked::Confirm)),
        })
    };
    let mut parts = vec![
        secret(
            "new password",
            &twice.first,
            words::people_new_password(),
            takes_the_keys,
            Asked::TypeFirst,
        ),
        secret(
            "new password again",
            &twice.again,
            words::people_password_again(),
            false,
            Asked::TypeAgain,
        ),
    ];
    let is_another =
        !twice.again.is_empty() && !twice.first.reveal().starts_with(twice.again.reveal());

    if let Some(failed) = &twice.failed {
        parts.push(Element::prose(failed, Tone::Danger));
    } else if is_another {
        parts.push(Element::prose(
            words::people_passwords_differ(),
            Tone::Danger,
        ));
    } else if !twice.first.is_empty() {
        let strength = judged(twice.first.reveal(), names);
        let tone = if strength < Strength::Good {
            Tone::Warning
        } else {
            Tone::Faint
        };

        parts.push(Element::prose(
            words::people_strength(strength.told()),
            tone,
        ));
    }

    parts
}

fn is_a_full_name(called: &str) -> bool {
    !called.is_empty()
        && !called
            .chars()
            .any(|letter| letter.is_control() || matches!(letter, ':' | ','))
}

fn suggested_name(called: &str) -> String {
    const LONGEST: usize = 32;

    let first = called.split_whitespace().next().unwrap_or_default();

    first
        .to_lowercase()
        .chars()
        .filter_map(|letter| match letter {
            'a'..='z' | '0'..='9' => Some(letter),
            'ą' | 'ä' | 'á' | 'à' | 'â' | 'ã' | 'å' => Some('a'),
            'ć' | 'ç' | 'č' => Some('c'),
            'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => Some('e'),
            'í' | 'ì' | 'î' | 'ï' => Some('i'),
            'ł' => Some('l'),
            'ń' | 'ñ' | 'ň' => Some('n'),
            'ó' | 'ö' | 'ò' | 'ô' | 'õ' | 'ø' => Some('o'),
            'ś' | 'š' | 'ß' => Some('s'),
            'ú' | 'ü' | 'ù' | 'û' | 'ů' => Some('u'),
            'ź' | 'ż' | 'ž' => Some('z'),
            'ý' => Some('y'),
            _ => None,
        })
        .skip_while(char::is_ascii_digit)
        .take(LONGEST)
        .collect()
}

fn numbers_known_here() -> Vec<u32> {
    let me = Known::who_runs_this().ok().map(|me| me.number);
    let mut numbers: Vec<u32> = match Known::here() {
        Ok(people) => people.who_may_log_in().map(|one| one.number).collect(),

        Err(error) => {
            eprintln!("vde-settings: who has an account here is not known: {error}");
            Vec::new()
        }
    };

    numbers.extend(me.filter(|me| !numbers.contains(me)));
    numbers
}

fn look_at_those_known(post: Post<Message>) {
    thread::spawn(move || {
        let groups = fs::read_to_string("/etc/group").unwrap_or_default();
        let administrators: Vec<&str> = administrators(&groups).collect();
        let account = |number: u32, name: &str, called: &str| Account {
            number,
            name: name.to_owned(),
            called: called.to_owned(),
            is_administrator: administrators.contains(&name),
        };
        let me = Known::who_runs_this().ok();
        let mut people: Vec<Account> = match Known::here() {
            Ok(people) => people
                .who_may_log_in()
                .map(|one| account(one.number, &one.name, &one.called))
                .collect(),

            Err(error) => {
                eprintln!("vde-settings: who has an account here is not known: {error}");
                Vec::new()
            }
        };

        if let Some(me) = &me
            && people.iter().all(|one| one.number != me.number)
        {
            people.push(account(me.number, &me.name, &me.called));
        }

        let local = Local {
            me: me.map(|me| me.number),
            people,
            by_itself: by_itself_here(),
        };

        post.send(Message::People(Asked::Local(Box::new(local))));
    });
}

fn faces_of(names: Vec<String>) -> HashMap<String, Picture> {
    const SIDE: u32 = 128;

    names
        .into_iter()
        .filter_map(|name| {
            let read =
                vde_picture::made_small_outside(&picture_of(&name)?, SIDE, vde_picture::Cut::Round)
                    .inspect_err(|error| {
                        eprintln!("vde-settings: a picture of a person is not shown: {error}");
                    })
                    .ok()?;

            Some((name, read.into()))
        })
        .collect()
}

fn choose_a_picture(post: Post<Message>) {
    thread::spawn(move || {
        let asked = match crate::a_picture_chosen(
            words::people_choose_picture_title(),
            post.name_of_the_window(),
        ) {
            Ok(Some(chosen)) => {
                let folder = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);

                match made_small(&chosen, folder.as_deref()) {
                    Ok(made) => Asked::PictureReady(made),
                    Err(error) => Asked::Failed(error.to_string()),
                }
            }

            Ok(None) => return,
            Err(error) => Asked::Failed(words::no_picture_chosen(error)),
        };

        post.send(Message::People(asked));
    });
}

fn made_small(chosen: &Path, folder: Option<&Path>) -> Result<PathBuf, Unmade> {
    const SIDE: u32 = 256;

    let read = vde_picture::made_small_outside(chosen, SIDE, vde_picture::Cut::Square)
        .map_err(|source| Unmade::NotRead { source })?;
    let made = folder
        .ok_or(Unmade::NoPlace)?
        .join(format!("vde-settings-face-{}.png", process::id()));
    let written = |source| Unmade::NotWritten { source };

    let file: File = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&made)
        .map_err(written)?;

    vde_picture::write_a_png(&read, file).map_err(written)?;

    Ok(made)
}

fn hash(meant: Meant, password: Secret, post: Post<Message>) {
    thread::spawn(move || match hashed(&password) {
        Ok(hash) => {
            post.send(Message::People(Asked::Hashed(meant, hash)));
        }

        Err(error) => {
            post.send(Message::People(Asked::Close));
            post.send(Message::People(Asked::Failed(error.to_string())));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_core::{Pixels, Secret, Size};
    use vde_status::{Account, AccountDeed, NotDone, Served};
    use vde_toolkit::{Desk, Element, Setting};

    use super::{
        Asked, ByItself, Local, Meant, People, arguments_of_the_helper, fill, made_small,
        suggested_name,
    };
    use crate::{
        SettingsApp,
        sheet::{Body, Sheet},
    };

    fn account(number: u32, name: &str, called: &str, is_administrator: bool) -> Account {
        Account {
            number,
            name: name.to_owned(),
            called: called.to_owned(),
            is_administrator,
        }
    }

    fn everybody(me_is_administrator: bool) -> Vec<Account> {
        vec![
            account(1001, "zoe", "Zoe Adams", false),
            account(1000, "someone", "Some One", me_is_administrator),
        ]
    }

    fn page(service: Option<Vec<Account>>) -> People {
        People {
            local: Local {
                me: Some(1000),
                people: everybody(false),
                by_itself: None,
            },
            service: Some(service),
            ..People::default()
        }
    }

    fn rows(page: People) -> Vec<String> {
        let app = SettingsApp {
            people: page,
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, &app);

        sheet
            .groups
            .into_iter()
            .flat_map(|group| match group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => Vec::new(),
            })
            .map(|row| row.name)
            .collect()
    }

    #[test]
    fn oneself_comes_first_and_only_an_administrator_may_change_others() {
        let mut managing = page(Some(everybody(true)));

        managing.deed_of(Asked::Unfold(1001));

        assert_eq!(
            rows(managing),
            [
                "Picture",
                "Full name",
                "Password",
                "Zoe Adams",
                "Administrator",
                "Password",
                "Delete files too",
                "Remove user",
                "Add user",
            ]
        );

        let mut standard = page(Some(everybody(false)));

        standard.deed_of(Asked::Unfold(1001));

        assert_eq!(
            rows(standard),
            ["Picture", "Full name", "Password", "Zoe Adams"]
        );
    }

    #[test]
    fn a_password_that_cannot_be_changed_here_has_no_row() {
        assert_eq!(rows(page(None)), ["Picture", "Full name", "Zoe Adams"]);
    }

    #[test]
    fn without_a_service_everything_is_only_told() {
        let app = SettingsApp {
            people: page(None),
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, &app);

        let controls: Vec<bool> = sheet
            .groups
            .iter()
            .flat_map(|group| match &group.body {
                Body::Rows(rows) => rows.as_slice(),
                Body::Free(_) => &[],
            })
            .filter_map(|row| match &row.element {
                Element::Setting { control, .. } => Some(matches!(control, Setting::Told(_))),
                _ => None,
            })
            .collect();

        assert!(!controls.is_empty() && controls.iter().all(|is_told| *is_told));
        assert!(matches!(
            sheet.groups.last().map(|group| &group.body),
            Some(Body::Free(_))
        ));
    }

    #[test]
    fn a_new_name_is_kept_only_where_it_can_be_one() {
        let mut page = page(Some(everybody(false)));

        for unfit in ["", "  ", "a:b", "a,b"] {
            page.deed_of(Asked::TypeName(unfit.to_owned()));

            assert_eq!(page.deed_of(Asked::KeepName), None, "{unfit:?}");
        }

        page.deed_of(Asked::TypeName(" Another Name ".to_owned()));

        assert_eq!(
            page.deed_of(Asked::KeepName),
            Some(AccountDeed::Call(1000, "Another Name".to_owned()))
        );
        assert_eq!(page.me().unwrap().called, "Another Name");
    }

    #[test]
    fn a_password_is_asked_for_only_once_it_was_typed_twice_alike() {
        let mut page = page(Some(everybody(false)));

        page.deed_of(Asked::ChangePassword(1000));
        page.deed_of(Asked::TypeFirst(Secret::of("a new one")));

        assert_eq!(page.meant(), None);

        page.deed_of(Asked::TypeAgain(Secret::of("a new onf")));

        assert_eq!(page.meant(), None);

        page.deed_of(Asked::TypeAgain(Secret::of("a new one")));

        assert_eq!(
            page.meant(),
            Some((Meant::Password(1000), Secret::of("a new one")))
        );

        page.work();

        assert_eq!(page.meant(), None);

        let hashed = || Asked::Hashed(Meant::Password(1000), Secret::of("$y$"));

        assert_eq!(
            page.deed_of(hashed()),
            Some(AccountDeed::Password(1000, Secret::of("$y$")))
        );

        page.deed_of(Asked::Close);

        assert_eq!(page.deed_of(hashed()), None);

        page.deed_of(Asked::ChangePassword(1000));

        assert_eq!(page.deed_of(hashed()), None);
    }

    #[test]
    fn a_person_is_added_under_a_name_that_is_free_and_well_written() {
        let mut page = page(Some(everybody(true)));

        page.deed_of(Asked::Add);
        page.deed_of(Asked::TypeCalled("Łucja Żak".to_owned()));
        page.deed_of(Asked::TypeFirst(Secret::of("pw")));
        page.deed_of(Asked::TypeAgain(Secret::of("pw")));

        let added = |name: &str| {
            Some((
                Meant::Add {
                    name: name.to_owned(),
                    called: "Łucja Żak".to_owned(),
                    is_administrator: false,
                },
                Secret::of("pw"),
            ))
        };

        assert_eq!(page.meant(), added("lucja"));

        for unfit in ["zoe", "Lucja", "1ucja", "lu cja", &"a".repeat(33)] {
            page.deed_of(Asked::TypeAccount(unfit.to_owned()));

            assert_eq!(page.meant(), None, "{unfit}");
        }

        page.deed_of(Asked::TypeAccount("lz".to_owned()));
        page.deed_of(Asked::TypeCalled("Łucja Żak".to_owned()));

        assert_eq!(page.meant(), added("lz"));
        assert_eq!(suggested_name("محمد"), "");
        assert_eq!(suggested_name("  4th Jürgen"), "th");
    }

    #[test]
    fn a_refused_password_stays_typed_and_says_why() {
        let mut page = page(Some(everybody(false)));
        let mut desk = Desk::default();

        page.deed_of(Asked::ChangePassword(1000));
        page.deed_of(Asked::TypeFirst(Secret::of("pw")));
        page.deed_of(Asked::TypeAgain(Secret::of("pw")));
        page.work();

        let answered = |outcome| {
            Asked::Heard(Served::Answered(
                AccountDeed::Password(1000, Secret::of("hash")),
                outcome,
            ))
        };

        page.take(answered(Err(NotDone::NotAllowed)), &mut desk);

        assert!(page.meant().is_some());

        page.take(answered(Ok(())), &mut desk);

        assert!(page.dialog().is_none());
    }

    #[test]
    fn removing_somebody_is_asked_about_and_keeps_their_files_unless_said() {
        let mut page = page(Some(everybody(true)));

        let question = page.removal(1001).unwrap();

        assert!(question.about.contains("files are kept"));
        assert!(matches!(
            question.means,
            crate::Message::People(Asked::Remove(1001, false))
        ));

        page.deed_of(Asked::WithFiles(true));

        assert!(page.removal(1001).unwrap().about.contains("deleted"));
        assert_eq!(
            page.deed_of(Asked::Remove(1001, true)),
            Some(AccountDeed::Remove {
                number: 1001,
                with_files: true,
            })
        );
    }

    #[test]
    fn a_picture_is_made_square_and_small_and_kept_for_the_person_alone() {
        let folder = env::temp_dir().join(format!("vde-settings-face-{}", process::id()));
        let chosen = folder.join("wide.png");
        let wide = Pixels {
            size: Size {
                width: 600,
                height: 400,
            },
            bytes: vec![255; 600 * 400 * 4],
        };

        fs::create_dir_all(&folder).unwrap();
        vde_picture::write_a_png(&wide, fs::File::create(&chosen).unwrap()).unwrap();

        let made = made_small(&chosen, Some(&folder)).unwrap();
        let read = vde_picture::read(&made, 256).unwrap();

        assert_eq!(
            read.size,
            Size {
                width: 256,
                height: 256
            }
        );
        assert!(made_small(&chosen, None).is_err());
        assert!(made_small(&folder.join("nothing.png"), Some(&folder)).is_err());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn who_logs_in_by_themselves_is_chosen_from_those_who_can_and_only_where_that_is_ours_to_do() {
        let row_name = "Automatic login";
        let chosen = |by_itself: Option<ByItself>| {
            let mut people = page(Some(everybody(true)));

            people.local.by_itself = by_itself;

            let app = SettingsApp {
                people,
                ..SettingsApp::default()
            };
            let mut sheet = Sheet::of(&app.settings);

            fill(&mut sheet, &app);
            sheet
                .groups
                .into_iter()
                .flat_map(|group| match group.body {
                    Body::Rows(rows) => rows,
                    Body::Free(_) => Vec::new(),
                })
                .find(|row| row.name == row_name)
                .map(|row| match row.element {
                    Element::Setting {
                        control: Setting::Drops { text, .. },
                        ..
                    } => text,
                    _ => panic!("the row is no list to choose from"),
                })
        };
        let offered = vec!["zoe".to_owned()];

        assert_eq!(chosen(None), None);
        assert_eq!(
            chosen(Some(ByItself {
                named: None,
                offered: offered.clone(),
            }))
            .as_deref(),
            Some("Off")
        );
        assert_eq!(
            chosen(Some(ByItself {
                named: Some("zoe".to_owned()),
                offered,
            }))
            .as_deref(),
            Some("Zoe Adams")
        );
    }

    #[test]
    fn the_helper_is_told_who_and_nothing_where_it_is_nobody() {
        assert_eq!(arguments_of_the_helper(Some("zoe")), ["login", "zoe"]);
        assert_eq!(arguments_of_the_helper(None), ["login"]);
    }
}
