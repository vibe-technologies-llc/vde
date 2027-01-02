#[cfg(test)]
mod tests;

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_asking::{Asker, Attached, Proxies, Stop, Trust, Uploaded};
use vde_picture::Format;
use vde_programs::{Mimes, Openers};
use vde_services::{NoKey, Uploaders, Usual};
use vde_toolkit::config::{Pictures, Settings};
use vde_words::common;
use zbus::{Connection, block_on};

use crate::{
    error::{Error, Result},
    kept::{self, Heard, Note, Noted, OPENS, SHOWS, Showing, Signals},
    words,
};

pub const UPLOADS: &str = "document-send";

const CANCELS: &str = "cancel";
const OPENS_THE_LINK: &str = "open";
const RETRIES: &str = "retry";
const COPIES: &str = "edit-copy";
const COPIES_THE_DELETION: &str = "deletion";
const COPIES_THE_THUMBNAIL: &str = "thumbnail";

pub trait Speaks {
    fn shows(&self, note: &Note<'_>, showing: Showing);
    fn hears(&self, within: Option<Duration>) -> Said;
    fn leaves(&self);
}

pub trait Deeds {
    fn copies(&self, link: &str) -> bool;
    fn opens(&self, link: &str);
    fn shows_in_its_folder(&self, path: &Path);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Chosen(String),
    Over,
    Nothing,
}

pub struct Uploading<'a> {
    pub path: &'a Path,
    pub uploaders: &'a Uploaders,
    pub asker: Asker,
    pub wanted: Option<String>,
    pub copies_the_link: bool,
    pub agreed: PathBuf,
}

struct OnTheBus {
    bus: Connection,
    noted: Arc<Mutex<Noted>>,
    heard: Receiver<Heard>,
    waiting: RefCell<VecDeque<Heard>>,
    was_answered: Cell<bool>,
}

struct ForThePerson;

enum Ended {
    Well(Uploaded),
    Stopped,
    Failed(String),
}

impl Uploading<'_> {
    pub fn runs(&self, speaks: &dyn Speaks, deeds: &dyn Deeds) {
        loop {
            let Some(usual) = self.uploaders.usual(self.wanted.as_deref()) else {
                self.tells_that_it_failed(speaks, words::no_uploader());

                if self.is_tried_again(speaks, deeds) {
                    continue;
                }

                return;
            };

            if !self.may_go_to(&usual, speaks) {
                speaks.leaves();
                return;
            }

            match self.sends(&usual, speaks) {
                Ended::Well(uploaded) => {
                    self.tells_the_link(&uploaded, speaks, deeds);
                    return;
                }

                Ended::Stopped => {
                    speaks.leaves();
                    return;
                }

                Ended::Failed(why) => {
                    self.tells_that_it_failed(speaks, &why);

                    if !self.is_tried_again(speaks, deeds) {
                        return;
                    }
                }
            }
        }
    }

    fn may_go_to(&self, usual: &Usual, speaks: &dyn Speaks) -> bool {
        let line = format!("{} {}", usual.id, usual.uploader.hosts().join(","));
        let known = fs::read_to_string(&self.agreed).unwrap_or_default();

        if known.lines().any(|known| known == line) {
            return true;
        }

        speaks.shows(
            &Note {
                title: words::upload_to(usual.uploader.host()),
                about: self.name(),
                picture: Some(self.path),
                actions: vec![(UPLOADS, words::upload()), (CANCELS, common::cancel())],
            },
            Showing {
                stays: true,
                share: None,
            },
        );

        if speaks.hears(None) != Said::Chosen(UPLOADS.to_owned()) {
            return false;
        }

        if let Err(error) = vde_work::keep_the_state(&self.agreed, &format!("{known}{line}\n")) {
            eprintln!("vde-shot: the uploader will be asked about again: {error}");
        }

        true
    }

    fn sends(&self, usual: &Usual, speaks: &dyn Speaks) -> Ended {
        const BETWEEN_TWO_LOOKS: Duration = Duration::from_millis(250);

        let shows = |percent: u8| {
            speaks.shows(
                &Note {
                    title: words::uploading().to_owned(),
                    about: usual.uploader.name.clone(),
                    picture: Some(self.path),
                    actions: vec![(CANCELS, common::cancel())],
                },
                Showing {
                    stays: true,
                    share: Some(percent),
                },
            );
        };

        shows(0);

        let secrets = match self.uploaders.secrets_of(usual) {
            Ok(secrets) => secrets,
            Err(NoKey::Missing { label }) => return Ended::Failed(words::key_is_missing(&label)),
            Err(NoKey::KeyringClosed) => return Ended::Failed(words::keyring_closed().to_owned()),
        };

        let picture = match self.picture() {
            Ok(picture) => picture,
            Err(error) => return Ended::Failed(error.to_string()),
        };
        let whole = picture.bytes.len().max(1) as u64;
        let (stop, sent) = (Stop::new(), Arc::<AtomicU64>::default());

        thread::scope(|scope| {
            let (says, done) = channel();
            let (stops, counts) = (stop.clone(), Arc::clone(&sent));

            scope.spawn(move || {
                let _ = says.send(usual.uploader.uploads(
                    &self.asker,
                    picture,
                    &secrets,
                    (&stops, &counts),
                ));
            });

            let mut shown = 0;

            let ended = loop {
                match done.recv_timeout(BETWEEN_TWO_LOOKS) {
                    Ok(ended) => break Some(ended),
                    Err(RecvTimeoutError::Disconnected) => break None,
                    Err(RecvTimeoutError::Timeout) => {}
                }

                if speaks.hears(Some(Duration::ZERO)) == Said::Chosen(CANCELS.to_owned()) {
                    stop.stop();
                }

                let percent = (sent.load(Ordering::Relaxed) * 100 / whole).min(99) as u8;

                if percent != shown && !stop.is_stopped() {
                    shown = percent;
                    shows(percent);
                }
            };

            match ended {
                Some(Ok(uploaded)) => Ended::Well(uploaded),
                _ if stop.is_stopped() => Ended::Stopped,
                Some(Err(trouble)) => Ended::Failed(trouble.told_by(&usual.uploader.name)),
                None => Ended::Failed(words::upload_broke_off().to_owned()),
            }
        })
    }

    fn picture(&self) -> Result<Attached> {
        let bytes = fs::read(self.path).map_err(|source| Error::NotKept {
            path: self.path.to_owned(),
            source,
        })?;
        let kind = match Format::of(self.path) {
            Some(Format::Jpeg) => "image/jpeg",
            Some(Format::WebP) => "image/webp",
            _ => "image/png",
        };

        Ok(Attached {
            name: self.name(),
            kind: kind.to_owned(),
            bytes: bytes.into(),
        })
    }

    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn tells_the_link(&self, uploaded: &Uploaded, speaks: &dyn Speaks, deeds: &dyn Deeds) {
        let link = &uploaded.link;
        let is_copied = self.copies_the_link && deeds.copies(link);

        let mut actions = vec![(OPENS, common::open()), (OPENS_THE_LINK, common::open())];

        if !is_copied {
            actions.push((COPIES, words::copy_the_link()));
        }

        if uploaded.deletion.is_some() {
            actions.push((COPIES_THE_DELETION, words::copy_the_deletion_link()));
        }

        if uploaded.thumbnail.is_some() {
            actions.push((COPIES_THE_THUMBNAIL, words::copy_the_thumbnail_link()));
        }

        speaks.shows(
            &Note {
                title: if is_copied {
                    words::link_copied().to_owned()
                } else {
                    words::uploaded().to_owned()
                },
                about: link.clone(),
                picture: Some(self.path),
                actions,
            },
            Showing::default(),
        );

        while let Said::Chosen(action) = speaks.hears(None) {
            let copied = match action.as_str() {
                COPIES => Some(link),
                COPIES_THE_DELETION => uploaded.deletion.as_ref(),
                COPIES_THE_THUMBNAIL => uploaded.thumbnail.as_ref(),

                OPENS | OPENS_THE_LINK => {
                    deeds.opens(link);
                    None
                }

                _ => None,
            };

            if let Some(link) = copied {
                deeds.copies(link);
            }
        }
    }

    fn tells_that_it_failed(&self, speaks: &dyn Speaks, why: &str) {
        speaks.shows(
            &Note {
                title: words::not_uploaded().to_owned(),
                about: why.to_owned(),
                picture: Some(self.path),
                actions: vec![
                    (RETRIES, words::retry()),
                    (SHOWS, words::show_in_its_folder()),
                ],
            },
            Showing::default(),
        );
    }

    fn is_tried_again(&self, speaks: &dyn Speaks, deeds: &dyn Deeds) -> bool {
        while let Said::Chosen(action) = speaks.hears(None) {
            match action.as_str() {
                RETRIES => return true,
                SHOWS => deeds.shows_in_its_folder(self.path),
                _ => {}
            }
        }

        false
    }
}

impl OnTheBus {
    fn here() -> zbus::Result<Self> {
        let bus = block_on(Connection::session())?;
        let noted = Arc::<Mutex<Noted>>::default();
        let (says, heard) = channel();
        let of = Arc::clone(&noted);
        let mut signals = block_on(Signals::of(&bus))?;

        thread::spawn(move || {
            while let Some(message) = block_on(signals.next()) {
                let heard = message
                    .ok()
                    .and_then(|message| kept::heard(&message, &of.lock()));

                if let Some(heard) = heard
                    && says.send(heard).is_err()
                {
                    return;
                }
            }
        });

        Ok(Self {
            bus,
            noted,
            heard,
            waiting: RefCell::default(),
            was_answered: Cell::new(false),
        })
    }

    fn forgets_what_is_over(&self) {
        let mut waiting = self.waiting.borrow_mut();

        waiting.extend(self.heard.try_iter());
        waiting.retain(|heard| *heard != Heard::Over);
    }
}

impl Speaks for OnTheBus {
    fn shows(&self, note: &Note<'_>, showing: Showing) {
        self.forgets_what_is_over();

        let before = if self.was_answered.take() {
            0
        } else {
            self.noted.lock().number
        };

        match block_on(kept::noted(&self.bus, note, (before, showing))) {
            Ok(noted) => *self.noted.lock() = noted,
            Err(error) => eprintln!("vde-shot: nobody was told of the upload: {error}"),
        }
    }

    fn hears(&self, within: Option<Duration>) -> Said {
        let first = self.waiting.borrow_mut().pop_front();

        let heard = match (first, within) {
            (Some(heard), _) => Ok(heard),

            (None, None) => self
                .heard
                .recv()
                .map_err(|_| RecvTimeoutError::Disconnected),

            (None, Some(within)) => self.heard.recv_timeout(within),
        };

        match heard {
            Ok(Heard::Chosen(action)) => {
                self.was_answered.set(true);
                Said::Chosen(action)
            }

            Ok(Heard::Over) | Err(RecvTimeoutError::Disconnected) => Said::Over,
            Err(RecvTimeoutError::Timeout) => Said::Nothing,
        }
    }

    fn leaves(&self) {
        let number = self.noted.lock().number;

        if number > 0 {
            let _ = block_on(kept::closes(&self.bus, number));
        }
    }
}

impl Deeds for ForThePerson {
    fn copies(&self, link: &str) -> bool {
        kept::words_held(link)
            .inspect_err(|error| eprintln!("vde-shot: the link was not copied: {error}"))
            .unwrap_or(false)
    }

    fn opens(&self, link: &str) {
        let scheme = link.split_once(':').map_or("https", |(scheme, _)| scheme);
        let openers = Openers::load();

        if let Some(program) = openers
            .of(&format!("x-scheme-handler/{scheme}"), &Mimes::load())
            .first()
        {
            let _ = vde_programs::visit(program, link, &vde_toolkit::said_to_a_new_program());
        }
    }

    fn shows_in_its_folder(&self, path: &Path) {
        kept::show_in_its_folder(path);
    }
}

pub fn can_be_offered(pictures: &Pictures) -> bool {
    pictures.uploads
        && Uploaders::of_the_person()
            .is_some_and(|uploaders| uploaders.usual(pictures.uploader.as_deref()).is_some())
}

pub fn begins(path: &Path) -> Option<Child> {
    env::current_exe()
        .and_then(|program| {
            Command::new(program)
                .arg(crate::UPLOAD)
                .arg(path)
                .envs(vde_toolkit::said_to_a_new_program())
                .stdin(Stdio::null())
                .spawn()
        })
        .inspect_err(|error| eprintln!("vde-shot: the upload did not begin: {error}"))
        .ok()
}

pub fn run(path: &Path) -> Result<()> {
    const AGENT: &str = concat!("vde-shot/", env!("CARGO_PKG_VERSION"));
    const AGREED: &str = "agreed-uploads";

    let pictures = Settings::load().unwrap_or_default().pictures;

    if !pictures.uploads {
        return Err(Error::UploadIsOff);
    }

    let uploaders = Uploaders::of_the_person().ok_or(Error::NoHome)?;
    let agreed = vde_work::place_of_the_state(AGREED).ok_or(Error::NoHome)?;
    let speaks = OnTheBus::here().map_err(|source| Error::NobodyToTell {
        source: Box::new(source),
    })?;

    Uploading {
        path,
        uploaders: &uploaders,
        asker: Asker::new(AGENT, Proxies::FromEnvironment, Trust::System),
        wanted: pictures.uploader,
        copies_the_link: pictures.copies_the_link,
        agreed,
    }
    .runs(&speaks, &ForThePerson);
    Ok(())
}
