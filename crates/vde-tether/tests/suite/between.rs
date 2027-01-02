use std::{
    io::{Read as _, Write as _},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;

const A_GLANCE: Duration = Duration::from_millis(2);

#[derive(Default)]
pub struct Between {
    place: Mutex<Option<SocketAddr>>,
    leads_to: AtomicU16,
    lines: Mutex<Vec<(TcpStream, TcpStream)>>,
    keeps_quiet: AtomicBool,
    refuses: AtomicBool,
    spoils_at: AtomicU64,
    cuts_at: AtomicU64,
    bytes_a_second: AtomicU64,
    carried: AtomicU64,
    seen: Mutex<Option<Vec<u8>>>,
}

impl Between {
    pub fn new() -> Arc<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let between = Arc::new(Self::default());
        let weak = Arc::downgrade(&between);

        *between.place.lock() = Some(listener.local_addr().unwrap());

        thread::spawn(move || {
            for came in listener.incoming() {
                let (Ok(came), Some(between)) = (came, weak.upgrade()) else {
                    return;
                };

                if between.refuses.load(SeqCst) {
                    continue;
                }

                let goes = (Ipv4Addr::LOCALHOST, between.leads_to.load(SeqCst));

                if let Ok(goes) = TcpStream::connect(goes) {
                    between.joins(came, goes);
                }
            }
        });

        between
    }

    pub fn place(&self) -> SocketAddr {
        self.place.lock().unwrap()
    }

    pub fn leads_to(&self, port: u16) {
        self.leads_to.store(port, SeqCst);
    }

    pub fn cut(&self) {
        for (one, other) in self.lines.lock().drain(..) {
            let _ = one.shutdown(Shutdown::Both);
            let _ = other.shutdown(Shutdown::Both);
        }
    }

    pub fn keep_quiet(&self, is_quiet: bool) {
        self.keeps_quiet.store(is_quiet, SeqCst);
    }

    pub fn refuse(&self, refuses: bool) {
        self.refuses.store(refuses, SeqCst);
    }

    pub fn spoil_after(&self, bytes: u64) {
        self.spoils_at.store(self.carried() + bytes, SeqCst);
    }

    pub fn cut_after(&self, bytes: u64) {
        self.cuts_at.store(self.carried() + bytes, SeqCst);
    }

    pub fn is_going_to_cut(&self) -> bool {
        self.cuts_at.load(SeqCst) != 0
    }

    pub fn slow_down_to(&self, bytes_a_second: u64) {
        self.bytes_a_second.store(bytes_a_second, SeqCst);
    }

    pub fn carried(&self) -> u64 {
        self.carried.load(SeqCst)
    }

    pub fn write_down(&self) {
        *self.seen.lock() = Some(Vec::new());
    }

    pub fn has_seen(&self, wanted: &[u8]) -> bool {
        self.seen
            .lock()
            .as_ref()
            .is_some_and(|seen| seen.windows(wanted.len()).any(|part| part == wanted))
    }

    fn joins(self: &Arc<Self>, came: TcpStream, goes: TcpStream) {
        let clones = |one: &TcpStream| one.try_clone().unwrap();

        came.set_nodelay(true).unwrap();
        goes.set_nodelay(true).unwrap();

        for (from, to) in [(&came, &goes), (&goes, &came)] {
            let between = Arc::clone(self);
            let (from, to) = (clones(from), clones(to));

            thread::spawn(move || between.carries(from, to));
        }

        self.lines.lock().push((came, goes));
    }

    fn carries(&self, mut from: TcpStream, mut to: TcpStream) {
        let mut bytes = vec![0; 64 << 10];

        loop {
            let slowly = self.bytes_a_second.load(SeqCst);
            let most = if slowly == 0 {
                bytes.len()
            } else {
                bytes.len().min((slowly / 100).max(1) as usize)
            };
            let begun = Instant::now();

            while self.keeps_quiet.load(SeqCst) {
                thread::sleep(A_GLANCE);
            }

            let length = match from.read(&mut bytes[..most]) {
                Ok(0) | Err(_) => break,
                Ok(length) => length,
            };

            while self.keeps_quiet.load(SeqCst) {
                thread::sleep(A_GLANCE);
            }

            let before = self.carried.fetch_add(length as u64, SeqCst);
            let after = before + length as u64;

            if let Some(at) = self.comes_now(&self.spoils_at, before, after) {
                bytes[at] ^= 0x10;
            }

            if let Some(seen) = &mut *self.seen.lock() {
                seen.extend_from_slice(&bytes[..length]);
            }

            if self.comes_now(&self.cuts_at, before, after).is_some() {
                self.cut();
                break;
            }

            if to.write_all(&bytes[..length]).is_err() {
                break;
            }

            if slowly != 0 {
                let due = Duration::from_secs_f64(length as f64 / slowly as f64);

                thread::sleep(due.saturating_sub(begun.elapsed()));
            }
        }

        let _ = to.shutdown(Shutdown::Write);
        let _ = from.shutdown(Shutdown::Read);
    }

    fn comes_now(&self, at: &AtomicU64, before: u64, after: u64) -> Option<usize> {
        let meant = at.load(SeqCst);

        (meant != 0 && meant <= after && at.compare_exchange(meant, 0, SeqCst, SeqCst).is_ok())
            .then(|| (meant.saturating_sub(before + 1)) as usize)
    }
}
