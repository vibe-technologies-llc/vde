use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process,
    sync::mpsc::{Sender, channel},
    thread::{self, JoinHandle},
    time::Duration,
};

use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_core::Secret;
use vde_password::{Checker, People, waits_after};
use vde_programs::of_data;
use vde_toolkit::Post;
use vde_vault::{
    By, Bytes, Closed, Content, Key, Line, Listed, Place, Recipe, Reply, Request, Stands, Vault,
    door,
};
use vde_wallets::{Wallet, kept_in, keyrings_in};

use crate::{
    app::Message,
    error::{NotBroughtBack, NotBroughtOver, NotSaved, Refusal},
};

const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Show,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InTheWallet {
    pub many: usize,
    pub missing: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Errand {
    Looks,
    Opens {
        recipe: Recipe,
        password: Secret,
        is_former: bool,
    },
    BeginsAnew,
    Closes,
    Reveals(Place, Purpose),
    Tells(Vec<Request>),
    SavesACopy {
        to: PathBuf,
        password: Secret,
    },
    BringsBack {
        from: PathBuf,
        password: Secret,
    },
    BeginsWithACopy {
        from: PathBuf,
        password: Secret,
        recipe: Recipe,
        login: Secret,
    },
    FindsWallets,
    OpensAWallet {
        wallet: Wallet,
        password: Secret,
    },
    TakesTheWalletIn,
    LeavesTheWallet,
    ChoosesWhereToSave(Secret),
    ChoosesACopy,
    ChoosesAProgram(String),
    Reconnects,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Stands(Stands),
    Listed(Listed),
    Changed,
    Opened,
    NotThePassword,
    WrongKey,
    CannotCheck,
    WillNotOpen,
    Revealed(Place, Purpose, Bytes),
    Refused(Refusal),
    CopySaved(Result<(), NotSaved>),
    BroughtBack(Result<usize, NotBroughtBack>),
    FoundWallets(Vec<Wallet>),
    WalletOpened(Result<InTheWallet, NotBroughtOver>),
    CameOver(Result<usize, NotBroughtOver>),
    ChoseWhere(PathBuf, Secret),
    ChoseACopy(PathBuf),
    ChoseAProgram { program: String, to: Option<String> },
    NoChooser { why: String },
    NotVerified,
    Lost,
}

pub trait Keeper: Send {
    fn asks(&mut self, request: &Request) -> vde_vault::Result<Reply>;
}

pub trait Reach: Send {
    fn opens_the_door(&mut self) -> vde_vault::Result<Box<dyn Keeper>>;

    fn shuts_out_the_others(&mut self);
}

pub struct Door(pub Post<Message>);

pub struct Who {
    pub checker: Checker,
    pub name: String,
}

pub struct Hands {
    reach: Box<dyn Reach>,
    keeper: Option<Box<dyn Keeper>>,
    who: Box<dyn FnMut() -> Option<Who> + Send>,
    pause: fn(u32) -> Duration,
    wrong: u32,
    is_shut: bool,
    data: Option<PathBuf>,
    copied_into: PathBuf,
    in_the_wallet: Option<Content>,
}

#[derive(Debug)]
pub struct Courier {
    errands: Option<Sender<Errand>>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper for Line {
    fn asks(&mut self, request: &Request) -> vde_vault::Result<Reply> {
        Self::asks(self, request)
    }
}

impl Reach for Door {
    fn opens_the_door(&mut self) -> vde_vault::Result<Box<dyn Keeper>> {
        if let Err(errno) = set_dumpable_behavior(DumpableBehavior::Dumpable) {
            eprintln!("vde-keyring: the keeper may not know this program: {errno}");
        }

        let line = Line::here()?;
        let mut watches = Line::here()?;

        line.stream()
            .set_read_timeout(Some(ANSWERS_WITHIN))
            .map_err(|source| vde_vault::Error::LineBroke { source })?;
        watches.says(&Request::Watches)?;

        let post = self.0.clone();

        thread::spawn(move || {
            while let Ok(Reply::Changed) = watches.hears::<Reply>() {
                post.send(Message::Answered(Answer::Changed));
            }

            post.send(Message::Answered(Answer::Lost));
        });
        Ok(Box::new(line))
    }

    fn shuts_out_the_others(&mut self) {
        if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
            eprintln!("vde-keyring: other programs may look into it: {errno}");
        }
    }
}

impl Hands {
    pub fn over(reach: impl Reach + 'static) -> Self {
        Self {
            reach: Box::new(reach),
            keeper: None,
            who: Box::new(who_is_here),
            pause: waits_after,
            wrong: 0,
            is_shut: false,
            data: of_data().first().cloned(),
            copied_into: door().parent().map(Path::to_path_buf).unwrap_or_default(),
            in_the_wallet: None,
        }
    }

    #[cfg(test)]
    pub fn checking(
        self,
        who: impl FnMut() -> Option<Who> + Send + 'static,
        pause: fn(u32) -> Duration,
    ) -> Self {
        Self {
            who: Box::new(who),
            pause,
            ..self
        }
    }

    #[cfg(test)]
    pub fn with_wallets_in(self, folder: &Path) -> Self {
        Self {
            data: Some(folder.to_path_buf()),
            copied_into: folder.to_path_buf(),
            ..self
        }
    }

    pub fn does(&mut self, errand: Errand) -> Vec<Answer> {
        match errand {
            Errand::Reconnects => {
                self.keeper = None;
                self.looks()
            }

            Errand::Looks => self.looks(),

            Errand::Opens {
                recipe,
                password,
                is_former,
            } => self.opens(recipe, &password, is_former),

            Errand::BeginsAnew => self.changes(vec![Request::BeginsAnew]),
            Errand::Closes => self.changes(vec![Request::Closes]),
            Errand::Tells(requests) => self.changes(requests),

            Errand::Reveals(place, purpose) => {
                vec![match self.asks(&Request::Reveals(place.clone())) {
                    Ok(Reply::Revealed(value)) => Answer::Revealed(place, purpose, value),
                    other => refused(other),
                }]
            }

            Errand::SavesACopy { to, password } => {
                vec![Answer::CopySaved(self.saves_a_copy(&to, &password))]
            }

            Errand::BringsBack { from, password } => {
                let brought = self.brings_back(&from, &password);
                let mut answers = vec![Answer::BroughtBack(brought)];

                answers.extend(self.looks());
                answers
            }

            Errand::BeginsWithACopy {
                from,
                password,
                recipe,
                login,
            } => {
                let brought = self.begins_with_a_copy((&from, &password), (recipe, &login));
                let mut answers = vec![Answer::BroughtBack(brought)];

                answers.extend(self.looks());
                answers
            }

            Errand::FindsWallets => {
                vec![Answer::FoundWallets(self.data.as_deref().map_or_else(
                    Vec::new,
                    |data| {
                        let mut wallets = kept_in(&data.join("kwalletd"));

                        wallets.extend(keyrings_in(&data.join("keyrings")));
                        wallets
                    },
                ))]
            }

            Errand::OpensAWallet { wallet, password } => {
                vec![Answer::WalletOpened(
                    self.opens_a_wallet(&wallet, &password),
                )]
            }

            Errand::TakesTheWalletIn => {
                let mut answers = vec![Answer::CameOver(self.takes_the_wallet_in())];

                answers.extend(self.looks());
                answers
            }

            Errand::LeavesTheWallet => {
                self.in_the_wallet = None;
                Vec::new()
            }

            Errand::ChoosesWhereToSave(_) | Errand::ChoosesACopy | Errand::ChoosesAProgram(_) => {
                Vec::new()
            }
        }
    }

    fn asks(&mut self, request: &Request) -> Result<Reply, Refusal> {
        let keeper = match &mut self.keeper {
            Some(keeper) => keeper,

            None => {
                let keeper = self.reach.opens_the_door().map_err(|error| {
                    eprintln!("vde-keyring: {error}");
                    self.reach.shuts_out_the_others();

                    match error {
                        vde_vault::Error::AnotherAtTheDoor { .. }
                        | vde_vault::Error::DoorNotKnown { .. } => Refusal::NotVerified,
                        _ => Refusal::Unreached,
                    }
                })?;

                self.is_shut = false;
                self.keeper.insert(keeper)
            }
        };

        let reply = keeper.asks(request);

        if !std::mem::replace(&mut self.is_shut, true) {
            self.reach.shuts_out_the_others();
        }

        reply.map_err(|error| {
            eprintln!("vde-keyring: {error}");
            self.keeper = None;
            Refusal::Unreached
        })
    }

    fn stands(&mut self) -> Result<Stands, Refusal> {
        match self.asks(&Request::Stands)? {
            Reply::Stands(stands) => Ok(stands),

            other => Err(refusal_in(other)),
        }
    }

    fn looks(&mut self) -> Vec<Answer> {
        let stands = match self.stands() {
            Ok(stands) => stands,
            Err(refusal) => return vec![said(refusal)],
        };

        if !stands.is_open {
            return vec![Answer::Stands(stands)];
        }

        match self.asks(&Request::Lists) {
            Ok(Reply::Listed(listed)) => vec![Answer::Stands(stands), Answer::Listed(listed)],
            Ok(Reply::IsClosed) => vec![Answer::Stands(Stands {
                is_open: false,
                ..stands
            })],
            other => vec![Answer::Stands(stands), refused(other)],
        }
    }

    fn is_of_the_login(&mut self, password: &Secret) -> Option<bool> {
        let who = (self.who)()?;
        let is_right = who
            .checker
            .is_right(&who.name, password)
            .inspect_err(|error| eprintln!("vde-keyring: {error}"))
            .ok()?;

        if !is_right {
            thread::sleep((self.pause)(self.wrong));
            self.wrong = self.wrong.saturating_add(1);
        }

        Some(is_right)
    }

    fn opens(&mut self, recipe: Recipe, password: &Secret, is_former: bool) -> Vec<Answer> {
        if !is_former {
            match self.is_of_the_login(password) {
                Some(true) => {}
                Some(false) => return vec![Answer::NotThePassword],
                None => return vec![Answer::CannotCheck],
            }
        }

        let key = match recipe.makes(password) {
            Ok(key) => key,

            Err(error) => {
                eprintln!("vde-keyring: {error}");
                return vec![Answer::WillNotOpen];
            }
        };
        let replied = self.asks(&Request::Opens {
            recipe,
            key,
            is_checked: !is_former,
        });
        let mut answers = vec![match replied {
            Ok(Reply::Done) => {
                self.wrong = 0;
                Answer::Opened
            }

            Ok(Reply::WrongKey) => {
                thread::sleep((self.pause)(self.wrong));
                self.wrong = self.wrong.saturating_add(1);
                Answer::WrongKey
            }

            Ok(Reply::Failed { why }) => match self.stands() {
                Ok(stands) if stands.is_open => Answer::Refused(Refusal::Failed { why }),
                _ => return vec![Answer::WillNotOpen],
            },

            other => refused(other),
        }];

        if !matches!(answers[0], Answer::Refused(Refusal::Unreached)) {
            answers.extend(self.looks());
        }

        answers
    }

    fn changes(&mut self, requests: Vec<Request>) -> Vec<Answer> {
        let mut answers = Vec::new();

        for request in requests {
            match self.asks(&request) {
                Ok(Reply::Done) => {}

                other => {
                    answers.push(refused(other));
                    break;
                }
            }
        }

        if !answers.contains(&Answer::Lost) && !answers.contains(&Answer::NotVerified) {
            answers.extend(self.looks());
        }

        answers
    }

    fn saves_a_copy(&mut self, to: &Path, password: &Secret) -> Result<(), NotSaved> {
        let not_made = |error: vde_vault::Error| NotSaved::KeyNotMade {
            why: vde_words::reason(&error),
        };
        let recipe = Recipe::fresh().map_err(not_made)?;

        let key = recipe.makes(password).map_err(not_made)?;
        let copy = match self.asks(&Request::Copies { recipe, key }) {
            Ok(Reply::Copied(copy)) => copy,
            Ok(other) => return Err(NotSaved::Refused(refusal_in(other))),
            Err(refusal) => return Err(NotSaved::Refused(refusal)),
        };

        written_for_the_person_alone(to, copy.reveal()).map_err(|error| NotSaved::NotWritten {
            why: vde_words::reason(&error),
        })
    }

    fn brings_back(&mut self, from: &Path, password: &Secret) -> Result<usize, NotBroughtBack> {
        let (copy, key) = copy_with_its_key(from, password)?;

        let replied = self.asks(&Request::BringsBack { copy, key });

        many_brought_back(replied)
    }

    fn begins_with_a_copy(
        &mut self,
        (from, password): (&Path, &Secret),
        (recipe, login): (Recipe, &Secret),
    ) -> Result<usize, NotBroughtBack> {
        match self.is_of_the_login(login) {
            Some(true) => {}
            Some(false) => return Err(NotBroughtBack::NotTheLoginPassword),
            None => return Err(NotBroughtBack::CannotCheck),
        }

        let (copy, key) = copy_with_its_key(from, password)?;
        let login = key_made(&recipe, login)?;

        let replied = self.asks(&Request::BeginsWithACopy {
            copy,
            key,
            recipe,
            login,
        });

        many_brought_back(replied)
    }

    fn opens_a_wallet(
        &mut self,
        wallet: &Wallet,
        password: &Secret,
    ) -> Result<InTheWallet, NotBroughtOver> {
        let found = wallet.read(password, &self.copied_into)?;
        let mut kept = Content::default();

        kept.rings = match self.asks(&Request::Lists) {
            Ok(Reply::Listed(listed)) => listed.rings,
            Ok(other) => return Err(NotBroughtOver::Refused(refusal_in(other))),
            Err(refusal) => return Err(NotBroughtOver::Refused(refusal)),
        };

        let counted = InTheWallet {
            many: found.items().count(),
            missing: kept.lacks(&found),
        };

        self.in_the_wallet = Some(found);
        Ok(counted)
    }

    fn takes_the_wallet_in(&mut self) -> Result<usize, NotBroughtOver> {
        let Some(found) = self.in_the_wallet.take() else {
            return Ok(0);
        };
        let (copy, key) = sealed(found).map_err(|error| NotBroughtOver::NotSealed {
            why: vde_words::reason(&error),
        })?;

        match self.asks(&Request::BringsBack { copy, key }) {
            Ok(Reply::BroughtBack { many }) => Ok(many),
            Ok(other) => Err(NotBroughtOver::Refused(refusal_in(other))),
            Err(refusal) => Err(NotBroughtOver::Refused(refusal)),
        }
    }
}

impl Courier {
    pub fn started(mut hands: Hands, post: Post<Message>) -> io::Result<Self> {
        let (errands, sent) = channel::<Errand>();
        let thread = thread::Builder::new()
            .name("keeper".to_owned())
            .spawn(move || {
                for errand in sent {
                    for answer in hands.does(errand) {
                        post.send(Message::Answered(answer));
                    }
                }
            })?;

        Ok(Self {
            errands: Some(errands),
            thread: Some(thread),
        })
    }

    pub fn sends(&self, errand: Errand) {
        if let Some(errands) = &self.errands
            && errands.send(errand).is_err()
        {
            eprintln!("vde-keyring: nobody takes what is to be done");
        }
    }
}

impl Drop for Courier {
    fn drop(&mut self) {
        self.errands = None;

        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!("vde-keyring: the last things to be done were not done");
        }
    }
}

fn key_made(recipe: &Recipe, password: &Secret) -> Result<Key, NotBroughtBack> {
    recipe
        .makes(password)
        .map_err(|error| NotBroughtBack::KeyNotMade {
            why: vde_words::reason(&error),
        })
}

fn copy_with_its_key(from: &Path, password: &Secret) -> Result<(Bytes, Key), NotBroughtBack> {
    let copy = read_whole(from).map_err(|error| NotBroughtBack::NotRead {
        why: vde_words::reason(&error),
    })?;
    let closed = Closed::understood(copy.reveal()).map_err(|_| NotBroughtBack::NotACopy)?;
    let recipe = closed
        .recipe(By::Password)
        .or_else(|| closed.recipe(By::Login))
        .ok_or(NotBroughtBack::NotACopy)?;
    let key = key_made(&recipe, password)?;

    Ok((copy, key))
}

fn many_brought_back(replied: Result<Reply, Refusal>) -> Result<usize, NotBroughtBack> {
    match replied {
        Ok(Reply::BroughtBack { many }) => Ok(many),
        Ok(Reply::WrongKey) => Err(NotBroughtBack::NotThePassword),
        Ok(other) => Err(NotBroughtBack::Refused(refusal_in(other))),
        Err(refusal) => Err(NotBroughtBack::Refused(refusal)),
    }
}

fn who_is_here() -> Option<Who> {
    let found = Checker::found().and_then(|checker| {
        People::who_runs_this().map(|person| Who {
            checker,
            name: person.name,
        })
    });

    found
        .inspect_err(|error| eprintln!("vde-keyring: {error}"))
        .ok()
}

fn sealed(content: Content) -> vde_vault::Result<(Bytes, Key)> {
    let key = Key::random()?;
    let mut vault = Vault::new(By::Password, Recipe::fresh()?, &key)?;

    vault.content = content;
    vault.closed().map(|(copy, _)| (Bytes::owned(copy), key))
}

fn refusal_in(reply: Reply) -> Refusal {
    match reply {
        Reply::IsClosed => Refusal::Locked,
        Reply::IsNotThere => Refusal::Gone,
        Reply::Failed { why } => Refusal::Failed { why },
        _ => Refusal::NotUnderstood,
    }
}

fn said(refusal: Refusal) -> Answer {
    match refusal {
        Refusal::Unreached => Answer::Lost,
        Refusal::NotVerified => Answer::NotVerified,
        refusal => Answer::Refused(refusal),
    }
}

fn refused(replied: Result<Reply, Refusal>) -> Answer {
    said(replied.map_or_else(|refusal| refusal, refusal_in))
}

pub fn written_for_the_person_alone(to: &Path, bytes: &[u8]) -> io::Result<()> {
    const ONLY_THE_OWNER: u32 = 0o600;

    let aside = to.with_added_extension(format!("part-{}", process::id()));
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(ONLY_THE_OWNER)
        .open(&aside)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&aside, to));

    if written.is_err() {
        let _ = fs::remove_file(&aside);
    }

    written
}

fn read_whole(from: &Path) -> io::Result<Bytes> {
    const LONGEST: u64 = 32 * 1024 * 1024;

    let file = File::open(from)?;
    let kind = file.metadata()?;

    if !kind.is_file() || kind.len() > LONGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let mut bytes = Vec::with_capacity(kind.len() as usize);

    file.take(LONGEST).read_to_end(&mut bytes)?;
    Ok(Bytes::owned(bytes))
}
