use std::{
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread,
    time::Duration,
};

use vde_fetching::Stop;
use vde_sky::{Coords, Error, SkyClient};
use vde_toolkit::Post;

use crate::app::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NoNetwork,
    Refused,
    Untrusted,
    Patience(Option<Duration>),
    Trouble,
    Silent,
    Nonsense,
}

impl Failure {
    pub const fn retry_after(self) -> Option<Duration> {
        match self {
            Self::Patience(retry_after) => retry_after,
            _ => None,
        }
    }

    pub fn of(error: &Error) -> Self {
        match error {
            Error::NoNetwork => Self::NoNetwork,
            Error::Refused { .. } => Self::Refused,
            Error::Untrusted => Self::Untrusted,
            Error::TooManyQuestions { retry_after } => Self::Patience(*retry_after),
            Error::ServiceTrouble { .. } => Self::Trouble,
            Error::TimedOut { .. } => Self::Silent,

            Error::Stopped
            | Error::TooLarge { .. }
            | Error::NotUnderstood { .. }
            | Error::NoSuchPlace { .. }
            | Error::CacheUnreadable { .. }
            | Error::CacheUnwritable { .. }
            | Error::InvalidAddress(_) => Self::Nonsense,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Job {
    Read(Coords),
    Fetch {
        coords: Coords,
        country_code: Option<String>,
        language: String,
    },
    Locate {
        name: String,
        coords: Coords,
        language: String,
    },
}

pub fn forecasts(client: Arc<SkyClient>, post: Post<Message>) -> Sender<Job> {
    let (asks, jobs) = channel();

    thread::spawn(move || {
        let stop = Stop::new();

        for job in jobs {
            let message = match job {
                Job::Read(coords) => {
                    let kept = client.cached_forecast(coords).ok().flatten();

                    Message::Read(coords, kept.map(Box::new))
                }

                Job::Fetch {
                    coords,
                    country_code,
                    language,
                } => {
                    let answer = client
                        .fetch_forecast_for_place(coords, country_code.as_deref(), &language, &stop)
                        .map(Box::new)
                        .map_err(|error| Failure::of(&error));

                    Message::Answered(coords, answer)
                }

                Job::Locate {
                    name,
                    coords,
                    language,
                } => {
                    let found = locate_place(&client, &name, coords, &language, &stop);

                    Message::Located(coords, found)
                }
            };

            if !post.send(message) {
                return;
            }
        }
    });

    asks
}

pub fn locate_place(
    client: &SkyClient,
    name: &str,
    coords: Coords,
    language: &str,
    stop: &Stop,
) -> Option<String> {
    let rounded = coords.rounded();

    client
        .search_places(name, language, stop)
        .ok()
        .and_then(|places| {
            places.into_iter().find_map(|place| {
                (place.coords.rounded() == rounded)
                    .then_some(place.country_code)
                    .flatten()
                    .filter(|code| !code.trim().is_empty())
            })
        })
}

pub fn search(
    client: Arc<SkyClient>,
    post: Post<Message>,
    (serial, query, language): (u64, String, String),
) -> Stop {
    let stop = Stop::new();
    let stopped = stop.clone();

    thread::spawn(move || {
        let found = match client.search_places(&query, &language, &stopped) {
            Ok(places) => Ok(places),
            Err(Error::NoSuchPlace { .. }) => Ok(Vec::new()),
            Err(Error::Stopped) => return,
            Err(error) => Err(Failure::of(&error)),
        };

        post.send(Message::Found(serial, found));
    });

    stop
}
