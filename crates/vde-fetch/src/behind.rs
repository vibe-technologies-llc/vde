use std::{
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::Secret;
use vde_programs::{FOLDER, Mimes};
use vde_status::{AskedOfOngoing, Heeded, Ongoing, Progress, TellsOngoing, Tidings};
use vde_toolkit::{AskedAgain, Door, Post, Stay};
use vde_words::{common, sized};

use crate::{
    app::Message,
    awake::Awake,
    fetches::{Download, Event, Fetches, Limits, Number, Pace, Tells, Told, Wish},
    opening,
    prefs::Prefs,
    providers::Places,
    rpc::{CannotListen, Patience, SecretFile, Server},
    words,
};

pub const PROGRAM: &str = "vde-fetch";
const SHOW: &str = "show";
const OPEN: &str = "open";

#[derive(Default)]
struct State {
    window: Option<(u64, Post<Message>)>,
    windows: u64,
    door: Option<Door>,
    stay: Option<Stay>,
    told: Told,
    progress: Progress,
    ongoing: Option<TellsOngoing>,
    news: Vec<(Arc<Download>, bool)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Listening {
    #[default]
    Off,
    On(u16),
    PortTaken(u16),
    Failed,
}

#[derive(Default)]
struct Others {
    server: Option<Server>,
    secret: Option<Secret>,
    listening: Listening,
}

struct Notice {
    tidings: Tidings,
    answers: Vec<(&'static str, String)>,
    path: Option<PathBuf>,
}

pub struct Behind {
    fetches: OnceLock<Arc<dyn Fetches>>,
    state: Mutex<State>,
    notifies: AtomicBool,
    is_looked_at: AtomicBool,
    awake: OnceLock<Awake>,
    stays_awake: AtomicBool,
    prefs: Mutex<Prefs>,
    surroundings: OnceLock<(SecretFile, PathBuf)>,
    places: OnceLock<Places>,
    patience: Mutex<Patience>,
    others: Mutex<Others>,
}

impl Behind {
    pub fn begun<E>(
        begins: impl FnOnce(Tells) -> Result<Arc<dyn Fetches>, E>,
    ) -> Result<Arc<Self>, E> {
        let behind = Arc::new(Self {
            fetches: OnceLock::new(),
            state: Mutex::default(),
            notifies: AtomicBool::new(true),
            is_looked_at: AtomicBool::new(false),
            awake: OnceLock::new(),
            stays_awake: AtomicBool::new(true),
            prefs: Mutex::default(),
            surroundings: OnceLock::new(),
            places: OnceLock::new(),
            patience: Mutex::default(),
            others: Mutex::default(),
        });
        let hears = Arc::downgrade(&behind);

        let fetches = begins(Arc::new(move |event| {
            if let Some(behind) = hears.upgrade() {
                behind.hears(event);
            }
        }))?;

        let _ = behind.fetches.set(fetches);
        Ok(behind)
    }

    pub fn wishes(&self, wish: Wish) {
        if let Some(fetches) = self.fetches.get() {
            fetches.wishes(wish);
        }
    }

    pub fn link_of(&self, number: Number) -> Option<String> {
        self.fetches.get()?.link_of(number)
    }

    pub fn paces(&self, long: Duration, count: usize) -> Vec<Pace> {
        self.fetches
            .get()
            .map(|fetches| fetches.paces(long, count))
            .unwrap_or_default()
    }

    pub fn browsers(&self) -> Vec<String> {
        self.fetches
            .get()
            .map(|fetches| fetches.browsers())
            .unwrap_or_default()
    }

    pub fn fetches(&self) -> Option<Arc<dyn Fetches>> {
        self.fetches.get().cloned()
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().clone()
    }

    pub fn knows(&self, prefs: &Prefs) {
        prefs.clone_into(&mut self.prefs.lock());
    }

    pub fn limits_are(&self, limits: Limits) {
        let prefs = {
            let mut prefs = self.prefs.lock();

            prefs.limits = limits.clone();
            prefs.clone()
        };

        prefs.save_in_background();
        self.wishes(Wish::Limit(limits.clone()));

        if let Some((_, window)) = &self.state.lock().window {
            window.send(Message::LimitsAre(limits));
        }
    }

    pub fn lives_in(&self, secret: SecretFile, home: PathBuf) {
        let _ = self.surroundings.set((secret, home));
    }

    pub fn finds_providers_in(&self, places: Places) {
        let _ = self.places.set(places);
    }

    pub fn places(&self) -> Option<Places> {
        self.places.get().cloned()
    }

    #[cfg(test)]
    pub fn waits(&self, patience: Patience) {
        *self.patience.lock() = patience;
    }

    pub fn serves(self: &Arc<Self>) {
        let wanted = self.prefs.lock().other_programs;
        let mut others = self.others.lock();

        others.server = None;

        if !wanted.may_add {
            others.secret = None;
            others.listening = Listening::Off;
            return;
        }

        match self.begins_to_serve(wanted.port) {
            Ok((server, secret)) => {
                others.listening = Listening::On(server.port());
                others.server = Some(server);
                others.secret = Some(secret);
            }

            Err(error) => {
                eprintln!("{PROGRAM}: other programs cannot add downloads: {error}");

                others.listening = match error {
                    CannotListen::PortTaken(port) => Listening::PortTaken(port),
                    _ => Listening::Failed,
                };
            }
        }
    }

    fn begins_to_serve(self: &Arc<Self>, port: u16) -> Result<(Server, Secret), CannotListen> {
        let (file, home) = self
            .surroundings
            .get()
            .ok_or_else(|| CannotListen::Io(std::io::ErrorKind::NotFound.into()))?;
        let secret = file.read_or_made()?;

        let server = Server::begun(
            Arc::downgrade(self),
            port,
            secret.clone(),
            home.clone(),
            *self.patience.lock(),
        )?;

        Ok((server, secret))
    }

    pub fn listening(&self) -> Listening {
        self.others.lock().listening
    }

    pub fn secret(&self) -> Option<Secret> {
        self.others.lock().secret.clone()
    }

    pub fn makes_a_new_secret(self: &Arc<Self>) {
        if let Some((file, _)) = self.surroundings.get() {
            if let Err(error) = file.made_anew() {
                eprintln!("{PROGRAM}: the secret stays as it was: {error}");
            }

            self.serves();
        }
    }

    #[cfg(test)]
    pub fn addresses(&self) -> Vec<std::net::SocketAddr> {
        self.others
            .lock()
            .server
            .as_ref()
            .map(|server| server.addresses().to_vec())
            .unwrap_or_default()
    }

    pub fn notifies(&self, notifies: bool) {
        self.notifies.store(notifies, Ordering::Relaxed);
    }

    pub fn keeps_awake_by(&self, awake: Awake) {
        let _ = self.awake.set(awake);

        self.rouses(&self.state.lock().told);
    }

    pub fn stays_awake(&self, stays_awake: bool) {
        self.stays_awake.store(stays_awake, Ordering::Relaxed);
        self.rouses(&self.state.lock().told);
    }

    pub fn is_looked_at(&self, is_looked_at: bool) {
        self.is_looked_at.store(is_looked_at, Ordering::Relaxed);
    }

    pub fn window_opens(&self, post: Post<Message>, door: Option<Door>) -> (u64, Told) {
        let mut state = self.state.lock();

        state.windows += 1;

        let window = state.windows;

        state.window = Some((window, post));
        state.door = door.or(state.door.take());
        state.stay = None;
        state.goes_on_without_a_window(None);
        (window, state.told.clone())
    }

    pub fn window_closes(&self, window: u64) {
        let mut state = self.state.lock();

        if state
            .window
            .as_ref()
            .is_some_and(|(open, _)| *open == window)
        {
            state.window = None;
            self.is_looked_at(false);
        }
    }

    pub fn keeps_going(self: &Arc<Self>) {
        let mut state = self.state.lock();

        state.stay = state.door.as_ref().and_then(Door::stays_without_a_window);

        if state.ongoing.is_none() && !cfg!(test) {
            let heeds = Arc::downgrade(self);

            state.ongoing = Some(TellsOngoing::heeding(move |asked| {
                if let Some(behind) = heeds.upgrade() {
                    behind.is_asked(asked);
                }
            }));
        }
    }

    pub fn ends(&self) {
        self.others.lock().server = None;

        if let Some(fetches) = self.fetches.get() {
            fetches.ends();
        }
    }

    pub fn is_asked_again(&self, AskedAgain { said, token }: AskedAgain) -> bool {
        let state = self.state.lock();

        if let Some((_, window)) = &state.window
            && window.send(Message::AskedAgain(said.clone(), token.clone()))
        {
            return true;
        }

        let door = state.door.clone();

        drop(state);
        door.is_some_and(|door| door.opens(said, token))
    }

    pub fn hears(self: &Arc<Self>, event: Event) {
        match &event {
            Event::Told(told) => {
                self.is_told(told);

                if let Some(server) = &self.others.lock().server {
                    server.changed();
                }
            }

            Event::Finished(download) => self.tells_of(download, true),
            Event::Failed(download) => self.tells_of(download, false),
            Event::Details(_)
            | Event::Found(..)
            | Event::AreSeveral(..)
            | Event::FolderNotMade { .. } => {}
        }

        if let Some((_, window)) = &self.state.lock().window {
            window.send(Message::Heard(event));
        }
    }

    fn is_told(&self, told: &Told) {
        let mut state = self.state.lock();

        state.told = told.clone();
        self.rouses(told);

        if state.window.is_none() {
            let goes_on = told.goes_on();

            state.progress.is_at(PROGRAM, None);
            state.goes_on_without_a_window(goes_on.then_some(told));

            if !goes_on {
                state.stay = None;
            }
        } else if !cfg!(test) {
            let percent = told
                .share_of_what_runs()
                .map(|share| (share * 100.0).round() as u8);

            state.progress.is_at(PROGRAM, percent);
        }
    }

    fn rouses(&self, told: &Told) {
        if let Some(awake) = self.awake.get() {
            awake.wants(self.stays_awake.load(Ordering::Relaxed) && told.is_loading());
        }
    }

    fn is_asked(&self, asked: AskedOfOngoing) {
        match asked {
            AskedOfOngoing::Show => {
                let door = self.state.lock().door.clone();

                if let Some(door) = door {
                    door.opens(String::new(), None);
                }
            }

            AskedOfOngoing::Stop(_) | AskedOfOngoing::StopAll => {
                let told = self.state.lock().told.clone();
                let running = told
                    .downloads
                    .iter()
                    .filter(|download| download.stand.can_be_paused())
                    .map(|download| download.number)
                    .collect();

                self.wishes(Wish::Pause(running));
                self.state.lock().stay = None;
            }
        }
    }

    fn tells_of(self: &Arc<Self>, download: &Arc<Download>, is_done: bool) {
        const TOGETHER: Duration = Duration::from_millis(1200);

        let is_wanted = self.notifies.load(Ordering::Relaxed);

        if cfg!(test) || !is_wanted || self.is_looked_at.load(Ordering::Relaxed) {
            return;
        }

        let behind = Arc::clone(self);
        let mut state = self.state.lock();

        state.news.push((Arc::clone(download), is_done));

        if state.news.len() > 1 {
            return;
        }

        let stay = state.stays();

        drop(state);
        thread::spawn(move || {
            thread::sleep(TOGETHER);

            let news = std::mem::take(&mut behind.state.lock().news);

            for notice in notices_of(&news) {
                behind.gives(notice);
            }

            drop(stay);
        });
    }

    fn gives(self: &Arc<Self>, notice: Notice) {
        let behind = Arc::clone(self);
        let stay = self.state.lock().stays();
        let path = notice.path;

        notice
            .tidings
            .told_with_answers(PROGRAM, notice.answers, move |heeded| {
                match (heeded, path) {
                    (Heeded::Answered { answer, token }, Some(path)) if answer == SHOW => {
                        opening::shows(path, token);
                    }

                    (Heeded::Answered { token, .. }, Some(path)) => opening::opens(path, token),

                    (Heeded::Pressed { token } | Heeded::Answered { token, .. }, _) => {
                        behind.is_asked_again(AskedAgain {
                            said: String::new(),
                            token,
                        });
                    }

                    (Heeded::PutAway, _) => {}
                }

                drop(stay);
            });
    }
}

impl State {
    fn stays(&self) -> Option<Stay> {
        self.door.as_ref().and_then(Door::stays_without_a_window)
    }

    fn goes_on_without_a_window(&mut self, told: Option<&Told>) {
        let Some(ongoing) = &self.ongoing else {
            return;
        };

        let all = told.map(|told| Ongoing {
            program: PROGRAM.to_owned(),
            what: words::downloading_count(
                told.downloads
                    .iter()
                    .filter(|download| download.stand.is_running())
                    .count() as u64,
            ),
            about: words::by_second(sized(told.speed)),
            share: told.share_of_what_runs(),
            can_be_stopped: true,
            ..Ongoing::default()
        });

        ongoing.goes_on(all.into_iter().collect());
    }
}

fn notices_of(news: &[(Arc<Download>, bool)]) -> Vec<Notice> {
    [true, false]
        .into_iter()
        .filter_map(|is_done| {
            let told: Vec<&Download> = news
                .iter()
                .filter(|(_, done)| *done == is_done)
                .map(|(download, _)| &**download)
                .collect();

            match told.as_slice() {
                [] => None,
                [only] => Some(notice_of(only, is_done)),
                several => Some(notice_of_several(several, is_done)),
            }
        })
        .collect()
}

fn notice_of_several(downloads: &[&Download], is_done: bool) -> Notice {
    const MOST_NAMES: usize = 3;

    let count = downloads.len() as u64;
    let names: Vec<&str> = downloads
        .iter()
        .take(MOST_NAMES)
        .map(|download| download.name.as_str())
        .collect();

    Notice {
        tidings: Tidings {
            title: if is_done {
                words::several_finished(count)
            } else {
                words::several_failed(count)
            },
            body: names.join("\n"),
            icon: PROGRAM.to_owned(),
            ..tidings()
        },
        answers: Vec::new(),
        path: None,
    }
}

fn tidings() -> Tidings {
    Tidings {
        program: words::app_name().to_owned(),
        does: words::show_downloads().to_owned(),
        ..Tidings::default()
    }
}

fn notice_of(download: &Download, is_done: bool) -> Notice {
    let mimes = Mimes::load();
    let kind = if download.has_files {
        FOLDER
    } else {
        mimes.of_a_name(&download.name).unwrap_or_default()
    };

    let icon = mimes.icons_of(kind).into_iter().next();
    let body = if is_done {
        words::downloaded(sized(download.size.unwrap_or(download.done)))
    } else {
        words::download_failed().to_owned()
    };
    let answers = if is_done {
        vec![
            (SHOW, words::show_in_folder().to_owned()),
            (OPEN, common::open().to_owned()),
        ]
    } else {
        Vec::new()
    };

    Notice {
        tidings: Tidings {
            icon: icon.unwrap_or_else(|| PROGRAM.to_owned()),
            title: download.name.clone(),
            body,
            ..tidings()
        },
        answers,
        path: Some(download.path()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::notices_of;
    use crate::{
        fetches::Stand,
        made_up::{download, failed},
    };

    #[test]
    fn many_that_end_together_are_told_in_one_notification() {
        let ends = |number: u64, is_done: bool| {
            let stand = if is_done {
                Stand::Finished {
                    at: std::time::SystemTime::now(),
                }
            } else {
                failed("File not found", "")
            };

            (
                Arc::new(download(number, &format!("{number}.zip"), 1, stand)),
                is_done,
            )
        };
        let mut news: Vec<_> = (0..1000).map(|number| ends(number, true)).collect();

        news.push(ends(1000, false));

        let notices = notices_of(&news);

        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0].tidings.title, "1,000 downloads finished");
        assert_eq!(notices[0].tidings.body, "0.zip\n1.zip\n2.zip");
        assert!(notices[0].answers.is_empty() && notices[0].path.is_none());
        assert_eq!(notices[1].tidings.title, "1000.zip");
        assert_eq!(notices_of(&news[..1])[0].answers.len(), 2);
    }
}
