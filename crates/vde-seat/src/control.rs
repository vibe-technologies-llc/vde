use std::{
    future::poll_fn,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread,
};

use futures_core::Stream;
use rustix::{
    event::{EventfdFlags, eventfd},
    fs::{major, minor, stat},
};
use zbus::{Connection, Message, block_on, proxy::SignalStream};

use crate::{
    error::{Error, Op, Result},
    logind::{ManagerProxy, SeatProxy, SessionProxy},
    seat::Seat,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct DeviceId {
    major: u32,
    minor: u32,
}

impl DeviceId {
    pub fn of(path: &Path) -> Result<Self> {
        let device = stat(path).map_err(|errno| Error::NoDevice {
            path: path.to_path_buf(),
            source: errno.into(),
        })?;

        Ok(Self {
            major: major(device.st_rdev),
            minor: minor(device.st_rdev),
        })
    }
}

#[derive(Debug)]
pub struct Taken {
    pub id: DeviceId,
    pub fd: OwnedFd,
    pub is_active: bool,
}

#[derive(Debug)]
pub enum Event {
    GivenUp { device: DeviceId },
    NotGivenBack { device: DeviceId, error: Error },
    Gone { device: DeviceId },
    Back { device: DeviceId, fd: OwnedFd },
}

#[derive(Debug)]
enum Told {
    Asked { device: DeviceId },
    Already(Event),
}

pub struct Control {
    session: SessionProxy<'static>,
    seat: SeatProxy<'static>,
    told: Receiver<Told>,
    bell: Arc<OwnedFd>,
}

impl AsFd for Control {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.bell.as_fd()
    }
}

impl Control {
    pub(crate) fn of(seat: &Seat) -> Result<Self> {
        let bus = block_on(Connection::system()).map_err(Op::Connecting.failed())?;

        Self::over(&bus, seat)
    }

    fn over(bus: &Connection, seat: &Seat) -> Result<Self> {
        let (session, seat, signals) = block_on(async {
            let manager = ManagerProxy::new(bus).await?;
            let session = manager.get_session(&seat.session).await?;
            let seat = manager.get_seat(&seat.name).await?;

            let session = SessionProxy::builder(bus).path(session).build().await?;
            let seat = SeatProxy::builder(bus).path(seat).build().await?;
            let signals = session.inner().receive_all_signals().await?;

            zbus::Result::Ok((session, seat, signals))
        })
        .map_err(Op::FindingTheSession.failed())?;

        let (sender, told) = channel();
        let bell = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
            .map(Arc::new)
            .map_err(|errno| Error::Listening {
                source: errno.into(),
            })?;
        let rung = Arc::clone(&bell);

        thread::Builder::new()
            .name("logind".to_owned())
            .spawn(move || listen(signals, sender, &rung))
            .map_err(|source| Error::Listening { source })?;

        block_on(session.take_control(false)).map_err(Op::TakingControl.failed())?;

        Ok(Self {
            session,
            seat,
            told,
            bell,
        })
    }

    pub fn take(&self, path: &Path) -> Result<Taken> {
        let id = DeviceId::of(path)?;

        let (fd, is_inactive) =
            block_on(self.session.take_device(id.major, id.minor)).map_err(|source| {
                Error::NotGiven {
                    path: path.to_path_buf(),
                    source: Box::new(source),
                }
            })?;

        Ok(Taken {
            id,
            fd: fd.into(),
            is_active: !is_inactive,
        })
    }

    pub fn let_go(&self, device: DeviceId) -> Result<()> {
        block_on(self.session.release_device(device.major, device.minor))
            .map_err(Op::LettingADeviceGo.failed())
    }

    pub fn switch_to(&self, console: u32) -> Result<()> {
        block_on(self.seat.switch_to(console)).map_err(Op::SwitchingTheConsole.failed())
    }

    pub fn events(&self) -> Result<Vec<Event>> {
        let _ = rustix::io::read(&*self.bell, &mut [0; 8]);
        let mut events = Vec::new();

        loop {
            match self.told.try_recv() {
                Ok(Told::Already(event)) => events.push(event),

                Ok(Told::Asked { device }) => {
                    let given_back = block_on(
                        self.session
                            .pause_device_complete(device.major, device.minor),
                    )
                    .map_err(Op::GivingUpADevice.failed());

                    events.extend(
                        given_back
                            .err()
                            .map(|error| Event::NotGivenBack { device, error }),
                    );
                    events.push(Event::GivenUp { device });
                }

                Err(TryRecvError::Empty) => return Ok(events),
                Err(TryRecvError::Disconnected) => return Err(Error::Gone),
            }
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let bus = self.session.inner().connection().clone();

        let _ = block_on(async {
            self.session.release_control().await?;
            bus.close().await
        });
    }
}

fn ring(bell: &OwnedFd) {
    let _ = rustix::io::write(bell, &1_u64.to_ne_bytes());
}

fn listen(mut signals: SignalStream<'static>, told: Sender<Told>, bell: &OwnedFd) {
    block_on(async {
        while let Some(signal) = poll_fn(|context| Pin::new(&mut signals).poll_next(context)).await
        {
            let Some(news) = news_in(&signal) else {
                continue;
            };

            if told.send(news).is_err() {
                return;
            }

            ring(bell);
        }
    });

    drop(told);
    ring(bell);
}

fn news_in(signal: &Message) -> Option<Told> {
    let header = signal.header();
    let body = signal.body();

    match header.member()?.as_str() {
        "PauseDevice" => {
            let (major, minor, how): (u32, u32, &str) = body.deserialize().ok()?;

            let device = DeviceId { major, minor };

            Some(match how {
                "pause" => Told::Asked { device },
                "gone" => Told::Already(Event::Gone { device }),
                _ => Told::Already(Event::GivenUp { device }),
            })
        }

        "ResumeDevice" => {
            let (major, minor, fd): (u32, u32, zbus::OwnedFd) = body.deserialize().ok()?;

            Some(Told::Already(Event::Back {
                device: DeviceId { major, minor },
                fd: fd.into(),
            }))
        }

        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        future::poll_fn,
        os::{fd::AsFd, unix::net::UnixStream},
        path::Path,
        pin::Pin,
        sync::mpsc::{Receiver, Sender, channel},
        thread,
        time::Duration,
    };

    use futures_core::Stream;
    use rustix::{
        event::{PollFd, PollFlags, Timespec, poll},
        fs::{major, minor, stat},
    };
    use zbus::{
        Connection, Fd, Guid, Message, MessageStream, ObjectPath, block_on, connection::Builder,
    };

    use super::{Control, Event};
    use crate::{Error, Seat};

    const OWNER: &str = ":1.1";
    const SESSION: &str = "/org/freedesktop/login1/session/_34";
    const SEAT: &str = "/org/freedesktop/login1/seat/seat0";
    const PATIENCE: Duration = Duration::from_secs(10);
    const NODE: &str = "/dev/null";

    struct Logind {
        bus: Connection,
        asked: Receiver<String>,
    }

    impl Logind {
        fn that_refuses(refused: Option<&'static str>) -> (Self, Connection) {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let (sender, asked) = channel();
            let (answering, answers) = channel();

            thread::spawn(move || {
                block_on(async {
                    let mut calls = Builder::unix_stream(theirs)
                        .server(Guid::generate())
                        .p2p()
                        .build_message_stream()
                        .await
                        .unwrap();

                    let bus = Connection::from(&calls);

                    answering.send(bus.clone()).unwrap();
                    answer(&mut calls, &bus, &sender, refused).await;
                });
            });

            let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
            let bus = answers.recv_timeout(PATIENCE).unwrap();

            (Self { bus, asked }, client)
        }

        fn was_asked(&self) -> String {
            self.asked.recv_timeout(PATIENCE).unwrap()
        }

        fn pauses(&self, how: &str) {
            let (major, minor) = numbers();

            let signal = Message::signal(SESSION, "org.freedesktop.login1.Session", "PauseDevice")
                .sender(OWNER)
                .build(&(major, minor, how))
                .unwrap();

            block_on(self.bus.send(&signal)).unwrap();
        }

        fn resumes(&self) {
            let (major, minor) = numbers();
            let node = File::open(NODE).unwrap();

            let signal = Message::signal(SESSION, "org.freedesktop.login1.Session", "ResumeDevice")
                .sender(OWNER)
                .build(&(major, minor, Fd::from(node.as_fd())))
                .unwrap();

            block_on(self.bus.send(&signal)).unwrap();
        }
    }

    async fn answer(
        calls: &mut MessageStream,
        bus: &Connection,
        asked: &Sender<String>,
        refused: Option<&'static str>,
    ) {
        while let Some(Ok(call)) = poll_fn(|context| Pin::new(&mut *calls).poll_next(context)).await
        {
            let header = call.header();
            let Some(member) = header.member().map(ToString::to_string) else {
                continue;
            };

            match member.as_str() {
                member if refused == Some(member) => {
                    bus.reply_error(&header, "org.freedesktop.DBus.Error.AccessDenied", &"taken")
                        .await
                }

                "GetNameOwner" => bus.reply(&header, &OWNER).await,

                "GetSession" => {
                    bus.reply(&header, &ObjectPath::try_from(SESSION).unwrap())
                        .await
                }

                "GetSeat" => {
                    bus.reply(&header, &ObjectPath::try_from(SEAT).unwrap())
                        .await
                }

                "TakeDevice" => {
                    let node = File::open(NODE).unwrap();

                    bus.reply(&header, &(Fd::from(node.as_fd()), false)).await
                }

                _ => bus.reply(&header, &()).await,
            }
            .unwrap();

            if member != "GetNameOwner" {
                let _ = asked.send(member);
            }
        }
    }

    fn numbers() -> (u32, u32) {
        let node = stat(NODE).unwrap().st_rdev;

        (major(node), minor(node))
    }

    fn seat() -> Seat {
        Seat {
            name: "seat0".to_owned(),
            session: "4".to_owned(),
        }
    }

    fn controlled() -> (Logind, Control) {
        controlled_where_is_refused(None)
    }

    fn controlled_where_is_refused(refused: Option<&'static str>) -> (Logind, Control) {
        let (logind, bus) = Logind::that_refuses(refused);
        let control = Control::over(&bus, &seat()).unwrap();

        for wanted in ["GetSession", "GetSeat", "TakeControl"] {
            assert_eq!(logind.was_asked(), wanted);
        }

        (logind, control)
    }

    fn next(control: &Control) -> crate::Result<Vec<Event>> {
        let patience = Timespec::try_from(PATIENCE).unwrap();
        let rung = poll(&mut [PollFd::new(control, PollFlags::IN)], Some(&patience));

        assert_eq!(rung, Ok(1), "the bell never rang");
        control.events()
    }

    #[test]
    fn a_device_is_given_up_when_asked_for_and_taken_back() {
        let (logind, control) = controlled();
        let taken = control.take(Path::new(NODE)).unwrap();

        assert!(taken.is_active);
        assert_eq!(logind.was_asked(), "TakeDevice");

        logind.pauses("pause");

        assert!(matches!(
            next(&control).unwrap()[..],
            [Event::GivenUp { device }] if device == taken.id
        ));
        assert_eq!(logind.was_asked(), "PauseDeviceComplete");

        logind.resumes();

        assert!(matches!(
            next(&control).unwrap()[..],
            [Event::Back { device, .. }] if device == taken.id
        ));
    }

    #[test]
    fn a_device_that_logind_does_not_take_back_counts_as_given_up_and_ends_nothing() {
        let (logind, control) = controlled_where_is_refused(Some("PauseDeviceComplete"));

        logind.pauses("pause");

        assert!(matches!(
            next(&control).unwrap()[..],
            [
                Event::NotGivenBack {
                    device: refused,
                    error: Error::Logind {
                        op: crate::Op::GivingUpADevice,
                        ..
                    },
                },
                Event::GivenUp { device },
            ] if refused == device
        ));

        logind.resumes();

        assert!(matches!(next(&control).unwrap()[..], [Event::Back { .. }]));
    }

    #[test]
    fn a_device_already_taken_away_is_not_answered_for() {
        let (logind, control) = controlled();

        logind.pauses("force");

        assert!(matches!(
            next(&control).unwrap()[..],
            [Event::GivenUp { .. }]
        ));

        logind.pauses("gone");

        assert!(matches!(next(&control).unwrap()[..], [Event::Gone { .. }]));

        control.switch_to(3).unwrap();

        assert_eq!(logind.was_asked(), "SwitchTo");
    }

    #[test]
    fn control_is_given_back_at_the_end() {
        let (logind, control) = controlled();

        drop(control);

        assert_eq!(logind.was_asked(), "ReleaseControl");
    }

    #[test]
    fn a_session_another_controls_is_refused() {
        let (_logind, bus) = Logind::that_refuses(Some("TakeControl"));

        assert!(matches!(
            Control::over(&bus, &seat()),
            Err(Error::Logind {
                op: crate::Op::TakingControl,
                ..
            })
        ));
    }

    #[test]
    fn a_logind_that_goes_away_is_noticed() {
        let (logind, control) = controlled();

        block_on(logind.bus.close()).unwrap();

        assert!(matches!(next(&control), Err(Error::Gone)));
    }
}
