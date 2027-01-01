use std::{
    collections::HashMap,
    io::{self, Read, Write},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use crate::wire::{self, Garbled, Kind, Parts, Reply, Request};

const LONGEST_IN_PATIENCES: u32 = 40;

type HangUp = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the line to the other computer is cut")]
pub struct Cut;

#[derive(Default)]
struct Promise {
    got: Mutex<Option<Result<Reply, Cut>>>,
    came: Condvar,
}

struct Waiting {
    number: u32,
    promises: HashMap<u32, Arc<Promise>>,
    sends: Option<mpsc::Sender<Vec<u8>>>,
}

struct Shared {
    waiting: Mutex<Waiting>,
    heard: Mutex<Instant>,
    hang_up: Mutex<Option<HangUp>>,
}

pub struct Line {
    shared: Arc<Shared>,
}

pub struct Pending {
    promise: Arc<Promise>,
    shared: Arc<Shared>,
    asked: Instant,
}

struct Heard<R> {
    from: R,
    shared: Arc<Shared>,
}

impl Promise {
    fn keep(&self, reply: Result<Reply, Cut>) {
        *self.got.lock() = Some(reply);
        self.came.notify_all();
    }
}

impl Shared {
    fn cut(&self) {
        let promises: Vec<Arc<Promise>> = {
            let mut waiting = self.waiting.lock();

            waiting.sends = None;
            waiting
                .promises
                .drain()
                .map(|(_, promise)| promise)
                .collect()
        };

        let hang_up = self.hang_up.lock().take();

        if let Some(hang_up) = hang_up {
            hang_up();
        }

        for promise in promises {
            promise.keep(Err(Cut));
        }
    }

    fn is_cut(&self) -> bool {
        self.waiting.lock().sends.is_none()
    }

    fn hears(&self, from: &mut impl Read) -> io::Result<()> {
        loop {
            let (kind, body) = wire::packet(from)?;

            let (number, reply) = wire::reply(kind, body)
                .map_err(|garbled| io::Error::new(io::ErrorKind::InvalidData, garbled))?;
            let promise = self.waiting.lock().promises.remove(&number);

            match promise {
                Some(promise) => promise.keep(Ok(reply)),
                None => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }
}

impl Line {
    pub fn over(
        from: impl Read + Send + 'static,
        mut into: impl Write + Send + 'static,
        hang_up: impl FnOnce() + Send + 'static,
    ) -> Self {
        let (sends, sent) = mpsc::channel::<Vec<u8>>();
        let shared = Arc::new(Shared {
            waiting: Mutex::new(Waiting {
                number: 0,
                promises: HashMap::new(),
                sends: Some(sends),
            }),
            heard: Mutex::new(Instant::now()),
            hang_up: Mutex::new(Some(Box::new(hang_up))),
        });
        let (of_the_writer, of_the_reader) = (Arc::clone(&shared), Arc::clone(&shared));

        thread::spawn(move || {
            for message in sent {
                if into
                    .write_all(&message)
                    .and_then(|()| into.flush())
                    .is_err()
                {
                    break;
                }
            }

            of_the_writer.cut();
        });
        thread::spawn(move || {
            let mut from = Heard {
                from,
                shared: Arc::clone(&of_the_reader),
            };

            if let Err(error) = of_the_reader.hears(&mut from)
                && !of_the_reader.is_cut()
            {
                eprintln!("vde-afar: the other computer is no longer heard: {error}");
            }

            of_the_reader.cut();
        });

        Self { shared }
    }

    pub fn ask(&self, request: Request) -> Pending {
        let promise = Arc::new(Promise::default());

        {
            let mut waiting = self.shared.waiting.lock();

            waiting.number = waiting.number.wrapping_add(1);

            let number = waiting.number;
            let is_sent = waiting
                .sends
                .as_ref()
                .is_some_and(|sends| sends.send(request.numbered(number)).is_ok());

            if is_sent {
                waiting.promises.insert(number, Arc::clone(&promise));
            } else {
                promise.keep(Err(Cut));
            }
        }

        Pending {
            promise,
            shared: Arc::clone(&self.shared),
            asked: Instant::now(),
        }
    }

    pub fn is_cut(&self) -> bool {
        self.shared.is_cut()
    }

    pub fn cut(&self) {
        self.shared.cut();
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.shared.cut();
    }
}

impl Pending {
    pub fn within(self, patience: Duration) -> Result<Reply, Cut> {
        let longest = self.asked + patience * LONGEST_IN_PATIENCES;
        let mut got = self.promise.got.lock();

        loop {
            if let Some(reply) = got.take() {
                return reply;
            }

            let until = ((*self.shared.heard.lock()).max(self.asked) + patience).min(longest);

            if until <= Instant::now() {
                drop(got);
                eprintln!("vde-afar: the other computer does not answer");
                self.shared.cut();
                got = self.promise.got.lock();
            } else {
                self.promise.came.wait_until(&mut got, until);
            }
        }
    }

    pub fn is_answered(&self) -> bool {
        self.promise.got.lock().is_some()
    }
}

impl<R: Read> Read for Heard<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(into)?;

        *self.shared.heard.lock() = Instant::now();
        Ok(read)
    }
}

pub fn greeted(from: &mut impl Read, into: &mut impl Write) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
    const VERSION_ANSWER: u8 = 2;

    into.write_all(&Request::new(Kind::Init).numbered(wire::VERSION))?;
    into.flush()?;

    let (kind, body) = wire::packet(from)?;
    let odd = |garbled: Garbled| io::Error::new(io::ErrorKind::InvalidData, garbled);

    if kind != VERSION_ANSWER {
        return Err(odd(Garbled::Unknown { kind }));
    }

    let mut parts = Parts::of(&body);
    let mut can = Vec::new();

    parts.number().map_err(odd)?;

    while !parts.is_empty() {
        let name = parts.string().map_err(odd)?.to_vec();

        can.push((name, parts.string().map_err(odd)?.to_vec()));
    }

    Ok(can)
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        os::unix::net::UnixStream,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use super::{Cut, LONGEST_IN_PATIENCES, Line};
    use crate::wire::{self, Kind, Reply, Request, Status};

    fn a_line() -> (Line, UnixStream, Arc<AtomicBool>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let hung_up = Arc::new(AtomicBool::new(false));
        let tells = Arc::clone(&hung_up);

        let line = Line::over(ours.try_clone().unwrap(), ours, move || {
            tells.store(true, Ordering::SeqCst);
        });

        (line, theirs, hung_up)
    }

    fn answered(to: &mut UnixStream, number: u32, code: u32) {
        let mut bytes = 9_u32.to_be_bytes().to_vec();

        bytes.push(101);
        bytes.extend(number.to_be_bytes());
        bytes.extend(code.to_be_bytes());
        to.write_all(&bytes).unwrap();
    }

    fn numbers_of(from: &mut UnixStream, many: usize) -> Vec<u32> {
        (0..many)
            .map(|_| {
                let (_, body) = wire::packet(from).unwrap();

                u32::from_be_bytes(body[..4].try_into().unwrap())
            })
            .collect()
    }

    #[test]
    fn answers_find_who_asked_in_whatever_order_they_come() {
        let (line, mut theirs, _) = a_line();
        let first = line.ask(Request::new(Kind::Remove).string(b"a"));
        let second = line.ask(Request::new(Kind::Remove).string(b"b"));
        let numbers = numbers_of(&mut theirs, 2);
        let patience = Duration::from_secs(10);

        answered(&mut theirs, numbers[1], 2);
        answered(&mut theirs, numbers[0], 0);

        assert_eq!(first.within(patience), Ok(Reply::Status(Status::Ok)));
        assert_eq!(
            second.within(patience),
            Ok(Reply::Status(Status::NoSuchFile))
        );
    }

    #[test]
    fn a_line_that_closes_ends_all_that_waits_and_all_that_is_asked_later() {
        let (line, theirs, hung_up) = a_line();
        let waiting = line.ask(Request::new(Kind::Remove).string(b"a"));

        drop(theirs);

        assert_eq!(waiting.within(Duration::from_secs(10)), Err(Cut));

        let late = line.ask(Request::new(Kind::Remove).string(b"a"));

        assert_eq!(late.within(Duration::from_secs(10)), Err(Cut));
        assert!(line.is_cut());
        assert!(hung_up.load(Ordering::SeqCst));
    }

    #[test]
    fn a_computer_that_stops_answering_is_given_up_after_a_while() {
        let (line, mut theirs, hung_up) = a_line();
        let began = Instant::now();
        let waiting = line.ask(Request::new(Kind::Remove).string(b"a"));
        let patience = Duration::from_millis(100);

        numbers_of(&mut theirs, 1);

        assert_eq!(waiting.within(patience), Err(Cut));
        assert!(began.elapsed() >= patience);
        assert!(hung_up.load(Ordering::SeqCst));
    }

    #[test]
    fn a_computer_that_sends_a_byte_now_and_then_is_given_up_too() {
        let (line, mut theirs, hung_up) = a_line();
        let began = Instant::now();
        let waiting = line.ask(Request::new(Kind::Remove).string(b"a"));
        let patience = Duration::from_millis(50);
        let has_ended = Arc::clone(&hung_up);

        numbers_of(&mut theirs, 1);

        let trickles = thread::spawn(move || {
            theirs.write_all(&200_000_u32.to_be_bytes()).unwrap();

            while !has_ended.load(Ordering::SeqCst) && began.elapsed() < Duration::from_secs(60) {
                theirs.write_all(&[101]).unwrap();
                thread::sleep(Duration::from_millis(2));
            }
        });

        assert_eq!(waiting.within(patience), Err(Cut));
        assert!(began.elapsed() < patience * LONGEST_IN_PATIENCES + Duration::from_secs(10));
        assert!(hung_up.load(Ordering::SeqCst));

        trickles.join().unwrap();
    }

    #[test]
    fn an_answer_nobody_asked_for_cuts_the_line() {
        let (line, mut theirs, _) = a_line();
        let waiting = line.ask(Request::new(Kind::Remove).string(b"a"));
        let numbers = numbers_of(&mut theirs, 1);

        answered(&mut theirs, numbers[0] + 7, 0);

        assert_eq!(waiting.within(Duration::from_secs(10)), Err(Cut));
    }
}
