mod board;
mod cards;
mod chime;
mod error;
mod fetching;
mod levels;
mod notice;
mod picture;
mod service;

use std::{
    collections::HashSet,
    os::fd::{AsFd, OwnedFd},
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use jiff::{Timestamp, ZonedDateTime};
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
    time::{
        Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
        timerfd_settime,
    },
};
use vde_core::{Edge, Size};
use vde_dates::{ZoneWatch, quiet_hours_change_after};
use vde_toolkit::{
    App, Desk, Element, Lies, Lifting, Pile, Place, Ready,
    config::{Corner, Part, Settings, Watch},
    wayland::{Idle, OpenWindows},
    widgets::GrowsFrom,
};
use vde_words::common;

use crate::{
    board::{Board, Sort, Why},
    cards::{Draft, Looked},
    error::Result,
};

struct Notifications {
    board: Arc<Board>,
    at_most: usize,
    corner: Corner,
    bell: Option<Edge>,
    lifted: Option<u32>,
    opened: Option<String>,
    unfolded: HashSet<u32>,
    rested: Option<Rested>,
    draft: Option<Draft>,
    settings_at: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rested {
    One(u32),
    Stack(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Message {
    Changed,
    Dismiss(u32),
    Clear(Vec<u32>),
    Choose(u32, String),
    Rests(Rested, bool),
    Open(String),
    Fold,
    Unfold(u32),
    Begin(u32),
    Write(u32, String),
    Send(u32),
    Lifted(u32, Lifting),
    Copy(String),
    Silence(String),
    ShowTheSettings,
}

impl Notifications {
    fn new(board: Arc<Board>, settings: &Settings) -> Self {
        Self {
            board,
            at_most: at_most(settings),
            corner: settings.notifications.corner,
            bell: bell(settings),
            lifted: None,
            opened: None,
            unfolded: HashSet::new(),
            rested: None,
            draft: None,
            settings_at: None,
        }
    }

    fn rest_what_is_looked_at(&mut self, desk: &mut Desk<Message>) {
        let shown = self.board.notices();

        if self.draft.as_ref().is_some_and(|draft| {
            !shown
                .iter()
                .any(|notice| notice.id == draft.id && notice.reply.is_some())
        }) {
            self.draft = None;
            desk.takes_the_keys(false);
        }

        let looked_at = shown.iter().filter(|notice| match &self.rested {
            Some(Rested::One(id)) => notice.id == *id,
            Some(Rested::Stack(program)) => notice.program == *program,
            None => false,
        });
        let typed_into = self
            .draft
            .as_ref()
            .filter(|draft| draft.is_typed_into)
            .map(|draft| draft.id);

        let ids: Vec<u32> = looked_at
            .map(|notice| notice.id)
            .chain(typed_into)
            .chain(self.lifted)
            .chain(cards::waiting(
                &self.board.shown(Sort::Notices),
                self.at_most,
            ))
            .collect();

        self.board.rests(&ids);
    }

    fn silence(&self, program: &str) {
        let (path, program) = (self.settings_at.clone(), program.to_owned());

        self.board.silence(&program);

        let written = move || {
            let silence = |settings: &mut Settings| {
                settings.notifications.silence(&program, true);
            };
            let done = match &path {
                Some(path) => Settings::change_at(path, silence),
                None => Settings::change(silence),
            };

            if let Err(error) = done {
                eprintln!("vde-notifications: {program} could not be silenced: {error}");
            }
        };

        thread::spawn(written);
    }
}

impl App for Notifications {
    type Message = Message;

    fn title(&self) -> String {
        common::notifications().to_owned()
    }

    fn place(&self) -> Place {
        Place::Notices
    }

    fn size(&self) -> Size {
        const CARD: i32 = 344;
        const AROUND: i32 = 8;
        const TO_DRAG_IN: i32 = 132;

        let beside = match self.corner {
            Corner::Top | Corner::Bottom => 2 * TO_DRAG_IN,
            _ => AROUND + TO_DRAG_IN,
        };

        Size {
            width: CARD + beside,
            height: 100,
        }
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        self.board.tells(Sort::Notices, move || {
            post.send(Message::Changed);
        });
        self.board.rests(&[]);
        desk.post().send(Message::Changed);
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.at_most = at_most(settings);
        self.corner = settings.notifications.corner;
        self.bell = bell(settings);
        self.board.notices_stay(settings.ease.hearing.notices_stay);
        self.rest_what_is_looked_at(desk);
    }

    fn view(&self) -> Element<Message> {
        let lies = match self.corner {
            Corner::TopLeft | Corner::BottomLeft => Lies::Start,
            Corner::Top | Corner::Bottom => Lies::Middle,
            Corner::TopRight | Corner::BottomRight => Lies::End,
        };
        let looked = Looked {
            at_most: self.at_most,
            newest_is_first: matches!(
                self.corner,
                Corner::TopLeft | Corner::Top | Corner::TopRight
            ),
            opened: self.opened.as_deref(),
            unfolded: &self.unfolded,
            draft: self.draft.as_ref(),
            bell: self.bell,
        };

        Element::Pile(Pile {
            lies,
            grows_from: if looked.newest_is_first {
                GrowsFrom::Above
            } else {
                GrowsFrom::Below
            },
            all: cards::elements(&self.board.shown(Sort::Notices), &looked),
        })
    }

    fn keys_left(&mut self, desk: &mut Desk<Message>) {
        if let Some(draft) = &mut self.draft
            && draft.is_typed_into
        {
            draft.is_typed_into = false;
            desk.takes_the_keys(false);
            self.rest_what_is_looked_at(desk);
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Changed => {}
            Message::Dismiss(id) => self.board.close(&[id], Why::Dismissed),
            Message::Clear(ids) => self.board.close(&ids, Why::Dismissed),
            Message::Choose(id, action) => self.board.choose(id, &action),
            Message::Rests(rested, true) => self.rested = Some(rested),

            Message::Rests(rested, false) => {
                self.rested.take_if(|known| *known == rested);
            }

            Message::Open(program) => self.opened = Some(program),
            Message::Fold => self.opened = None,

            Message::Unfold(id) => {
                if !self.unfolded.remove(&id) {
                    self.unfolded.insert(id);
                }
            }

            Message::Begin(id) => {
                let text = self
                    .draft
                    .take()
                    .filter(|draft| draft.id == id)
                    .map_or_else(String::new, |draft| draft.text);

                self.draft = Some(Draft {
                    id,
                    text,
                    is_typed_into: true,
                });
                desk.takes_the_keys(true);
            }

            Message::Write(id, text) => {
                self.draft = Some(Draft {
                    id,
                    text,
                    is_typed_into: true,
                });
            }

            Message::Send(id) => {
                let written = self
                    .draft
                    .take_if(|draft| draft.id == id && !draft.text.trim().is_empty());

                if let Some(draft) = written {
                    self.board.reply(id, draft.text.trim());
                    desk.takes_the_keys(false);
                }
            }

            Message::Lifted(id, Lifting::Off) => self.lifted = Some(id),

            Message::Lifted(id, how) => {
                self.lifted = None;

                if how == Lifting::Taken {
                    self.board.put_away(id);
                }
            }

            Message::Copy(said) => desk.copy(said),
            Message::Silence(program) => self.silence(&program),
            Message::ShowTheSettings => show_the_settings(),
        }

        self.rest_what_is_looked_at(desk);

        if self.board.shown(Sort::Notices).is_empty() {
            desk.close();
        }
    }
}

fn at_most(settings: &Settings) -> usize {
    settings.notifications.at_most.clamp(1, 20) as usize
}

fn bell(settings: &Settings) -> Option<Edge> {
    settings
        .panel
        .items()
        .iter()
        .any(|part| matches!(part, Part::Signs | Part::Time))
        .then_some(settings.panel.edge)
}

fn see_to_who_is_here(board: &Arc<Board>) -> Option<Idle> {
    const AWAY_AFTER: Duration = Duration::from_secs(30);

    let away = Arc::clone(board);

    let idle = Idle::watched(move |is_away| {
        away.person_is_away(is_away);
        true
    })
    .inspect_err(|error| eprintln!("vde-notifications: who is away is not seen: {error}"))
    .ok()?;

    idle.after(Some(AWAY_AFTER));
    Some(idle)
}

fn see_what_the_screen_shows(board: &Arc<Board>) {
    let board = Arc::clone(board);

    match OpenWindows::watched() {
        Ok(windows) => windows.tell(move |open| {
            board.screen_is_locked(open.is_locked);
            board.screen_shows(open.films > 0, open.is_filled());
            true
        }),

        Err(error) => {
            eprintln!("vde-notifications: whether the screen is shared is not seen: {error}");
        }
    }
}

fn see_to_quiet_hours(board: &Arc<Board>) {
    let board = Arc::clone(board);

    thread::spawn(move || {
        let Ok(timer) = timerfd_create(
            TimerfdClockId::Realtime,
            TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
        ) else {
            return;
        };
        let mut zones = ZoneWatch::new().ok();
        let mut settings_watch = Watch::new().ok();
        let mut hours = Settings::load()
            .unwrap_or_default()
            .notifications
            .quiet_hours;

        arm_quiet_timer(
            &timer,
            quiet_hours_change_after(&hours, &ZonedDateTime::now()),
        );

        loop {
            let mut fds = vec![PollFd::new(&timer, PollFlags::IN)];

            let zone_slot = zones.as_ref().map(|watch| {
                let slot = fds.len();

                fds.push(PollFd::new(watch, PollFlags::IN));
                slot
            });
            let settings_slot = settings_watch.as_ref().map(|watch| {
                let slot = fds.len();

                fds.push(PollFd::new(watch, PollFlags::IN));
                slot
            });

            if poll(&mut fds, None).is_err() {
                continue;
            }

            let timer_fired = fds[0].revents().intersects(PollFlags::IN | PollFlags::ERR);
            let zone_fired =
                zone_slot.is_some_and(|slot| fds[slot].revents().contains(PollFlags::IN));
            let settings_fired =
                settings_slot.is_some_and(|slot| fds[slot].revents().contains(PollFlags::IN));

            drop(fds);

            if timer_fired {
                let _ = rustix::io::read(&timer, &mut [0; 8]).or_else(|errno| {
                    if matches!(errno, Errno::CANCELED | Errno::AGAIN) {
                        Ok(0)
                    } else {
                        Err(errno)
                    }
                });
            }

            if zone_fired && let Some(zones) = &mut zones {
                let _ = zones.is_another_now();
            }

            if settings_fired
                && let Some(watch) = &mut settings_watch
                && watch.look().unwrap_or(false)
            {
                let latest = Settings::load()
                    .unwrap_or_default()
                    .notifications
                    .quiet_hours;

                board.quiet_hours_changed(&hours, &latest);
                hours = latest;
            }

            let now = ZonedDateTime::now();

            board.clear_expired_quiet(now.timestamp());
            arm_quiet_timer(&timer, quiet_hours_change_after(&hours, &now));
        }
    });
}

fn arm_quiet_timer(timer: &OwnedFd, at: Option<Timestamp>) {
    const NEVER: Timespec = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };

    let rings = Itimerspec {
        it_interval: NEVER,
        it_value: at.map_or(NEVER, |at| Timespec {
            tv_sec: at.as_second(),
            tv_nsec: 0,
        }),
    };
    let _ = timerfd_settime(
        timer.as_fd(),
        TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET,
        &rings,
    );
}

fn show_the_levels(board: &Arc<Board>) {
    let board = Arc::clone(board);

    thread::spawn(move || {
        if let Err(error) = levels::shown(&board) {
            eprintln!("vde-notifications: volume and brightness are not shown: {error}");
        }
    });
}

fn show_the_settings() {
    thread::spawn(|| {
        let Some(mut settings) = vde_programs::own("vde-settings") else {
            return;
        };

        settings.command = format!("{} --page \"Notifications\"", settings.command);

        let started = vde_programs::start(&settings, &vde_toolkit::said_to_a_new_program());

        if let Err(error) = started {
            eprintln!("vde-notifications: the settings could not be opened: {error}");
        }
    });
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    if let Some(read) = vde_apart::serves(&[&chime::SOUNDS]) {
        return read;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-notifications", done())
}

fn done() -> Result<()> {
    let ready = Ready::new()?;
    let (says, said) = channel();
    let board = Arc::new(Board::new(says));

    board.notices_stay(ready.settings().ease.hearing.notices_stay);

    let wait_until_lost = ready.wait_until_lost();
    let watched = Arc::clone(&board);

    thread::spawn(move || {
        wait_until_lost();
        watched.is_lost();
    });
    service::offered(&board, said)?;

    let _idle = see_to_who_is_here(&board);

    see_to_quiet_hours(&board);
    see_what_the_screen_shows(&board);
    show_the_levels(&board);

    loop {
        board.wait_for(Sort::Notices)?;
        ready.run(Notifications::new(Arc::clone(&board), &ready.settings()))?;
    }
}

#[cfg(test)]
mod pictures;
#[cfg(test)]
mod tests;
mod words;
