use std::time::Duration;

use rustix::process::getpid;
use zbus::{Connection, block_on, connection::Builder, proxy, proxy::CacheProperties};

use crate::error::{Raising, Result};

pub(crate) const NICEST_ASKED: i32 = -11;
const PATIENCE: Duration = Duration::from_secs(5);

#[proxy(
    interface = "org.freedesktop.RealtimeKit1",
    default_service = "org.freedesktop.RealtimeKit1",
    default_path = "/org/freedesktop/RealtimeKit1"
)]
trait RealtimeKit {
    #[zbus(name = "MakeThreadHighPriorityWithPID")]
    fn make_thread_high_priority(&self, process: u64, thread: u64, nice: i32) -> zbus::Result<()>;

    #[zbus(property)]
    fn min_nice_level(&self) -> zbus::Result<i32>;
}

pub fn go_first() -> Result<i32> {
    let_go_first(getpid().as_raw_nonzero().get().unsigned_abs())
}

pub fn let_go_first(process: u32) -> Result<i32> {
    let process = u64::from(process);

    raised_over(&system_bus()?, process, process)
}

pub fn nicest_offered() -> Result<i32> {
    let bus = system_bus()?;

    block_on(async { offered(&realtime_kit(&bus).await?).await })
}

fn system_bus() -> Result<Connection> {
    block_on(Builder::system().method_timeout(PATIENCE).build())
        .map_err(Raising::Connecting.failed())
}

async fn realtime_kit(bus: &Connection) -> Result<RealtimeKitProxy<'static>> {
    RealtimeKitProxy::builder(bus)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .map_err(Raising::Connecting.failed())
}

async fn offered(service: &RealtimeKitProxy<'static>) -> Result<i32> {
    service
        .min_nice_level()
        .await
        .map_err(Raising::AskingHowFar.failed())
}

fn raised_over(bus: &Connection, process: u64, thread: u64) -> Result<i32> {
    block_on(async {
        let service = realtime_kit(bus).await?;
        let nice = offered(&service).await?.max(NICEST_ASKED);

        service
            .make_thread_high_priority(process, thread, nice)
            .await
            .map_err(Raising::Asking.failed())?;
        Ok(nice)
    })
}

#[cfg(test)]
mod tests {
    use std::{
        future::poll_fn,
        os::unix::net::UnixStream,
        pin::Pin,
        sync::mpsc::{Receiver, Sender, channel},
        thread,
        time::Duration,
    };

    use futures_core::Stream;
    use zbus::{Connection, Guid, MessageStream, Variant, block_on, connection::Builder};

    use super::raised_over;
    use crate::{Error, Raising};

    const PATIENCE: Duration = Duration::from_secs(10);
    const SILENCE: Duration = Duration::from_millis(200);

    #[derive(Clone, Copy)]
    enum Service {
        Offering(i32),
        Refusing,
        Absent,
        Silent,
    }

    fn peer(service: Service) -> (Receiver<(u64, u64, i32)>, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (sender, asked) = channel();

        thread::spawn(move || {
            block_on(async {
                let mut calls = Builder::unix_stream(theirs)
                    .server(Guid::generate())
                    .p2p()
                    .build_message_stream()
                    .await
                    .unwrap();

                let bus = Connection::from(&calls);

                answer(&mut calls, &bus, &sender, service).await;
            });
        });

        let patience = if matches!(service, Service::Silent) {
            SILENCE
        } else {
            PATIENCE
        };
        let client = block_on(
            Builder::unix_stream(ours)
                .p2p()
                .method_timeout(patience)
                .build(),
        )
        .unwrap();

        (asked, client)
    }

    async fn answer(
        calls: &mut MessageStream,
        bus: &Connection,
        asked: &Sender<(u64, u64, i32)>,
        service: Service,
    ) {
        while let Some(Ok(call)) = poll_fn(|context| Pin::new(&mut *calls).poll_next(context)).await
        {
            let header = call.header();
            let Some(member) = header.member().map(ToString::to_string) else {
                continue;
            };

            match (service, member.as_str()) {
                (Service::Silent, _) => continue,

                (Service::Absent, _) => {
                    bus.reply_error(
                        &header,
                        "org.freedesktop.DBus.Error.ServiceUnknown",
                        &"none",
                    )
                    .await
                }

                (Service::Offering(nicest), "Get") => {
                    bus.reply(&header, &Variant::from(nicest)).await
                }

                (Service::Refusing, "Get") => bus.reply(&header, &Variant::from(-15)).await,

                (Service::Refusing, _) => {
                    bus.reply_error(&header, "org.freedesktop.DBus.Error.AccessDenied", &"no")
                        .await
                }

                (Service::Offering(_), "MakeThreadHighPriorityWithPID") => {
                    let _ = asked.send(call.body().deserialize().unwrap());

                    bus.reply(&header, &()).await
                }

                (Service::Offering(_), _) => {
                    bus.reply_error(&header, "org.freedesktop.DBus.Error.UnknownMethod", &"what")
                        .await
                }
            }
            .unwrap();
        }
    }

    #[test]
    fn the_thread_is_asked_for_by_its_numbers_and_no_nicer_than_is_wanted() {
        let (asked, bus) = peer(Service::Offering(-15));

        assert_eq!(raised_over(&bus, 41, 42).unwrap(), -11);
        assert_eq!(asked.recv_timeout(PATIENCE), Ok((41, 42, -11)));
    }

    #[test]
    fn a_service_that_offers_less_is_asked_for_what_it_offers() {
        let (asked, bus) = peer(Service::Offering(-5));

        assert_eq!(raised_over(&bus, 7, 7).unwrap(), -5);
        assert_eq!(asked.recv_timeout(PATIENCE), Ok((7, 7, -5)));
    }

    #[test]
    fn a_refusal_is_told() {
        let (_asked, bus) = peer(Service::Refusing);

        assert!(matches!(
            raised_over(&bus, 1, 1),
            Err(Error::RealtimeKit {
                step: Raising::Asking,
                ..
            })
        ));
    }

    #[test]
    fn a_missing_or_silent_service_is_told() {
        for service in [Service::Absent, Service::Silent] {
            let (_asked, bus) = peer(service);

            assert!(matches!(
                raised_over(&bus, 1, 1),
                Err(Error::RealtimeKit {
                    step: Raising::AskingHowFar,
                    ..
                })
            ));
        }
    }
}
