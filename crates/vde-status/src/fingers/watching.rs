use std::{thread, time::Duration};

use zbus::{
    Connection, MatchRule, Message, MessageStream, block_on,
    message::{Sequence, Type},
};

use crate::{
    fingers::{
        FingerError, Fprint, Next, Orders, Reader, Scan, Slip, THE_ONE_WHO_ASKS, hears_fprintd_go,
        is_the_end_of,
    },
    signals::is_owner,
};

const LOGIND: &str = "org.freedesktop.login1";
const ANY_ENROLLED: &str = "any";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touched {
    #[default]
    Silent,
    Listening(Scan),
    Slipped(Slip),
    NotThatOne,
    GivenUp,
    Matched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wink {
    Stands(Touched),
    Woke,
}

#[derive(Debug)]
pub struct Watching(Orders<Order>);

#[derive(Clone, Copy, Debug)]
enum Order {
    Wanted(bool),
    Rests(bool),
    TryAgain(u32),
    Stop,
}

struct Reading {
    reader: Reader,
    heard: MessageStream,
    since: Sequence,
}

struct Watcher<T> {
    door: Fprint,
    told: T,
    orders: Orders<Order>,
    reading: Option<Reading>,
    stands: Touched,
    is_wanted: bool,
    is_resting: bool,
    is_asleep: bool,
    had_a_reader: bool,
    wrong: u32,
    faults: u32,
    times_busy: u32,
    tries_after_sleep: u32,
    planned: u32,
}

impl Fprint {
    pub fn watched(&self, told: impl Fn(Wink) + Send + 'static) -> Watching {
        let orders = Orders::default();
        let watcher = Watcher {
            door: self.clone(),
            told,
            orders: orders.clone(),
            reading: None,
            stands: Touched::Silent,
            is_wanted: true,
            is_resting: false,
            is_asleep: false,
            had_a_reader: false,
            wrong: 0,
            faults: 0,
            times_busy: 0,
            tries_after_sleep: 0,
            planned: 0,
        };

        thread::spawn(move || {
            if let Err(error) = block_on(watcher.watch()) {
                eprintln!("vde-status: fingers are not listened for: {error}");
            }
        });

        Watching(orders)
    }
}

impl Watching {
    pub fn is_wanted(&self, is_wanted: bool) {
        self.0.send(Order::Wanted(is_wanted));
    }

    pub fn rests(&self, is_resting: bool) {
        self.0.send(Order::Rests(is_resting));
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.send(Order::Stop);
    }
}

impl<T: Fn(Wink)> Watcher<T> {
    async fn watch(mut self) -> Result<(), FingerError> {
        let connection = self.door.connected().await?;
        let mut sleeps = hears_of_sleep(&connection).await?;
        let mut gone = hears_fprintd_go(&connection).await?;

        self.look(&connection).await;

        loop {
            let heard = self.reading.as_mut().map(|reading| &mut reading.heard);
            let next = self
                .orders
                .next([Some(&mut sleeps), Some(&mut gone), heard])
                .await;

            match next {
                Next::Order(Order::Stop) => {
                    self.let_go().await;
                    return Ok(());
                }

                Next::Order(Order::Wanted(is_wanted)) => {
                    self.wanted(is_wanted, &connection).await;
                }

                Next::Order(Order::Rests(is_resting)) => self.rests(is_resting, &connection).await,

                Next::Order(Order::TryAgain(planned)) => {
                    if planned == self.planned {
                        self.look(&connection).await;
                    }
                }

                Next::Heard(0, message) => self.sleeps(&message, &connection).await,
                Next::Heard(1, message) => self.is_gone(&message),
                Next::Heard(_, message) => self.hears(&message).await,

                Next::BusGone => {
                    self.reading = None;
                    self.say(Touched::Silent);

                    return Ok(());
                }
            }
        }
    }

    async fn look(&mut self, connection: &Connection) {
        const BETWEEN_TRIES_WHILE_BUSY: Duration = Duration::from_secs(3);
        const BETWEEN_TRIES_AFTER_SLEEP: Duration = Duration::from_secs(2);
        const MOST_TRIES_WHILE_BUSY: u32 = 20;

        let is_over = matches!(self.stands, Touched::Matched | Touched::GivenUp);

        let is_held_back = !self.is_wanted || self.is_resting || self.is_asleep;

        if self.reading.is_some() || is_held_back || is_over {
            return;
        }

        match self.begin(connection).await {
            Ok(Some((reading, scan))) => {
                self.reading = Some(reading);
                self.had_a_reader = true;
                self.tries_after_sleep = 0;
                self.say(Touched::Listening(scan));
            }

            Err(FingerError::Busy) => {
                self.had_a_reader = true;
                self.say(Touched::Silent);
                self.times_busy += 1;

                if self.times_busy <= MOST_TRIES_WHILE_BUSY {
                    self.plan(BETWEEN_TRIES_WHILE_BUSY);
                }
            }

            nothing => {
                self.say(Touched::Silent);

                if self.tries_after_sleep > 0 {
                    self.tries_after_sleep -= 1;
                    self.plan(BETWEEN_TRIES_AFTER_SLEEP);
                } else if let Err(error) = nothing
                    && !matches!(error, FingerError::NoService(_) | FingerError::NoReader)
                {
                    eprintln!("vde-status: the reader of fingers is left alone: {error}");
                }
            }
        }
    }

    async fn begin(&self, connection: &Connection) -> Result<Option<(Reading, Scan)>, FingerError> {
        let reader = self.door.reader(connection).await?;

        if reader.fingers().await?.is_empty() {
            return Ok(None);
        }

        let claimed = reader.asks("Claim", &THE_ONE_WHO_ASKS).await?;
        let scan = reader.scan().await;
        let started = async {
            let heard = reader.hears("VerifyStatus").await?;

            reader.asks("VerifyStart", &ANY_ENROLLED).await?;
            Ok(heard)
        };

        match started.await {
            Ok(heard) => {
                let reading = Reading {
                    reader,
                    heard,
                    since: claimed.recv_position(),
                };

                Ok(Some((reading, scan)))
            }

            Err(error) => {
                let _ = reader.asks("Release", &()).await;

                Err(error)
            }
        }
    }

    async fn let_go(&mut self) {
        self.planned += 1;

        if let Some(reading) = self.reading.take() {
            let _ = reading.reader.asks("VerifyStop", &()).await;
            let _ = reading.reader.asks("Release", &()).await;
        }
    }

    async fn wanted(&mut self, is_wanted: bool, connection: &Connection) {
        if std::mem::replace(&mut self.is_wanted, is_wanted) == is_wanted {
            return;
        }

        if is_wanted {
            self.times_busy = 0;
            self.look(connection).await;
        } else {
            self.let_go().await;
            self.say(Touched::Silent);
        }
    }

    async fn rests(&mut self, is_resting: bool, connection: &Connection) {
        if std::mem::replace(&mut self.is_resting, is_resting) == is_resting {
            return;
        }

        if is_resting {
            self.let_go().await;
            self.say(Touched::Silent);
        } else if self.had_a_reader {
            self.times_busy = 0;
            self.look(connection).await;
        }
    }

    async fn sleeps(&mut self, message: &Message, connection: &Connection) {
        const TRIES_AFTER_SLEEP: u32 = 5;

        if !is_owner(&message.header(), connection, LOGIND).await {
            return;
        }

        let Ok(falls_asleep) = message.body().deserialize::<bool>() else {
            return;
        };

        self.is_asleep = falls_asleep;

        if falls_asleep {
            self.let_go().await;
            self.say(Touched::Silent);
        } else {
            self.is_resting = false;
            self.faults = 0;
            self.times_busy = 0;
            self.tries_after_sleep = if self.had_a_reader {
                TRIES_AFTER_SLEEP
            } else {
                0
            };
            (self.told)(Wink::Woke);
            self.look(connection).await;
        }
    }

    fn is_gone(&mut self, message: &Message) {
        let is_ours = self
            .reading
            .as_ref()
            .is_some_and(|reading| is_the_end_of(message, &reading.reader.owner));

        if is_ours {
            self.reading = None;
            self.say(Touched::Silent);
            self.try_once_more();
        }
    }

    async fn hears(&mut self, message: &Message) {
        const MOST_WRONG: u32 = 5;

        let Some(reading) = &self.reading else {
            return;
        };

        if message.recv_position() <= reading.since {
            return;
        }

        let Some((result, is_done)) = reading.reader.status_in(message, "VerifyStatus") else {
            return;
        };
        let result = result.strip_prefix("verify-").unwrap_or_default();

        match (result, is_done) {
            ("match", true) => {
                self.let_go().await;
                self.say(Touched::Matched);
            }

            ("no-match", true) => {
                self.wrong += 1;

                if self.wrong >= MOST_WRONG {
                    self.let_go().await;
                    self.say(Touched::GivenUp);
                } else {
                    self.start_again(Touched::NotThatOne).await;
                }
            }

            ("disconnected", _) => {
                self.let_go().await;
                self.say(Touched::Silent);
            }

            (_, true) => {
                self.let_go().await;
                self.say(Touched::Silent);
                self.try_once_more();
            }

            (slip, false) => {
                if let Some(slip) = Slip::known_as(slip) {
                    self.say(Touched::Slipped(slip));
                }
            }
        }
    }

    async fn start_again(&mut self, stands: Touched) {
        let Some(reading) = &mut self.reading else {
            return;
        };
        let started = async {
            let stopped = reading.reader.asks("VerifyStop", &()).await?;

            reading.reader.asks("VerifyStart", &ANY_ENROLLED).await?;
            Ok::<_, FingerError>(stopped.recv_position())
        };

        match started.await {
            Ok(since) => {
                reading.since = since;
                self.say(stands);
            }

            Err(error) => {
                eprintln!("vde-status: the reader of fingers is left alone: {error}");
                self.let_go().await;
                self.say(Touched::Silent);
            }
        }
    }

    fn try_once_more(&mut self) {
        const MOST_FAULTS: u32 = 3;
        const BETWEEN_TRIES: Duration = Duration::from_secs(1);

        self.faults += 1;

        if self.faults <= MOST_FAULTS {
            self.plan(BETWEEN_TRIES);
        }
    }

    fn plan(&mut self, wait: Duration) {
        self.planned += 1;
        self.orders.send_after(wait, Order::TryAgain(self.planned));
    }

    fn say(&mut self, touched: Touched) {
        let is_settled = matches!(self.stands, Touched::Matched | Touched::GivenUp);

        if self.stands != touched && !is_settled {
            self.stands = touched;
            (self.told)(Wink::Stands(touched));
        }
    }
}

async fn hears_of_sleep(connection: &Connection) -> Result<MessageStream, FingerError> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(LOGIND)
        .path("/org/freedesktop/login1")
        .interface("org.freedesktop.login1.Manager")
        .member("PrepareForSleep")
        .build()
        .map_err(FingerError::NoBus)?;

    MessageStream::for_match_rule(rule, connection, None)
        .await
        .map_err(FingerError::NoBus)
}
