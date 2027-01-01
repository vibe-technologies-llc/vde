use std::{
    mem,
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
    io::{Errno, write},
    pipe::{PipeFlags, pipe_with},
};
use vde_core::Rect;
use vde_wayland::{AskedElsewhere, Elsewhere, FromElsewhere};

use crate::{
    eis::{Broken, Server},
    remote::{Ending, Speaker, Stopped, keymap_of},
};

const MOST_UNREAD: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    Activated {
        activation: u32,
        barrier: u32,
        at: (f64, f64),
    },
    Deactivated {
        activation: u32,
        at: (f64, f64),
    },
    ZonesChanged {
        zone_set: u32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zones {
    pub screens: Vec<Rect>,
    pub zone_set: u32,
}

#[derive(Debug, Default)]
struct Inbox {
    asked: Vec<AskedElsewhere>,
    speaks: Option<(UnixStream, u32)>,
    is_let_go_of: bool,
}

#[derive(Debug)]
pub struct Sent {
    inbox: Arc<Mutex<Inbox>>,
    wakes: OwnedFd,
    zones: Arc<Mutex<Zones>>,
}

struct Worker<T> {
    elsewhere: Elsewhere,
    inbox: Arc<Mutex<Inbox>>,
    woken: OwnedFd,
    zones: Arc<Mutex<Zones>>,
    keymap: Option<(OwnedFd, u32)>,
    speaker: Option<Speaker>,
    taken: Option<u32>,
    tells: T,
}

impl Sent {
    pub fn begins(
        elsewhere: Elsewhere,
        first: Vec<FromElsewhere>,
        tells: impl Fn(Told) + Send + 'static,
        ends: impl FnOnce(Result<Ending, Stopped>) + Send + 'static,
    ) -> Result<Self, Stopped> {
        let (woken, wakes) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)
            .map_err(|source| Stopped::NotBegun(source.into()))?;
        let inbox = Arc::<Mutex<Inbox>>::default();
        let zones = Arc::<Mutex<Zones>>::default();

        let mut worker = Worker {
            elsewhere,
            inbox: Arc::clone(&inbox),
            woken,
            zones: Arc::clone(&zones),
            keymap: None,
            speaker: None,
            taken: None,
            tells,
        };

        for news in first {
            worker.takes(news)?;
        }

        thread::Builder::new()
            .name("elsewhere".to_owned())
            .spawn(move || ends(worker.runs()))
            .map_err(Stopped::NotBegun)?;

        Ok(Self {
            inbox,
            wakes,
            zones,
        })
    }

    pub fn zones(&self) -> Zones {
        self.zones.lock().clone()
    }

    pub fn asks(&self, asked: AskedElsewhere) {
        self.inbox.lock().asked.push(asked);
        self.wakes();
    }

    pub fn speaks_ei(&self, over: UnixStream, devices: u32) {
        self.inbox.lock().speaks = Some((over, devices));
        self.wakes();
    }

    fn wakes(&self) {
        let _ = write(&self.wakes, &[0]);
    }
}

impl Drop for Sent {
    fn drop(&mut self) {
        self.inbox.lock().is_let_go_of = true;
        self.wakes();
    }
}

impl<T: Fn(Told)> Worker<T> {
    fn runs(mut self) -> Result<Ending, Stopped> {
        let ran = self.relays();

        if let Some(speaker) = &mut self.speaker {
            speaker.server.stops_telling();
            speaker.server.says_goodbye();

            let _ = speaker.says();
        }

        ran
    }

    fn relays(&mut self) -> Result<Ending, Stopped> {
        loop {
            for news in self.elsewhere.hears()? {
                self.takes(news)?;
            }

            let (asked, speaks) = {
                let mut inbox = self.inbox.lock();

                if inbox.is_let_go_of {
                    return Ok(Ending::LetGoOf);
                }

                (mem::take(&mut inbox.asked), inbox.speaks.take())
            };

            if let Some((stream, devices)) = speaks {
                let server = Server::telling(devices, keymap_of(self.keymap.as_ref()));

                self.speaker = Some(Speaker::with(stream, server)?);
            }

            for asked in asked {
                self.passes_on(&asked)?;
            }

            self.elsewhere.flush()?;

            if let Some(speaker) = &mut self.speaker {
                speaker.says()?;

                if speaker.server.waits_to_be_said() > MOST_UNREAD {
                    return Err(Broken::NotReading.into());
                }
            }

            if !self.waits()? {
                return Ok(Ending::SpokeItsLast);
            }
        }
    }

    fn takes(&mut self, news: FromElsewhere) -> Result<(), Stopped> {
        match news {
            FromElsewhere::Zones {
                screens,
                keymap,
                zone_set,
            } => {
                let before = mem::replace(&mut *self.zones.lock(), Zones { screens, zone_set });

                self.keymap = keymap;

                if let Some(speaker) = &mut self.speaker {
                    speaker
                        .server
                        .is_told_of_the_desk(Vec::new(), keymap_of(self.keymap.as_ref()))?;
                }

                if before.zone_set != zone_set && before.zone_set != 0 {
                    (self.tells)(Told::ZonesChanged {
                        zone_set: before.zone_set,
                    });
                }
            }

            FromElsewhere::Activated {
                activation,
                barrier,
                at,
            } => {
                self.taken = Some(activation);

                if let Some(speaker) = &mut self.speaker {
                    speaker.server.starts_telling(activation);
                }

                (self.tells)(Told::Activated {
                    activation,
                    barrier,
                    at,
                });
            }

            FromElsewhere::Deactivated { activation, at } => {
                self.stops_telling();
                (self.tells)(Told::Deactivated { activation, at });
            }

            FromElsewhere::Sent(sent) => {
                if let Some(speaker) = &mut self.speaker {
                    speaker.server.tells_of(sent);
                }
            }
        }

        Ok(())
    }

    fn passes_on(&mut self, asked: &AskedElsewhere) -> Result<(), Stopped> {
        let is_brought_back = match *asked {
            AskedElsewhere::Release { activation, .. } => self
                .taken
                .is_some_and(|taken| activation == 0 || activation == taken),
            AskedElsewhere::Disable => true,
            AskedElsewhere::Barriers { .. } | AskedElsewhere::Enable => false,
        };

        if is_brought_back {
            self.stops_telling();
        }

        self.elsewhere.asks(asked)?;
        Ok(())
    }

    fn stops_telling(&mut self) {
        self.taken = None;

        if let Some(speaker) = &mut self.speaker {
            speaker.server.stops_telling();
        }
    }

    fn waits(&mut self) -> Result<bool, Stopped> {
        let wanted = match &self.speaker {
            Some(speaker) if speaker.server.has_to_say() => PollFlags::IN | PollFlags::OUT,
            _ => PollFlags::IN,
        };

        let mut polled = vec![
            PollFd::new(&self.woken, PollFlags::IN),
            PollFd::from_borrowed_fd(self.elsewhere.as_fd(), PollFlags::IN),
        ];

        if let Some(speaker) = &self.speaker {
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
            Some(speaker) if has_said => speaker.hears_nothing_of_use(),
            _ => Ok(true),
        }
    }
}
