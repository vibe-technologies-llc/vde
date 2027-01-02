use std::{num::NonZero, pin::Pin, task::Poll, time::Duration};

use futures_core::Stream;
use zbus::{
    Connection, MatchRule, MessageStream, OwnedObjectPath, block_on, connection::Builder,
    message::Type,
};

use crate::{
    client::Printing,
    error::{About, Error},
    found::{Address, Around, Found, PLAIN, Reached, SECURE, Said, Service, Services, listed},
    ipp::{self, Group, Named, Operation},
    limits,
    listening::{Ear, Listening, Told},
};

const AVAHI: &str = "org.freedesktop.Avahi";
const SERVER: &str = "org.freedesktop.Avahi.Server";
const BROWSER: &str = "org.freedesktop.Avahi.ServiceBrowser";
const CABLES: &str = "usb";
const ANY: i32 = -1;
const IS_LOCAL: u32 = 8;
const KINDS: [&str; 2] = [SECURE, PLAIN];
const MOST_AT_ONCE: Option<NonZero<usize>> = NonZero::new(1024);

type Heard = (i32, i32, String, String, String, u32);
type Resolved = (
    i32,
    i32,
    String,
    String,
    String,
    String,
    i32,
    String,
    u16,
    Vec<Vec<u8>>,
    u32,
);
type Asked = Pin<Box<dyn Future<Output = Option<Said>> + Send>>;

enum Next {
    Signal(zbus::Result<zbus::Message>),
    Resolved(Service, Option<Said>),
    Silence,
}

fn service(heard: Heard) -> Service {
    Service {
        name: heard.2,
        domain: heard.4,
        kind: heard.3,
        wire: heard.0,
        protocol: heard.1,
    }
}

async fn resolved(connection: Connection, service: Service) -> Option<Said> {
    let answer: Resolved = connection
        .call_method(
            Some(AVAHI),
            "/",
            Some(SERVER),
            "ResolveService",
            &(
                service.wire,
                service.protocol,
                &service.name,
                &service.kind,
                &service.domain,
                ANY,
                0_u32,
            ),
        )
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()?;

    Some(Said {
        port: answer.8,
        is_local: answer.10 & IS_LOCAL != 0,
        words: answer.9.into_iter().take(limits::TOLD_BY_ONE).collect(),
    })
}

async fn look_around(
    bus: Option<String>,
    ear: &Ear,
    told: &mut dyn FnMut(Around) -> bool,
) -> zbus::Result<()> {
    let connection = match bus {
        Some(address) => Builder::address(address.as_str()).build().await?,
        None => Connection::system().await?,
    };
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(AVAHI)
        .interface(BROWSER)
        .build()?;

    let mut heard = MessageStream::for_match_rule(rule, &connection, MOST_AT_ONCE).await?;
    let mut services = Services::new();
    let mut asked: Vec<(Service, Asked)> = Vec::new();
    let mut kinds_left = KINDS.len();

    for kind in KINDS {
        let _: OwnedObjectPath = connection
            .call_method(
                Some(AVAHI),
                "/",
                Some(SERVER),
                "ServiceBrowserNew",
                &(ANY, ANY, kind, "", 0_u32),
            )
            .await?
            .body()
            .deserialize()?;
    }

    let mut last = None;

    loop {
        let now = Around {
            printers: listed(&services),
            still_looking: kinds_left > 0 || !asked.is_empty(),
        };

        if last.as_ref() != Some(&now) {
            last = Some(now.clone());

            if !told(now) {
                return Ok(());
            }
        }

        let next = ear
            .until_stopped(|context| {
                if let Poll::Ready(signal) = Pin::new(&mut heard).poll_next(context) {
                    return Poll::Ready(signal.map_or(Next::Silence, Next::Signal));
                }

                for at in 0..asked.len() {
                    if let Poll::Ready(said) = asked[at].1.as_mut().poll(context) {
                        return Poll::Ready(Next::Resolved(asked.swap_remove(at).0, said));
                    }
                }

                Poll::Pending
            })
            .await;

        let message = match next {
            None | Some(Next::Silence) => return Ok(()),
            Some(Next::Signal(signal)) => signal?,

            Some(Next::Resolved(service, said)) => {
                if let Some(said) = said {
                    services.insert(service, said);
                }

                continue;
            }
        };

        match message.header().member().map(|member| member.as_str()) {
            Some("ItemNew") => {
                let service = service(message.body().deserialize()?);

                if services.len() + asked.len() < limits::SERVICES {
                    asked.push((
                        service.clone(),
                        Box::pin(resolved(connection.clone(), service)),
                    ));
                }
            }

            Some("ItemRemove") => {
                let service = service(message.body().deserialize()?);

                asked.retain(|(one, _)| *one != service);
                services.remove(&service);
            }

            Some("AllForNow") => kinds_left = kinds_left.saturating_sub(1),
            Some("Failure") => return Err(zbus::Error::Failure(message.body().deserialize()?)),
            _ => {}
        }
    }
}

impl Printing {
    pub fn look_around(
        &self,
        told: impl FnMut(Told<Around>) -> bool + Send + 'static,
    ) -> Listening {
        let bus = self.place.bus.clone();

        Listening::telling(told, move |ear, told| {
            block_on(look_around(bus, ear, told)).map_err(Error::NotLooked)
        })
    }

    pub fn look_as_cups_does(&self) -> Result<Vec<Found>, Error> {
        self.looked_by_cups(None, limits::LOOKING)
    }

    pub fn look_at_the_cables(&self) -> Result<Vec<Found>, Error> {
        self.looked_by_cups(Some(CABLES), limits::LOOKING_AT_CABLES)
    }

    fn looked_by_cups(&self, by: Option<&str>, time: Duration) -> Result<Vec<Found>, Error> {
        let seconds = i32::try_from(time.as_secs()).unwrap_or(i32::MAX);
        let request = self
            .request(Operation::GetDevices, None)
            .with("timeout", ipp::Said::Integer(seconds));
        let request = match by {
            Some(by) => request.with("include-schemes", ipp::Said::Name(by)),
            None => request,
        };

        let answer = self.ask_with(request, &[], About::Nothing, time + self.place.patience);
        let answer = match answer {
            Err(Error::Refused {
                status: ipp::Status::NOT_FOUND,
                ..
            }) => return Ok(Vec::new()),
            told => told?,
        };

        Ok(answer
            .each(Group::Printer)
            .filter_map(|device| {
                let address = Address::told(device.text("device-uri")?)?;
                let known = |name: &str| {
                    device
                        .text(name)
                        .filter(|words| !words.eq_ignore_ascii_case("unknown"))
                };
                let model = known("device-make-and-model");

                Some(Found {
                    called: known("device-info")
                        .or_else(|| model.clone())
                        .unwrap_or_else(|| address.to_string()),
                    model,
                    place: known("device-location"),
                    reached: match device.text("device-class").as_deref() {
                        Some("direct" | "serial") => Reached::ByCable,
                        _ => Reached::OverTheNetwork,
                    },
                    works_without_a_driver: address.speaks_ipp(),
                    prints_colour: None,
                    prints_both_sides: None,
                    id: None,
                    address,
                })
            })
            .take(limits::FOUND)
            .collect())
    }
}
