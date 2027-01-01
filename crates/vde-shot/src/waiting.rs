use std::{
    collections::HashMap,
    future::poll_fn,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_toolkit::config::Pictures;
use vde_words::common;
use zbus::{Connection, MatchRule, Message, MessageStream, Variant, block_on, message::Type};

use crate::{
    kept::{NOTIFICATIONS, NOTIFICATIONS_AT, Noted, OPENS},
    words,
};

pub const UNTIL_THE_COVER_IS_GONE: Duration = Duration::from_millis(200);

struct Listener {
    shown: Arc<Mutex<Noted>>,
    is_stopped: Arc<AtomicBool>,
    stops: Sender<()>,
}

impl Listener {
    async fn hears(self, mut signals: MessageStream) {
        while let Some(Ok(signal)) =
            poll_fn(|context| Pin::new(&mut signals).poll_next(context)).await
        {
            if is_stopped_by(&signal, &self.shown.lock()) {
                self.is_stopped.store(true, Ordering::Relaxed);

                let _ = self.stops.send(());

                return;
            }
        }
    }
}

pub fn waits(delay: u32) -> bool {
    const LEAST_COUNTED: u32 = 2;

    let delay = delay.min(Pictures::LONGEST_DELAY);
    let length = Duration::from_secs(delay.into()).max(UNTIL_THE_COVER_IS_GONE);
    let over = Instant::now() + length;

    let (stops, stopped) = channel();

    let counts = (delay >= LEAST_COUNTED).then(|| {
        thread::spawn(move || {
            if let Err(error) = block_on(counts_down(delay, over, stops)) {
                eprintln!("vde-shot: nobody sees how long it waits: {error}");
            }
        })
    });

    match stopped.recv_timeout(length) {
        Ok(()) => {
            if let Some(counts) = counts {
                let _ = counts.join();
            }

            false
        }

        Err(RecvTimeoutError::Timeout) => true,

        Err(RecvTimeoutError::Disconnected) => {
            thread::sleep(over.saturating_duration_since(Instant::now()));
            true
        }
    }
}

async fn counts_down(delay: u32, over: Instant, stops: Sender<()>) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let signals = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(NOTIFICATIONS)
        .build()?;

    let signals = MessageStream::for_match_rule(signals, &bus, None).await?;
    let (shown, is_stopped) = (Arc::<Mutex<Noted>>::default(), Arc::default());

    let listener = Listener {
        shown: Arc::clone(&shown),
        is_stopped: Arc::clone(&is_stopped),
        stops,
    };

    thread::spawn(move || block_on(listener.hears(signals)));

    for left in (1..=delay).rev() {
        if is_stopped.load(Ordering::Relaxed) {
            break;
        }

        let before = shown.lock().number;
        let noted = told(&bus, left, delay, before).await?;

        *shown.lock() = noted;
        thread::sleep(told_until(left, over).saturating_duration_since(Instant::now()));
    }

    let last = shown.lock().number;

    put_away(&bus, last).await
}

async fn put_away(bus: &Connection, number: u32) -> zbus::Result<()> {
    bus.call_method(
        Some(NOTIFICATIONS),
        NOTIFICATIONS_AT,
        Some(NOTIFICATIONS),
        "CloseNotification",
        &number,
    )
    .await
    .map(drop)
}

fn is_stopped_by(signal: &Message, noted: &Noted) -> bool {
    noted.is_shown_by_who_said(signal) && stopped_by(signal) == Some(noted.number)
}

fn stopped_by(signal: &Message) -> Option<u32> {
    const PUT_AWAY_BY_THE_PERSON: u32 = 2;

    match signal.header().member()?.as_str() {
        "ActionInvoked" => {
            let (number, _): (u32, String) = signal.body().deserialize().ok()?;

            Some(number)
        }

        "NotificationClosed" => {
            let (number, why): (u32, u32) = signal.body().deserialize().ok()?;

            (why == PUT_AWAY_BY_THE_PERSON).then_some(number)
        }

        _ => None,
    }
}

fn told_until(left: u32, over: Instant) -> Instant {
    const LEAVES_IN: Duration = Duration::from_millis(600);

    let after_it = Duration::from_secs(left.saturating_sub(1).into());

    over - after_it.max(LEAVES_IN)
}

async fn told(bus: &Connection, left: u32, delay: u32, before: u32) -> zbus::Result<Noted> {
    const ICON: &str = "camera-photo";
    const LASTS: i32 = 1500;
    const STOPS: &str = "process-stop";

    let share = (100 * left / delay).cast_signed();
    let hints = HashMap::from([
        ("value", Variant::from(share)),
        ("transient", Variant::from(true)),
        ("x-canonical-private-synchronous", Variant::from(ICON)),
    ]);
    let (title, body) = (words::picture_in(left), words::delay_seconds(left));
    let actions = [OPENS, common::stop(), STOPS, common::stop()];

    let answer = bus
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_AT,
            Some(NOTIFICATIONS),
            "Notify",
            &(
                words::screenshots(),
                before,
                ICON,
                title.as_str(),
                body.as_str(),
                actions.as_slice(),
                hints,
                LASTS,
            ),
        )
        .await?;

    Noted::of(&answer)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use zbus::Message;

    use super::{NOTIFICATIONS, NOTIFICATIONS_AT, Noted, is_stopped_by, told_until};

    #[test]
    fn a_click_on_the_seconds_or_putting_them_away_stops_the_wait() {
        let noted = Noted {
            number: 7,
            by: Some(":1.5".to_owned()),
        };
        let signal =
            |from, member| Message::signal(NOTIFICATIONS_AT, NOTIFICATIONS, member).sender(from);
        let closed = |from, why: u32| {
            signal(from, "NotificationClosed")
                .build(&(7_u32, why))
                .unwrap()
        };
        let clicked = |from, number: u32| {
            signal(from, "ActionInvoked")
                .build(&(number, "default"))
                .unwrap()
        };
        let stops = |signal: Message| is_stopped_by(&signal, &noted);

        assert!(stops(clicked(":1.5", 7)));
        assert!(stops(closed(":1.5", 2)));
        assert!(!stops(clicked(":1.5", 8)));
        assert!(!stops(closed(":1.5", 1)));
        assert!(!stops(closed(":1.5", 3)));
        assert!(!stops(clicked(":1.66", 7)));
        assert!(!stops(closed(":1.66", 2)));
    }

    #[test]
    fn each_second_is_told_until_the_next_and_the_last_is_gone_before_the_picture() {
        let over = Instant::now() + Duration::from_secs(60);

        assert_eq!(over - told_until(3, over), Duration::from_secs(2));
        assert_eq!(over - told_until(2, over), Duration::from_secs(1));
        assert_eq!(over - told_until(1, over), Duration::from_millis(600));
    }
}
