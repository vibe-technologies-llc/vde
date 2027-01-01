use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
};

use parking_lot::Mutex;
use zbus::{Connection, Message, block_on};

use crate::{
    signals::Ears,
    tidings::{
        Heeded, NOTIFICATIONS, NOTIFICATIONS_AT, Tidings, heard_from_them, said_in, session,
    },
};

const MOST_ON_THEIR_WAY: usize = 32;
const MOST_SHOWN: usize = 256;

type Heeds = Box<dyn FnOnce(Heeded) + Send>;

enum Order {
    Show {
        key: String,
        tidings: Tidings,
        heeds: Heeds,
    },
    Close {
        key: String,
    },
}

pub struct Notifier {
    orders: SyncSender<Order>,
}

struct Kept {
    key: String,
    by: Option<String>,
    heeds: Heeds,
}

#[derive(Default)]
struct Board {
    shown: BTreeMap<u32, Kept>,
    tokens: HashMap<u32, String>,
}

struct Line {
    bus: Connection,
    board: Arc<Mutex<Board>>,
}

impl Notifier {
    pub fn of(entry: &'static str) -> Self {
        let (orders, heard) = sync_channel(MOST_ON_THEIR_WAY);

        thread::spawn(move || carries_out(entry, &heard, || block_on(session())));
        Self { orders }
    }

    pub fn shows(
        &self,
        key: String,
        tidings: Tidings,
        heeds: impl FnOnce(Heeded) + Send + 'static,
    ) -> bool {
        self.orders
            .try_send(Order::Show {
                key,
                tidings,
                heeds: Box::new(heeds),
            })
            .is_ok()
    }

    pub fn closes(&self, key: String) -> bool {
        self.orders.try_send(Order::Close { key }).is_ok()
    }
}

impl Board {
    fn number_of(&self, key: &str) -> Option<u32> {
        self.shown
            .iter()
            .find(|(_, kept)| kept.key == key)
            .map(|(number, _)| *number)
    }

    fn keeps(&mut self, number: u32, kept: Kept) {
        if let Some(before) = self.number_of(&kept.key) {
            self.forgets(before);
        }

        self.shown.insert(number, kept);

        if self.shown.len() > MOST_SHOWN
            && let Some(oldest) = self.shown.keys().next().copied()
        {
            self.forgets(oldest);
        }
    }

    fn forgets(&mut self, number: u32) -> Option<Kept> {
        self.tokens.remove(&number);
        self.shown.remove(&number)
    }

    fn hears(&mut self, message: &Message) -> Option<(Heeds, Heeded)> {
        let (member, number, said) = said_in(message)?;
        let header = message.header();
        let by = header.sender().map(|sender| sender.as_str());

        if self.shown.get(&number)?.by.as_deref() != by {
            return None;
        }

        let heeded = match member.as_str() {
            "ActivationToken" => {
                self.tokens.insert(number, said);
                return None;
            }

            "ActionInvoked" => Heeded::Pressed {
                token: self.tokens.remove(&number),
            },

            "NotificationClosed" => Heeded::PutAway,
            _ => return None,
        };

        Some((self.forgets(number)?.heeds, heeded))
    }
}

impl Line {
    fn over(bus: Connection) -> zbus::Result<Self> {
        let ears = block_on(Ears::open(&bus, [heard_from_them()?]))?;
        let board = Arc::<Mutex<Board>>::default();
        let hears = Arc::clone(&board);

        thread::spawn(move || {
            block_on(ears.hear(|message| {
                let answer = hears.lock().hears(message);

                if let Some((heeds, heeded)) = answer {
                    heeds(heeded);
                }

                true
            }));
        });
        Ok(Self { bus, board })
    }

    fn carries_out(&self, entry: &str, order: Order) -> zbus::Result<()> {
        let mut board = self.board.lock();

        match order {
            Order::Show {
                key,
                tidings,
                heeds,
            } => {
                let instead_of = board.number_of(&key).unwrap_or_default();
                let shown = block_on(tidings.shown_on(&self.bus, entry, (instead_of, &[])))?;
                let by = shown.by;

                board.keeps(shown.number, Kept { key, by, heeds });
            }

            Order::Close { key } => {
                let Some(number) = board.number_of(&key) else {
                    return Ok(());
                };

                board.forgets(number);
                block_on(self.bus.call_method(
                    Some(NOTIFICATIONS),
                    NOTIFICATIONS_AT,
                    Some(NOTIFICATIONS),
                    "CloseNotification",
                    &number,
                ))?;
            }
        }

        Ok(())
    }
}

fn carries_out(
    entry: &str,
    orders: &Receiver<Order>,
    opened: impl Fn() -> zbus::Result<Connection>,
) {
    let mut line: Option<Line> = None;

    while let Ok(order) = orders.recv() {
        let done = match &line {
            Some(line) => line.carries_out(entry, order),

            None => opened().and_then(Line::over).and_then(|opened| {
                let done = opened.carries_out(entry, order);

                line = Some(opened);
                done
            }),
        };

        if let Err(error) = done {
            eprintln!("{entry}: nobody was told: {error}");

            if matches!(error, zbus::Error::InputOutput(_)) {
                line = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::mpsc::{self, sync_channel},
        thread,
        time::Duration,
    };

    use zbus::{OwnedVariant, block_on, interface};

    use super::{NOTIFICATIONS, NOTIFICATIONS_AT, Notifier, carries_out};
    use crate::{
        private_bus::Bus,
        tidings::{Heeded, Tidings},
    };

    const PATIENCE: Duration = Duration::from_secs(5);

    #[derive(Debug, PartialEq, Eq)]
    enum Done {
        Shown(u32, String),
        Closed(u32),
    }

    struct Shows {
        done: mpsc::Sender<Done>,
        next: u32,
    }

    #[interface(name = "org.freedesktop.Notifications")]
    impl Shows {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &mut self,
            _program: String,
            instead_of: u32,
            _icon: String,
            title: String,
            _body: String,
            _actions: Vec<String>,
            _hints: HashMap<String, OwnedVariant>,
            _lasts: i32,
        ) -> u32 {
            let _ = self.done.send(Done::Shown(instead_of, title));

            if instead_of == 0 {
                self.next += 1;
                return self.next;
            }

            instead_of
        }

        fn close_notification(&self, number: u32) {
            let _ = self.done.send(Done::Closed(number));
        }
    }

    fn titled(title: &str) -> Tidings {
        Tidings {
            title: title.to_owned(),
            ..Tidings::default()
        }
    }

    #[test]
    fn a_notice_of_the_same_key_takes_the_place_of_the_first_and_only_the_last_is_answered() {
        let bus = Bus::new("notifier");
        let (ours, theirs) = (bus.joined(), bus.joined());
        let (done, seen) = mpsc::channel();

        block_on(async {
            theirs
                .object_server()
                .at(NOTIFICATIONS_AT, Shows { done, next: 0 })
                .await
                .unwrap();
            theirs.request_name(NOTIFICATIONS).await.unwrap();
        });

        let (orders, heard) = sync_channel(8);

        thread::spawn(move || carries_out("vde-terminal", &heard, || Ok(ours.clone())));

        let notifier = Notifier { orders };
        let (answers, answered) = mpsc::channel();

        for (key, title) in [("one", "First"), ("two", "Other"), ("one", "Second")] {
            let answers = answers.clone();

            notifier.shows(key.to_owned(), titled(title), move |heeded| {
                let _ = answers.send((title, heeded));
            });
        }

        let shown = |instead_of, title: &str| Done::Shown(instead_of, title.to_owned());

        assert_eq!(seen.recv_timeout(PATIENCE).unwrap(), shown(0, "First"));
        assert_eq!(seen.recv_timeout(PATIENCE).unwrap(), shown(0, "Other"));
        assert_eq!(seen.recv_timeout(PATIENCE).unwrap(), shown(1, "Second"));

        notifier.closes("two".to_owned());

        assert_eq!(seen.recv_timeout(PATIENCE).unwrap(), Done::Closed(2));

        for (member, said) in [("ActivationToken", "abc"), ("ActionInvoked", "default")] {
            block_on(theirs.emit_signal(
                None::<&str>,
                NOTIFICATIONS_AT,
                NOTIFICATIONS,
                member,
                &(1_u32, said),
            ))
            .unwrap();
        }

        assert_eq!(
            answered.recv_timeout(PATIENCE).unwrap(),
            (
                "Second",
                Heeded::Pressed {
                    token: Some("abc".to_owned())
                }
            )
        );
        assert!(answered.try_recv().is_err());
    }
}
