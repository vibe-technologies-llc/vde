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
    time::Duration,
};

use vde_core::{Picture, Secret};
use vde_password::{
    Directory, People as Known, administrator_groups, administrators, clean_called,
    may_hold_others, may_log_in_by_themselves, picture_of, who_logs_in_by_themselves,
};
use vde_status::{Account, AccountDeed, Asks, Served, accounts};
use vde_toolkit::{
    Afloat, Area, Awaited, Desk, Dialog, Drawn, Drops, Element, Ground, Post, SecretTyping,
    Setting, Text, Tone, Typing, Wide,
    in_a_card::{self, CardRow, PLAINLY},
    widgets::{Entry, Icon, Ink, Question, Size, mixed},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    pages::{parts::Part, without_a_password::logs_in_by_vde},
    password::{Strength, hashed, judged},
    sheet::{Fold, Head, Row, Sheet},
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    Local,
    Homed,
    Directory,
}

#[derive(Clone, Debug, Default)]
pub struct Local {
    pub me: Option<u32>,
    pub people: Vec<Account>,
    pub origins: HashMap<u32, Origin>,
    pub is_loaded: bool,
    pub directory_cut_short: Option<usize>,
    pub by_itself: Option<ByItself>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ByItself {
    pub named: Option<String>,
    pub offered: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
enum Unmade {
    #[error("{}", words::people_picture_not_read(vde_words::reason(source)))]
    NotRead {
        #[source]
        source: vde_picture::Error,
    },
    #[error("{}", words::people_picture_not_made(vde_words::reason(source)))]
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
                self.unfolded = (self.unfolded != Some(number) && self.can_manage_account(number))
                    .then_some(number);
            }

            Asked::TypeName(name) => self.typed_name = Some(name),

            Asked::KeepName => {
                let me = self.local.me?;

                if !self.can_edit_own() {
                    return None;
                }

                let called = self.typed_name.as_ref()?.trim().to_owned();

                if !is_a_full_name(&called) {
                    return None;
                }

                self.typed_name = None;
                self.known_mut(me)?.called.clone_from(&called);

                return Some(AccountDeed::Call(me, called));
            }

            Asked::PictureReady(path) => {
                let me = self.local.me?;

                return self
                    .can_change_picture(me)
                    .then_some(AccountDeed::Picture(me, Some(path)));
            }

            Asked::TakeAwayPicture => {
                let me = self.local.me?;

                return self
                    .can_change_picture(me)
                    .then_some(AccountDeed::Picture(me, None));
            }

            Asked::Hashed(meant, hash) => {
                let (now, twice) = self.said_in_the_form()?;

                return (twice.is_working && now == meant).then(|| meant.deed(hash));
            }

            Asked::ChangePassword(of) => {
                let allowed = (Some(of) == self.local.me && self.can_edit_own())
                    || self.can_manage_account(of);

                if allowed {
                    self.form = Some(Form::Password {
                        of,
                        twice: Twice::default(),
                    });
                }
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
                if !self.can_manage_account(number) {
                    return None;
                }

                let is_so = self.known_mut(number)?.is_administrator;

                self.administrators
                    .entry(number)
                    .or_default()
                    .begin(is_one, is_so);

                return Some(AccountDeed::Administrator(number, is_one));
            }

            Asked::WithFiles(takes_them) => self.takes_the_files = takes_them,

            Asked::Remove(number, with_files) => {
                if !self.can_manage_account(number) {
                    return None;
                }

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

                    AccountDeed::Add { called, .. } => {
                        desk.say(words::people_added(called));
                        look_at_those_known(desk.post());
                    }

                    AccountDeed::Remove { .. } => look_at_those_known(desk.post()),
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

    fn origin_of(&self, number: u32) -> Origin {
        const OF_HOMED: std::ops::RangeInclusive<u32> = 60_001..=60_513;

        if let Some(&origin) = self.local.origins.get(&number) {
            origin
        } else if OF_HOMED.contains(&number) {
            Origin::Homed
        } else if self.local.is_loaded {
            Origin::Directory
        } else {
            Origin::Local
        }
    }

    fn in_service(&self, number: u32) -> bool {
        matches!(
            &self.service,
            Some(Some(accounts)) if accounts.iter().any(|one| one.number == number)
        )
    }

    fn members(&self) -> Vec<Account> {
        let mut all: Vec<Account> = match &self.service {
            Some(Some(accounts)) => {
                let mut merged: Vec<Account> = accounts
                    .iter()
                    .map(|one| {
                        let origin = self.origin_of(one.number);
                        let is_local_admin = self
                            .local
                            .people
                            .iter()
                            .find(|local| local.number == one.number)
                            .is_some_and(|local| local.is_administrator);
                        let called = clean_called(&one.called);

                        Account {
                            number: one.number,
                            name: one.name.clone(),
                            called: if called.is_empty() {
                                one.name.clone()
                            } else {
                                called
                            },
                            is_administrator: if origin == Origin::Local {
                                one.is_administrator
                            } else {
                                one.is_administrator || is_local_admin
                            },
                        }
                    })
                    .collect();

                for one in &self.local.people {
                    if merged.iter().all(|known| known.number != one.number) {
                        merged.push(one.clone());
                    }
                }

                merged
            }

            _ => self.local.people.clone(),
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

    fn member(&self, number: u32) -> Option<Account> {
        self.members().into_iter().find(|one| one.number == number)
    }

    fn me(&self) -> Option<Account> {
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

    fn can_change_picture(&self, number: u32) -> bool {
        self.can_change() && self.in_service(number)
    }

    fn can_edit_own(&self) -> bool {
        self.can_change()
            && self
                .local
                .me
                .is_some_and(|me| self.origin_of(me) == Origin::Local && self.in_service(me))
    }

    fn can_manage(&self) -> bool {
        self.can_change() && self.me().is_some_and(|me| me.is_administrator)
    }

    fn can_manage_account(&self, number: u32) -> bool {
        self.can_manage() && self.origin_of(number) == Origin::Local && self.in_service(number)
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

        Some(question.or(common::cancel()).deletes())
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

    #[cfg(test)]
    pub(crate) fn for_picture(
        local: Local,
        service: Option<Vec<Account>>,
        unfolded: Option<u32>,
    ) -> Self {
        Self {
            local,
            service: Some(service),
            unfolded,
            ..Self::default()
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
    const BELOW: f32 = 8.0;

    let page = &app.people;
    let (picture, rows) = own_rows(page);

    sheet.picture("", BELOW, oneself(page));
    sheet.found("", vec![picture]);
    sheet.group("", rows);

    if let Some(me) = page.local.me {
        match page.origin_of(me) {
            Origin::Local => {}

            Origin::Homed => {
                sheet.note(words::people_own_homed());
            }

            Origin::Directory => {
                sheet.note(words::people_own_directory());
            }
        }
    }

    let other_accounts: Vec<Account> = page
        .members()
        .into_iter()
        .filter(|one| Some(one.number) != page.local.me)
        .collect();
    let others: Vec<Row> = other_accounts
        .iter()
        .map(|one| row_of_another(page, one))
        .collect();
    let add = page.can_manage().then(|| {
        let name = words::people_add_title();
        let row = CardRow {
            means: Some(Message::People(Asked::Add)),
            named: Some(name.to_owned()),
            ..CardRow::of(
                "add an account",
                vec![
                    in_a_card::sign(Icon::Plus, Tone::Faint),
                    in_a_card::words(name, ""),
                ],
            )
        };

        Row::of(name, words::people_add_about(), row.view())
    });

    if !others.is_empty() || add.is_some() {
        sheet.group(
            words::people_others(),
            others.into_iter().chain(add).collect(),
        );

        let has_homed = other_accounts
            .iter()
            .any(|one| page.origin_of(one.number) == Origin::Homed);
        let has_directory = other_accounts
            .iter()
            .any(|one| page.origin_of(one.number) == Origin::Directory);

        match (has_homed, has_directory) {
            (true, true) => sheet.note(words::people_others_homed_and_directory()),

            (true, false) => sheet.note(words::people_others_homed()),

            (false, true) => sheet.note(words::people_others_directory()),

            (false, false) => {}
        }

        if let Some(shown) = page.local.directory_cut_short {
            sheet.note(words::people_directory_cut_short(shown));
        }
    }

    if matches!(page.service, Some(None)) {
        sheet.note(words::people_no_service());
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
        if by_itself.named.is_some() {
            words::people_by_itself_means()
        } else {
            words::people_by_itself_about()
        },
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
    if !logs_in_by_vde() {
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

fn oneself(page: &People) -> Element<Message> {
    const SIDE: f32 = 76.0;
    const AROUND: f32 = 18.0;
    const BETWEEN: u16 = 18;

    let me = page.me();
    let called = me.as_ref().map(|me| me.called.clone()).unwrap_or_default();
    let name = me.as_ref().map(|me| me.name.clone()).unwrap_or_default();
    let about = me.as_ref().map(|me| told_of(page, me)).unwrap_or_default();
    let can_change = me
        .as_ref()
        .is_some_and(|me| page.can_change_picture(me.number));
    let picture = page.faces.get(&name);

    let taken_away = (can_change && picture.is_some()).then(|| {
        Element::icon(
            Icon::TurnBack,
            Some(Message::People(Asked::TakeAwayPicture)),
        )
        .told(words::people_no_picture())
    });
    let face = face(&called, picture, SIDE);
    let face = if can_change {
        let chosen = Area {
            wide: Wide::Fixed(SIDE),
            means: Some(Message::People(Asked::ChoosePicture)),
            ..Area::of(
                "own picture",
                face.under(vec![Afloat {
                    place: Rc::new(|within, (wide, tall), measure| {
                        let beyond = measure.of(3.0);

                        (
                            within.right() - wide + beyond,
                            within.bottom() - tall + beyond,
                        )
                    }),
                    inner: Area {
                        wide: Wide::Fixed(26.0),
                        ..Area::of(PLAINLY, pencil())
                    }
                    .into(),
                }]),
            )
        };

        Element::from(chosen).called(words::people_picture())
    } else {
        face
    };
    let title = Element::Text(Text {
        text: called,
        size: Size::Large,
        tone: Tone::Plain,
        is_bold: true,
    });
    let told = Element::stacked(vec![title, Element::toned(about, Tone::Faint)]);

    Area {
        ground: Ground::Card,
        around: (AROUND, AROUND),
        ..Area::of(
            "oneself",
            Element::apart(
                BETWEEN,
                [face, told].into_iter().chain(taken_away).collect(),
            ),
        )
    }
    .into()
}

fn pencil() -> Element<Message> {
    const SIDE: f32 = 26.0;
    const SIGN: f32 = 13.0;
    const AROUND: f32 = 3.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(|within, on| {
            let wear = *on.wear;
            let around = within.inset(-on.of(AROUND));

            on.fill(around, wear.raised, around.width / 2.0);
            on.fill(within, wear.lifted, within.width / 2.0);
            on.icon_within(within, SIGN, Icon::Pencil, wear.text, wear.lifted);
        }),
    })
}

fn own_rows(page: &People) -> (Row, Vec<Row>) {
    const SIDE: f32 = 56.0;

    let me = page.me();
    let called = me.as_ref().map(|me| me.called.clone()).unwrap_or_default();
    let name = me.as_ref().map(|me| me.name.clone()).unwrap_or_default();
    let about = me.as_ref().map(|me| told_of(page, me)).unwrap_or_default();
    let has_a_picture = page.faces.contains_key(&name);
    let can_change_picture = me
        .as_ref()
        .is_some_and(|me| page.can_change_picture(me.number));
    let can_edit_own = page.can_edit_own();
    let is_local = me
        .as_ref()
        .is_none_or(|me| page.origin_of(me.number) == Origin::Local);

    let picture = Element::setting(
        &called,
        &about,
        if can_change_picture {
            Setting::Press {
                text: words::choose_ellipsis().to_owned(),
                means: Some(Message::People(Asked::ChoosePicture)),
            }
        } else {
            Setting::Told(String::new())
        },
        (can_change_picture && has_a_picture).then_some(Message::People(Asked::TakeAwayPicture)),
    );
    let picture = Element::row(vec![face(&called, page.faces.get(&name), SIDE), picture]);
    let picture = Row::of(
        words::people_picture(),
        &format!("{} {called} {about}", words::people_picture_search()),
        picture,
    );

    let full_name = words::people_full_name();
    let full_name = if can_edit_own {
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
    let password = match me.as_ref().filter(|_| can_edit_own) {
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
    let shows_password = is_local && !matches!(page.service, Some(None));
    let keys = Row::of(
        words::people_keys(),
        "",
        in_a_card::leading(
            "fingerprint and security keys",
            (None, words::people_keys(), ""),
            words::people_in_security(),
            Message::Part(Part::FingerprintAndKeys),
        ),
    );
    let by_itself = page
        .local
        .by_itself
        .as_ref()
        .map(|by_itself| row_of_by_itself(page, by_itself));

    let rows = [
        Some(full_name),
        shows_password.then_some(password),
        Some(keys),
        by_itself,
    ]
    .into_iter()
    .flatten()
    .collect();

    (picture, rows)
}

fn row_of_another(page: &People, one: &Account) -> Row {
    const SIDE: f32 = 34.0;

    let number = one.number;
    let about = told_of(page, one);
    let head = Head {
        lead: Some(face(&one.called, page.faces.get(&one.name), SIDE)),
        ..Head::of(one.called.clone(), about.clone(), Vec::new())
    };

    if page.can_manage_account(number) {
        let fold = Fold {
            key: format!("account {number}"),
            is_open: page.unfolded == Some(number),
            turned: Message::People(Asked::Unfold(number)),
        };

        return Row::opening(head, fold, rows_of(page, one));
    }

    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        ..CardRow::of(
            format!("account {number}"),
            head.lead
                .into_iter()
                .chain([in_a_card::words(one.called.clone(), about.clone())])
                .collect(),
        )
    };

    Row::of(&one.called, &about, row.view())
}

fn rows_of(page: &People, one: &Account) -> Vec<Row> {
    let number = one.number;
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

    rows
}

fn told_of(page: &People, one: &Account) -> String {
    match (page.origin_of(one.number), one.is_administrator) {
        (Origin::Local, true) => words::people_administrator_of(&one.name),
        (Origin::Local, false) => one.name.clone(),
        (Origin::Homed, true) => words::people_administrator_homed(&one.name),
        (Origin::Homed, false) => words::people_from_homed(&one.name),
        (Origin::Directory, true) => words::people_administrator_directory(&one.name),
        (Origin::Directory, false) => words::people_from_directory(&one.name),
    }
}

fn face(called: &str, picture: Option<&Picture>, side: f32) -> Element<Message> {
    const TINTED: f32 = 0.2;
    const LARGE: f32 = 50.0;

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
            let size = if side < LARGE {
                Size::Plain
            } else {
                Size::Large
            };

            let ink = Ink::of(on.wear.accent_ink, ground).sized(size).bold();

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

const DIRECTORY_PATIENCE: Duration = Duration::from_secs(2);
const MOST_DIRECTORY: usize = 100;

fn numbers_known_here() -> Vec<u32> {
    let me = Known::who_runs_this().ok().map(|me| me.number);
    let mut numbers: Vec<u32> = match Known::here() {
        Ok(people) => people.who_may_log_in().map(|one| one.number).collect(),

        Err(error) => {
            eprintln!("vde-settings: who has an account here is not known: {error}");
            Vec::new()
        }
    };

    if let Ok(directory) = Directory::found()
        && let Ok(homed) = directory.of_the_machine(DIRECTORY_PATIENCE)
    {
        for person in homed.who_may_log_in() {
            if !numbers.contains(&person.number) {
                numbers.push(person.number);
            }
        }
    }

    numbers.extend(me.filter(|me| !numbers.contains(me)));
    numbers
}

fn read_known(
    passwd: &str,
    groups: &str,
    own: u32,
    directory: Option<&Directory>,
    has_other_sources: bool,
    patience: Duration,
    most_directory: usize,
) -> Local {
    let local_all = Known::read(passwd);
    let mut admin_names: Vec<String> = administrators(groups).map(str::to_owned).collect();
    let mut admin_gids: Vec<u32> = administrator_groups(groups).collect();
    let mut discovered: Vec<(vde_password::Person, Origin)> = local_all
        .who_may_log_in()
        .map(|person| (person.clone(), Origin::Local))
        .collect();
    let mut directory_cut_short = None;

    if let Some(me) = local_all.numbered(own)
        && discovered.iter().all(|(person, _)| person.number != own)
    {
        discovered.push((me.clone(), Origin::Local));
    }

    if let Some(directory) = directory {
        if local_all.numbered(own).is_none()
            && let Ok(found) = directory.all_known(&[&own.to_string()], patience)
            && let Some(me) = found.numbered(own)
        {
            let origin = if me.has_a_home_of_homed() {
                Origin::Homed
            } else {
                Origin::Directory
            };

            discovered.push((me.clone(), origin));
        }

        if let Ok(of_the_machine) = directory.of_the_machine(patience) {
            for person in of_the_machine.who_may_log_in() {
                if local_all.numbered(person.number).is_none()
                    && discovered
                        .iter()
                        .all(|(seen, _)| seen.number != person.number)
                {
                    discovered.push((person.clone(), Origin::Homed));
                }
            }
        }

        if has_other_sources && let Ok(listed) = directory.listed(most_directory, patience) {
            let mut added_from_directory = 0_usize;

            for person in listed.people.who_may_log_in() {
                if local_all.numbered(person.number).is_none()
                    && discovered
                        .iter()
                        .all(|(seen, _)| seen.number != person.number)
                {
                    let origin = if person.has_a_home_of_homed() {
                        Origin::Homed
                    } else {
                        added_from_directory += 1;
                        Origin::Directory
                    };

                    discovered.push((person.clone(), origin));
                }
            }

            if listed.is_cut_short && added_from_directory > 0 {
                directory_cut_short = Some(added_from_directory);
            }
        }

        if let Ok(found_admins) = directory.administrators(patience) {
            for name in found_admins.names {
                if !admin_names.contains(&name) {
                    admin_names.push(name);
                }
            }

            for number in found_admins.numbers {
                if !admin_gids.contains(&number) {
                    admin_gids.push(number);
                }
            }
        }

        if !admin_gids.is_empty() {
            let mut unchecked: Vec<&str> = Vec::new();

            if let Some((me, origin)) = discovered.iter().find(|(person, _)| person.number == own)
                && *origin != Origin::Local
                && !admin_names.iter().any(|name| name == &me.name)
            {
                unchecked.push(me.name.as_str());
            }

            for (person, origin) in &discovered {
                if *origin != Origin::Local
                    && !admin_names.iter().any(|name| name == &person.name)
                    && !unchecked.contains(&person.name.as_str())
                {
                    unchecked.push(person.name.as_str());
                }
            }

            for name in directory.administrators_by_groups(&unchecked, &admin_gids, patience) {
                if !admin_names.contains(&name) {
                    admin_names.push(name);
                }
            }
        }
    }

    let me = discovered
        .iter()
        .any(|(person, _)| person.number == own)
        .then_some(own);
    let mut origins = HashMap::with_capacity(discovered.len());
    let mut people = Vec::with_capacity(discovered.len());

    for (person, origin) in discovered {
        let is_administrator = admin_names.iter().any(|name| name == &person.name);

        origins.insert(person.number, origin);
        people.push(Account {
            number: person.number,
            name: person.name,
            called: person.called,
            is_administrator,
        });
    }

    Local {
        me,
        people,
        origins,
        is_loaded: true,
        directory_cut_short,
        by_itself: None,
    }
}

fn look_at_those_known(post: Post<Message>) {
    thread::spawn(move || {
        let passwd = fs::read_to_string("/etc/passwd").unwrap_or_else(|error| {
            eprintln!("vde-settings: who has an account here is not known: {error}");
            String::new()
        });
        let groups = fs::read_to_string("/etc/group").unwrap_or_default();
        let own = Known::own_number();
        let by_itself = by_itself_here();

        let mut local = read_known(
            &passwd,
            &groups,
            own,
            None,
            false,
            DIRECTORY_PATIENCE,
            MOST_DIRECTORY,
        );

        local.by_itself.clone_from(&by_itself);

        if !post.send(Message::People(Asked::Local(Box::new(local)))) {
            return;
        }

        let Ok(directory) = Directory::found() else {
            return;
        };

        let mut full = read_known(
            &passwd,
            &groups,
            own,
            Some(&directory),
            may_hold_others(),
            DIRECTORY_PATIENCE,
            MOST_DIRECTORY,
        );

        full.by_itself = by_itself;
        post.send(Message::People(Asked::Local(Box::new(full))));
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
            Err(error) => Asked::Failed(words::no_picture_chosen(vde_words::reason(&error))),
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
    use std::{
        collections::HashMap,
        env, fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        process,
        time::{Duration, Instant},
    };

    use vde_core::{Pixels, Secret, Size};
    use vde_password::{Directory, People as Known, may_hold_others};
    use vde_status::{Account, AccountDeed, NotDone, Served};
    use vde_toolkit::{Desk, Element, Setting};

    use super::{
        Asked, ByItself, DIRECTORY_PATIENCE, Local, MOST_DIRECTORY, Meant, Origin, People,
        arguments_of_the_helper, fill, made_small, read_known, suggested_name,
    };
    use crate::{
        SettingsApp,
        sheet::{Body, Sheet},
    };

    fn fake_directory(name: &str, script: &str) -> (Directory, PathBuf) {
        let folder = env::temp_dir().join(format!("vde-people-dir-{name}-{}", process::id()));
        let program = folder.join("getent");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        (Directory::with(program), folder)
    }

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
                ..Local::default()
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
            .flat_map(|row| {
                let below = row.opens.map_or_else(Vec::new, |opens| opens.rows);

                [row.name]
                    .into_iter()
                    .chain(below.into_iter().map(|row| row.name))
            })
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
                "Fingerprint and security keys",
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
            [
                "Picture",
                "Full name",
                "Password",
                "Fingerprint and security keys",
                "Zoe Adams"
            ]
        );
    }

    #[test]
    fn a_password_that_cannot_be_changed_here_has_no_row() {
        assert_eq!(
            rows(page(None)),
            [
                "Picture",
                "Full name",
                "Fingerprint and security keys",
                "Zoe Adams"
            ]
        );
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

    #[test]
    fn homed_and_company_people_are_listed_with_their_origin_and_administrators_marked() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\n\
                      ada:x:1000:1000:Ada Lovelace:/home/ada:/bin/bash\n";
        let groups = "wheel:x:10:ada\n";
        let (directory, folder) = fake_directory(
            "homed-company",
            r#"#!/bin/sh
case "$*" in
    "-s systemd passwd")
        echo 'root:x:0:0:root:/root:/bin/bash'
        echo 'nobody:x:65534:65534:Nobody:/:/bin/sh'
        echo 'dyn:x:61184:61184:Dynamic:/:/bin/sh'
        echo 'greeter:x:60578:60578:Greeter:/:/bin/sh'
        echo 'nora:x:60123:60123:Nora Lind:/home/nora:/bin/bash'
        echo 'finn:x:60124:60124:Finn Holm:/home/finn:/bin/bash'
        ;;
    "passwd")
        echo 'root:x:0:0:root:/root:/bin/bash'
        echo 'ada:x:1000:1000:Ada Lovelace:/home/ada:/bin/bash'
        echo 'nora:x:60123:60123:Nora Lind:/home/nora:/bin/bash'
        echo 'carl:*:1234567890:100:Carl Meyer:/home/carl:/bin/sh'
        echo 'dana:*:1234567891:100:Dana Novak:/home/dana:/bin/sh'
        ;;
    "group -- wheel") echo 'wheel:x:10:ada,nora' ;;
    "group -- sudo") exit 2 ;;
    "initgroups -- carl") echo 'carl 100 10' ;;
    "initgroups -- dana") echo 'dana 100' ;;
    *) exit 2 ;;
esac
"#,
        );

        let local = read_known(
            passwd,
            groups,
            1000,
            Some(&directory),
            true,
            Duration::from_secs(5),
            100,
        );

        let by_name = |name: &str| local.people.iter().find(|one| one.name == name);

        assert_eq!(local.people.len(), 5);
        assert!(by_name("root").is_none());
        assert!(by_name("nobody").is_none());
        assert!(by_name("dyn").is_none());
        assert!(by_name("greeter").is_none());

        assert!(by_name("ada").unwrap().is_administrator);
        assert_eq!(local.origins.get(&1000), Some(&Origin::Local));

        assert!(by_name("nora").unwrap().is_administrator);
        assert_eq!(local.origins.get(&60_123), Some(&Origin::Homed));

        assert!(!by_name("finn").unwrap().is_administrator);
        assert_eq!(local.origins.get(&60_124), Some(&Origin::Homed));

        assert!(by_name("carl").unwrap().is_administrator);
        assert_eq!(local.origins.get(&1_234_567_890), Some(&Origin::Directory));

        assert!(!by_name("dana").unwrap().is_administrator);
        assert_eq!(local.origins.get(&1_234_567_891), Some(&Origin::Directory));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_directory_that_enumerates_fifty_thousand_is_capped_and_says_so() {
        let passwd = "ada:x:1000:1000:Ada Lovelace:/home/ada:/bin/bash\n";
        let groups = "wheel:x:10:ada\n";
        let (directory, folder) = fake_directory(
            "fifty-thousand",
            r#"#!/bin/sh
case "$*" in
    "-s systemd passwd") exit 0 ;;
    "passwd")
        i=1
        while [ "$i" -le 50000 ]; do
            echo "corp$i:*:$((70000 + i)):100:Corp $i:/home/corp$i:/bin/sh"
            i=$((i + 1))
        done
        ;;
    "group -- wheel") echo 'wheel:x:10:ada' ;;
    *) exit 2 ;;
esac
"#,
        );

        let local = read_known(
            passwd,
            groups,
            1000,
            Some(&directory),
            true,
            Duration::from_secs(5),
            20,
        );

        assert_eq!(local.directory_cut_short, Some(20));
        assert_eq!(local.people.len(), 21);

        let app = SettingsApp {
            people: People {
                local,
                service: Some(None),
                ..People::default()
            },
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, &app);

        let free_text: Vec<&str> = sheet
            .groups
            .iter()
            .filter_map(|group| match &group.body {
                Body::Free(element) => match element.as_ref() {
                    Element::Prose(text) => Some(text.text.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect();

        assert!(
            free_text.contains(&"Showing the first 20 accounts from your organization."),
            "{free_text:?}"
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_silent_directory_or_no_getent_at_all_still_shows_local_people() {
        let passwd = "ada:x:1000:1000:Ada Lovelace:/home/ada:/bin/bash\n\
                      zoe:x:1001:1001:Zoe Adams:/home/zoe:/bin/bash\n";
        let groups = "wheel:x:10:ada\n";

        let without_getent = read_known(
            passwd,
            groups,
            1000,
            None,
            true,
            Duration::from_millis(200),
            100,
        );

        assert_eq!(without_getent.people.len(), 2);
        assert!(
            without_getent
                .people
                .iter()
                .find(|one| one.name == "ada")
                .unwrap()
                .is_administrator
        );

        let (silent_dir, folder) = fake_directory("silent", "#!/bin/sh\nexec sleep 30\n");
        let started = Instant::now();
        let with_silent = read_known(
            passwd,
            groups,
            1000,
            Some(&silent_dir),
            true,
            Duration::from_millis(150),
            100,
        );

        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(with_silent.people.len(), 2);
        assert!(
            with_silent
                .people
                .iter()
                .find(|one| one.name == "ada")
                .unwrap()
                .is_administrator
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn non_local_people_offer_only_what_can_be_done_and_say_where_they_come_from() {
        let local = Local {
            me: Some(1000),
            people: vec![
                account(1000, "ada", "Ada Lovelace", true),
                account(1001, "zoe", "Zoe Adams", false),
                account(60_123, "nora", "Nora Lind", true),
                account(1_234_567_890, "carl", "Carl Meyer", false),
            ],
            origins: HashMap::from([
                (1000, Origin::Local),
                (1001, Origin::Local),
                (60_123, Origin::Homed),
                (1_234_567_890, Origin::Directory),
            ]),
            is_loaded: true,
            directory_cut_short: None,
            by_itself: None,
        };
        let mut people = People {
            local,
            service: Some(Some(vec![
                account(1000, "ada", "Ada Lovelace", true),
                account(1001, "zoe", "Zoe Adams", false),
            ])),
            ..People::default()
        };

        people.deed_of(Asked::Unfold(60_123));

        assert_eq!(people.unfolded, None);
        assert_eq!(people.deed_of(Asked::SetAdministrator(60_123, false)), None);
        assert_eq!(people.deed_of(Asked::Remove(1_234_567_890, false)), None);

        people.deed_of(Asked::Unfold(1001));

        assert_eq!(people.unfolded, Some(1001));

        let app = SettingsApp {
            people,
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, &app);

        let all_rows: Vec<(String, String)> = sheet
            .groups
            .iter()
            .flat_map(|group| match &group.body {
                Body::Rows(rows) => rows.as_slice(),
                Body::Free(_) => &[],
            })
            .map(|row| (row.name.clone(), row.about.clone()))
            .collect();

        assert!(all_rows.contains(&(
            "Nora Lind".to_owned(),
            "Administrator · Managed by systemd-homed · nora".to_owned(),
        )));
        assert!(all_rows.contains(&(
            "Carl Meyer".to_owned(),
            "Managed by your organization · carl".to_owned(),
        )));

        let own_homed = People {
            local: Local {
                me: Some(60_123),
                people: vec![account(60_123, "nora", "Nora Lind", true)],
                origins: HashMap::from([(60_123, Origin::Homed)]),
                is_loaded: true,
                directory_cut_short: None,
                by_itself: None,
            },
            service: Some(Some(vec![account(60_123, "nora", "Nora Lind", true)])),
            ..People::default()
        };

        assert_eq!(
            rows(own_homed),
            [
                "Picture",
                "Full name",
                "Fingerprint and security keys",
                "Add user"
            ]
        );
    }

    #[test]
    #[ignore = "reads real /etc/passwd, /etc/group and getent on this machine"]
    fn real_getent_shows_nobody_who_is_not_a_person() {
        let passwd = fs::read_to_string("/etc/passwd").unwrap();
        let groups = fs::read_to_string("/etc/group").unwrap();
        let directory = Directory::found().unwrap();
        let own = Known::own_number();

        let local = read_known(
            &passwd,
            &groups,
            own,
            Some(&directory),
            may_hold_others(),
            DIRECTORY_PATIENCE,
            MOST_DIRECTORY,
        );
        let in_passwd: Vec<u32> = Known::read(&passwd)
            .who_may_log_in()
            .map(|one| one.number)
            .collect();

        for person in &local.people {
            assert!(
                person.number >= 1000 && person.number != 65_534 && person.number != 65_535,
                "non-person account shown: {person:?}"
            );
            assert!(
                !(60_514..=65_535).contains(&person.number),
                "dynamic or system systemd account shown: {person:?}"
            );
            assert!(
                in_passwd.contains(&person.number)
                    || local.origins.get(&person.number) == Some(&Origin::Homed)
                    || local.origins.get(&person.number) == Some(&Origin::Directory),
                "unexpected origin for {person:?}"
            );
        }
    }
}
