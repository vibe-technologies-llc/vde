use std::{
    collections::VecDeque,
    io::{self, IoSlice, Read},
    mem::{self, MaybeUninit},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::Arc,
    thread,
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{Errno, pread, write},
    net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg},
    pipe::{PipeFlags, pipe_with},
};
use vde_core::{Rect, Size};
use vde_wayland::{FromTheDesktop, RemoteInput, RemoteScreen, ScreenRegion};

use crate::eis::{Broken, Keymap, Server};

const MOST_WAITING: usize = 256;
const AT_ONCE: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Meant {
    Input(RemoteInput),
    PointOnScreen {
        screen: String,
        x: f64,
        y: f64,
    },
    TouchOnScreen {
        screen: String,
        finger: u32,
        is_new: bool,
        x: f64,
        y: f64,
    },
    PointInRegion {
        region: Arc<Reached>,
        x: f64,
        y: f64,
    },
    TouchInRegion {
        region: Arc<Reached>,
        finger: u32,
        is_new: bool,
        x: f64,
        y: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub of: ScreenRegion,
    pub told: Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    LetGoOf,
    SpokeItsLast,
    EndedByTheDesktop,
}

#[derive(Debug, thiserror::Error)]
pub enum Stopped {
    #[error("the desktop cannot be reached")]
    Unreached(#[from] vde_wayland::Error),
    #[error("what it says over ei is not understood")]
    Broken(#[from] Broken),
    #[error("what it does cannot be waited for")]
    NotWaited(#[source] Errno),
    #[error("what it says cannot be read")]
    NotRead(#[source] io::Error),
    #[error("it cannot be told")]
    NotTold(#[source] Errno),
    #[error("nothing could be made to relay it")]
    NotBegun(#[source] io::Error),
}

#[derive(Debug, Default)]
pub struct Desk {
    pub screens: Vec<RemoteScreen>,
    keymap: Option<(OwnedFd, u32)>,
}

#[derive(Debug, Default)]
struct Inbox {
    waiting: VecDeque<Meant>,
    speaks: Option<Spoken>,
    is_let_go_of: bool,
}

#[derive(Debug)]
struct Spoken {
    over: UnixStream,
    devices: u32,
    only: Option<Arc<Reached>>,
}

#[derive(Debug)]
pub struct Relay {
    inbox: Arc<Mutex<Inbox>>,
    wakes: OwnedFd,
}

pub struct Speaker {
    pub stream: UnixStream,
    pub server: Server,
    heard: VecDeque<Meant>,
    only: Option<Arc<Reached>>,
}

struct Worker {
    remote: vde_wayland::Remote,
    inbox: Arc<Mutex<Inbox>>,
    woken: OwnedFd,
    desk: Desk,
    speaker: Option<Speaker>,
    is_awaited: bool,
}

impl Reached {
    pub fn on(of: ScreenRegion, screens: &[RemoteScreen]) -> Option<Self> {
        let scale = screens
            .iter()
            .find(|screen| screen.name == of.screen)?
            .scale
            .max(f64::EPSILON);
        let length = |pixels: i32| ((f64::from(pixels) / scale).round() as i32).max(1);

        let told = Size {
            width: length(of.part.size.width),
            height: length(of.part.size.height),
        };

        Some(Self { of, told })
    }

    fn place(&self, screens: &[RemoteScreen], (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let ScreenRegion { screen, of, part } = &self.of;
        let screen = screens.iter().find(|known| known.name == *screen)?;
        let scale = screen.scale.max(f64::EPSILON);

        let is_as_large = |length: i32, pixels: i32| {
            (f64::from(length) * scale - f64::from(pixels)).abs() <= scale + 1.0
        };
        let along = |at: f64, told: i32, origin: i32, from: i32, length: i32| {
            let pixel = at / f64::from(told) * f64::from(length);
            let last = f64::from((length - 1).max(0));

            f64::from(origin) + (f64::from(from) + pixel.clamp(0.0, last)) / scale
        };
        let Rect { origin, size } = screen.area;

        (is_as_large(size.width, of.width) && is_as_large(size.height, of.height)).then(|| {
            (
                along(x, self.told.width, origin.x, part.origin.x, part.size.width),
                along(
                    y,
                    self.told.height,
                    origin.y,
                    part.origin.y,
                    part.size.height,
                ),
            )
        })
    }

    fn meant_by(self: &Arc<Self>, input: RemoteInput) -> Meant {
        let region = Arc::clone(self);

        match input {
            RemoteInput::Point { x, y } => Meant::PointInRegion { region, x, y },

            RemoteInput::Touch {
                finger,
                is_new,
                x,
                y,
            } => Meant::TouchInRegion {
                region,
                finger,
                is_new,
                x,
                y,
            },

            other => Meant::Input(other),
        }
    }
}

impl Meant {
    fn slides(&self) -> Option<u32> {
        match self {
            Self::TouchOnScreen {
                finger,
                is_new: false,
                ..
            }
            | Self::TouchInRegion {
                finger,
                is_new: false,
                ..
            }
            | Self::Input(
                RemoteInput::Touch {
                    finger,
                    is_new: false,
                    ..
                }
                | RemoteInput::TouchAtWindow {
                    finger,
                    is_new: false,
                    ..
                },
            ) => Some(*finger),
            _ => None,
        }
    }

    fn is_a_place(&self) -> bool {
        matches!(
            self,
            Self::PointOnScreen { .. }
                | Self::PointInRegion { .. }
                | Self::Input(RemoteInput::Point { .. } | RemoteInput::PointAtWindow { .. })
        )
    }
}

impl Desk {
    pub fn heard(news: Vec<FromTheDesktop>) -> Option<Self> {
        let mut desk = None;

        for news in news {
            match news {
                FromTheDesktop::Desk { screens, keymap } => {
                    desk = Some(Self { screens, keymap });
                }

                FromTheDesktop::Ended => return None,
                FromTheDesktop::CaughtUp => {}
            }
        }

        desk
    }

    fn keymap(&self) -> Option<Keymap> {
        keymap_of(self.keymap.as_ref())
    }

    fn told_to_one_who_reaches(&self, only: Option<&Reached>) -> Vec<RemoteScreen> {
        const NAMED: &str = "region";

        let Some(only) = only else {
            return self.screens.clone();
        };

        self.screens
            .iter()
            .filter(|screen| screen.name == only.of.screen)
            .map(|screen| RemoteScreen {
                name: NAMED.to_owned(),
                area: Rect {
                    size: only.told,
                    ..Rect::default()
                },
                scale: screen.scale,
            })
            .collect()
    }

    fn resolves(&self, meant: Meant) -> Option<RemoteInput> {
        let origin_of = |screen: &str| {
            let area = self.screens.iter().find(|known| known.name == screen)?.area;

            Some((f64::from(area.origin.x), f64::from(area.origin.y)))
        };

        match meant {
            Meant::Input(input) => Some(input),

            Meant::PointOnScreen { screen, x, y } => {
                let (left, top) = origin_of(&screen)?;

                Some(RemoteInput::Point {
                    x: left + x,
                    y: top + y,
                })
            }

            Meant::TouchOnScreen {
                screen,
                finger,
                is_new,
                x,
                y,
            } => {
                let (left, top) = origin_of(&screen)?;

                Some(RemoteInput::Touch {
                    finger,
                    is_new,
                    x: left + x,
                    y: top + y,
                })
            }

            Meant::PointInRegion { region, x, y } => {
                let (x, y) = region.place(&self.screens, (x, y))?;

                Some(RemoteInput::Point { x, y })
            }

            Meant::TouchInRegion {
                region,
                finger,
                is_new,
                x,
                y,
            } => {
                let (x, y) = region.place(&self.screens, (x, y))?;

                Some(RemoteInput::Touch {
                    finger,
                    is_new,
                    x,
                    y,
                })
            }
        }
    }
}

impl Inbox {
    fn overtakes_a_slide(&mut self, meant: &Meant) -> bool {
        let Some(finger) = meant.slides() else {
            return false;
        };

        let of_the_fingers = self.waiting.iter_mut().rev().take_while(|waiting| {
            waiting.slides().is_some() || **waiting == Meant::Input(RemoteInput::TouchesTold)
        });

        for waiting in of_the_fingers {
            if waiting.slides() == Some(finger) {
                waiting.clone_from(meant);
                return true;
            }
        }

        false
    }

    fn takes(&mut self, meant: Meant) {
        use RemoteInput::{LetGo, MoveBy, Scroll, TouchesTold};

        if self.overtakes_a_slide(&meant) {
            return;
        }

        if meant == Meant::Input(TouchesTold)
            && self.waiting.back() == Some(&Meant::Input(TouchesTold))
        {
            return;
        }

        let has_room = self.waiting.len() < MOST_WAITING;

        match (self.waiting.back_mut(), meant) {
            (
                Some(Meant::Input(MoveBy { dx, dy })),
                Meant::Input(MoveBy {
                    dx: further,
                    dy: lower,
                }),
            )
            | (
                Some(Meant::Input(Scroll { dx, dy })),
                Meant::Input(Scroll {
                    dx: further,
                    dy: lower,
                }),
            ) => {
                *dx += further;
                *dy += lower;
            }

            (Some(last), meant) if last.is_a_place() && meant.is_a_place() => *last = meant,
            (_, meant) if has_room => self.waiting.push_back(meant),
            (Some(Meant::Input(LetGo)), _) => {}
            _ => self.waiting.push_back(Meant::Input(LetGo)),
        }
    }
}

impl Relay {
    pub fn begins(
        remote: vde_wayland::Remote,
        desk: Desk,
        ends: impl FnOnce(Result<Ending, Stopped>) + Send + 'static,
    ) -> Result<Self, Stopped> {
        let (woken, wakes) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)
            .map_err(|source| Stopped::NotBegun(source.into()))?;
        let inbox = Arc::<Mutex<Inbox>>::default();

        let worker = Worker {
            remote,
            inbox: Arc::clone(&inbox),
            woken,
            desk,
            speaker: None,
            is_awaited: false,
        };

        thread::Builder::new()
            .name("remote".to_owned())
            .spawn(move || ends(worker.runs()))
            .map_err(Stopped::NotBegun)?;

        Ok(Self { inbox, wakes })
    }

    pub fn asks(&self, meant: Meant) {
        self.inbox.lock().takes(meant);
        self.wakes();
    }

    pub fn speaks_ei(&self, over: UnixStream, devices: u32, only: Option<Arc<Reached>>) {
        self.inbox.lock().speaks = Some(Spoken {
            over,
            devices,
            only,
        });
        self.wakes();
    }

    fn wakes(&self) {
        let _ = write(&self.wakes, &[0]);
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.inbox.lock().is_let_go_of = true;
        self.wakes();
    }
}

impl Speaker {
    fn over(spoken: Spoken, desk: &Desk) -> Result<Self, Stopped> {
        let Spoken {
            over,
            devices,
            only,
        } = spoken;
        let screens = desk.told_to_one_who_reaches(only.as_deref());

        let server = Server::granted(devices, screens, desk.keymap());

        Ok(Self {
            only,
            ..Self::with(over, server)?
        })
    }

    pub fn with(stream: UnixStream, server: Server) -> Result<Self, Stopped> {
        stream.set_nonblocking(true).map_err(Stopped::NotBegun)?;

        Ok(Self {
            stream,
            server,
            heard: VecDeque::new(),
            only: None,
        })
    }

    pub fn says(&mut self) -> Result<(), Stopped> {
        while let Some(mut said) = self.server.next_to_say() {
            let file = said.file.as_ref().map(AsFd::as_fd);
            let files = file.as_slice();
            let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];

            let mut beside = SendAncillaryBuffer::new(&mut room);

            if !files.is_empty() {
                beside.push(SendAncillaryMessage::ScmRights(files));
            }

            let sent = sendmsg(
                &self.stream,
                &[IoSlice::new(&said.bytes)],
                &mut beside,
                SendFlags::NOSIGNAL,
            );

            match sent {
                Ok(sent) if sent == said.bytes.len() => {}

                Ok(sent) => {
                    said.bytes.drain(..sent);

                    if sent > 0 {
                        said.file = None;
                    }

                    self.server.puts_back(said);
                    return Ok(());
                }

                Err(Errno::AGAIN) => {
                    self.server.puts_back(said);
                    return Ok(());
                }

                Err(Errno::PIPE | Errno::CONNRESET) => while self.server.next_to_say().is_some() {},

                Err(source) => return Err(Stopped::NotTold(source)),
            }
        }

        Ok(())
    }

    pub fn hears_nothing_of_use(&mut self) -> Result<bool, Stopped> {
        let is_there = self.hears()?;

        self.heard.clear();
        Ok(is_there)
    }

    fn hears(&mut self) -> Result<bool, Stopped> {
        let mut bytes = [0; 4096];

        match (&self.stream).read(&mut bytes) {
            Ok(0) => Ok(false),

            Ok(length) => {
                let mut meant = Vec::new();

                let heard = self.server.hears(&bytes[..length], &mut meant);

                let only = self.only.as_ref();

                self.heard.extend(meant.into_iter().map(|input| match only {
                    Some(only) => only.meant_by(input),
                    None => Meant::Input(input),
                }));
                heard?;
                Ok(true)
            }

            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Ok(false),
            Err(error) => Err(Stopped::NotRead(error)),
        }
    }
}

impl Worker {
    fn runs(mut self) -> Result<Ending, Stopped> {
        let ran = self.relays();

        if let Some(speaker) = &mut self.speaker {
            speaker.server.says_goodbye();

            let _ = speaker.says();
        }

        ran
    }

    fn relays(&mut self) -> Result<Ending, Stopped> {
        loop {
            if self.hears_the_desktop()? {
                return Ok(Ending::EndedByTheDesktop);
            }

            let speaks = {
                let mut inbox = self.inbox.lock();

                if inbox.is_let_go_of {
                    return Ok(Ending::LetGoOf);
                }

                inbox.speaks.take()
            };

            if let Some(spoken) = speaks {
                self.speaker = Some(Speaker::over(spoken, &self.desk)?);
            }

            if !self.is_awaited {
                self.passes_on_what_waits()?;
            }

            self.remote.flush()?;

            if let Some(speaker) = &mut self.speaker {
                speaker.says()?;
            }

            if !self.waits()? {
                return Ok(Ending::SpokeItsLast);
            }
        }
    }

    fn hears_the_desktop(&mut self) -> Result<bool, Stopped> {
        for news in self.remote.hears()? {
            match news {
                FromTheDesktop::Desk { screens, keymap } => {
                    self.desk = Desk { screens, keymap };

                    if let Some(speaker) = &mut self.speaker {
                        let told = self.desk.told_to_one_who_reaches(speaker.only.as_deref());

                        speaker
                            .server
                            .is_told_of_the_desk(told, self.desk.keymap())?;
                    }
                }

                FromTheDesktop::CaughtUp => self.is_awaited = false,
                FromTheDesktop::Ended => return Ok(true),
            }
        }

        Ok(false)
    }

    fn passes_on_what_waits(&mut self) -> Result<(), Stopped> {
        while !self.is_awaited {
            let waiting = self.next_batch();

            if waiting.is_empty() {
                break;
            }

            let asked: Vec<RemoteInput> = waiting
                .into_iter()
                .filter_map(|meant| self.desk.resolves(meant))
                .collect();

            if !asked.is_empty() {
                self.remote.asks(&asked)?;
                self.is_awaited = true;
            }
        }

        Ok(())
    }

    fn next_batch(&mut self) -> VecDeque<Meant> {
        let waiting = match &mut self.speaker {
            Some(speaker) => &mut speaker.heard,
            None => &mut self.inbox.lock().waiting,
        };
        let later = waiting.split_off(waiting.len().min(AT_ONCE));

        mem::replace(waiting, later)
    }

    fn waits(&mut self) -> Result<bool, Stopped> {
        let (is_heard, is_told) = match &self.speaker {
            Some(speaker) => (
                !self.is_awaited && speaker.heard.is_empty(),
                speaker.server.has_to_say(),
            ),

            None => (false, false),
        };
        let mut wanted = PollFlags::empty();

        wanted.set(PollFlags::IN, is_heard);
        wanted.set(PollFlags::OUT, is_told);

        let mut polled = vec![
            PollFd::new(&self.woken, PollFlags::IN),
            PollFd::from_borrowed_fd(self.remote.as_fd(), PollFlags::IN),
        ];

        if let Some(speaker) = self.speaker.as_ref().filter(|_| !wanted.is_empty()) {
            polled.push(PollFd::new(&speaker.stream, wanted));
        }

        match poll(&mut polled, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(source) => return Err(Stopped::NotWaited(source)),
        }

        let is_woken = !polled[0].revents().is_empty();
        let has_said = polled.get(2).is_some_and(|speaker| {
            speaker
                .revents()
                .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
        });

        drop(polled);

        if is_woken {
            let mut wakes = [0; 64];

            let _ = rustix::io::read(&self.woken, &mut wakes);
        }

        match &mut self.speaker {
            Some(speaker) if is_heard && has_said => speaker.hears(),
            _ => Ok(true),
        }
    }
}

pub fn keymap_of(told: Option<&(OwnedFd, u32)>) -> Option<Keymap> {
    const LARGEST: u32 = 1 << 20;

    let (file, size) = told.filter(|(_, size)| *size <= LARGEST)?;
    let mut text = vec![0; *size as usize];
    let mut read = 0;

    while read < text.len() {
        match pread(file, &mut text[read..], read as u64) {
            Ok(0) | Err(_) => {
                eprintln!("vde-portal: the keyboard layout cannot be read");
                return None;
            }

            Ok(more) => read += more,
        }
    }

    Some(Keymap {
        file: file.try_clone().ok()?,
        text,
    })
}

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, os::unix::net::UnixStream, sync::Arc};

    use vde_core::{Rect, Size};
    use vde_wayland::{RemoteInput, RemoteScreen, ScreenRegion};

    use super::{Desk, Inbox, MOST_WAITING, Meant, Reached, Speaker, Spoken};

    fn moved(dx: f64, dy: f64) -> Meant {
        Meant::Input(RemoteInput::MoveBy { dx, dy })
    }

    fn key(is_pressed: bool) -> Meant {
        Meant::Input(RemoteInput::Key {
            code: 30,
            is_pressed,
        })
    }

    fn place(x: f64) -> Meant {
        Meant::Input(RemoteInput::Point { x, y: 0.0 })
    }

    #[test]
    fn what_waits_is_put_together_only_where_nothing_came_between() {
        let mut inbox = Inbox::default();

        for meant in [
            moved(1.0, 2.0),
            moved(3.0, 4.0),
            key(true),
            moved(1.0, 1.0),
            place(1.0),
            place(2.0),
        ] {
            inbox.takes(meant);
        }

        assert_eq!(
            inbox.waiting,
            VecDeque::from([moved(4.0, 6.0), key(true), moved(1.0, 1.0), place(2.0)])
        );
    }

    #[test]
    fn only_where_a_finger_slid_last_waits_while_nothing_else_came_between() {
        let touch = |finger, is_new, x| {
            Meant::Input(RemoteInput::Touch {
                finger,
                is_new,
                x,
                y: 0.0,
            })
        };
        let told = || Meant::Input(RemoteInput::TouchesTold);
        let mut inbox = Inbox::default();

        for meant in [
            touch(0, true, 1.0),
            told(),
            touch(0, false, 2.0),
            told(),
            touch(1, false, 3.0),
            told(),
            touch(0, false, 4.0),
            told(),
            key(true),
            touch(0, false, 5.0),
        ] {
            inbox.takes(meant);
        }

        assert_eq!(
            inbox.waiting,
            VecDeque::from([
                touch(0, true, 1.0),
                told(),
                touch(0, false, 4.0),
                told(),
                touch(1, false, 3.0),
                told(),
                key(true),
                touch(0, false, 5.0),
            ])
        );
    }

    #[test]
    fn a_queue_that_is_full_takes_nothing_more_and_lets_go_of_all() {
        let mut inbox = Inbox::default();

        for turn in 0..MOST_WAITING * 4 {
            inbox.takes(key(turn % 2 == 0));
        }

        assert_eq!(inbox.waiting.len(), MOST_WAITING + 1);
        assert_eq!(
            inbox.waiting.back(),
            Some(&Meant::Input(RemoteInput::LetGo))
        );
    }

    fn desk(scale: f64, size: (i32, i32)) -> Desk {
        Desk {
            screens: vec![
                RemoteScreen {
                    name: "DP-1".to_owned(),
                    area: Rect::new(0, 0, 1000, 800),
                    scale: 1.0,
                },
                RemoteScreen {
                    name: "DP-2".to_owned(),
                    area: Rect::new(1000, 50, size.0, size.1),
                    scale,
                },
            ],
            keymap: None,
        }
    }

    fn region_of_the_second(desk: &Desk) -> Arc<Reached> {
        let of = ScreenRegion {
            screen: "DP-2".to_owned(),
            of: Size {
                width: 2000,
                height: 1600,
            },
            part: Rect::new(200, 400, 1000, 600),
        };

        Arc::new(Reached::on(of, &desk.screens).unwrap())
    }

    #[test]
    fn a_pointer_from_afar_lands_in_the_region_and_never_beside_it() {
        let desk = desk(2.0, (1000, 800));
        let region = region_of_the_second(&desk);

        let lands = |x, y| {
            let meant = region.meant_by(RemoteInput::Point { x, y });

            desk.resolves(meant)
        };
        let at = |x, y| Some(RemoteInput::Point { x, y });

        assert_eq!(
            region.told,
            Size {
                width: 500,
                height: 300
            }
        );
        assert_eq!(lands(0.0, 0.0), at(1100.0, 250.0));
        assert_eq!(lands(250.0, 150.0), at(1350.0, 400.0));
        assert_eq!(lands(-900.0, -5.0), at(1100.0, 250.0));
        assert_eq!(lands(500.0, 9000.0), at(1599.5, 549.5));
    }

    #[test]
    fn a_region_follows_the_scale_of_its_screen_and_nothing_lands_once_that_has_another_size() {
        let before = desk(2.0, (1000, 800));
        let region = region_of_the_second(&before);
        let meant = || region.meant_by(RemoteInput::Point { x: 250.0, y: 150.0 });

        assert_eq!(
            desk(1.0, (2000, 1600)).resolves(meant()),
            Some(RemoteInput::Point {
                x: 1700.0,
                y: 750.0
            })
        );
        assert_eq!(desk(1.0, (1920, 1080)).resolves(meant()), None);
    }

    #[test]
    fn who_reaches_a_region_is_told_of_it_alone_and_not_where_it_lies() {
        let desk = desk(2.0, (1000, 800));
        let region = region_of_the_second(&desk);

        assert_eq!(
            desk.told_to_one_who_reaches(Some(&region)),
            [RemoteScreen {
                name: "region".to_owned(),
                area: Rect::new(0, 0, 500, 300),
                scale: 2.0,
            }]
        );
        assert_eq!(desk.told_to_one_who_reaches(None), desk.screens);
    }

    #[test]
    fn a_program_that_hung_up_before_it_was_answered_is_only_gone() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let spoken = Spoken {
            over: ours,
            devices: 3,
            only: None,
        };
        let mut speaker = Speaker::over(spoken, &Desk::default()).unwrap();

        drop(theirs);

        speaker.says().unwrap();

        assert!(!speaker.server.has_to_say());
        assert!(!speaker.hears().unwrap());
    }
}
