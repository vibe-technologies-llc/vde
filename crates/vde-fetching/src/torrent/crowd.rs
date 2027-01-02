use std::{
    collections::{HashMap, VecDeque},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use parking_lot::Mutex;

const MOST_KNOWN: usize = 2000;
const MOST_FAILURES: u32 = 3;
const PAUSE: Duration = Duration::from_secs(45);

#[derive(Default)]
pub(crate) struct Crowd {
    inner: Mutex<Inner>,
    pub(crate) with_everything: AtomicU32,
    pub(crate) people: AtomicU32,
}

#[derive(Default)]
struct Inner {
    known: HashMap<SocketAddr, Known>,
    ahead: VecDeque<SocketAddr>,
}

#[derive(Default)]
struct Known {
    failures: u32,
    not_before: Option<Instant>,
    is_met: bool,
    is_banned: bool,
}

impl Crowd {
    pub(crate) fn add(&self, people: impl IntoIterator<Item = SocketAddr>) {
        let mut inner = self.inner.lock();

        for address in people {
            let can_be = address.port() != 0
                && !address.ip().is_unspecified()
                && !address.ip().is_multicast()
                && inner.known.len() < MOST_KNOWN;

            if can_be && !inner.known.contains_key(&address) {
                inner.known.insert(address, Known::default());
                inner.ahead.push_back(address);
            }
        }
    }

    pub(crate) fn next(&self, now: Instant) -> Option<SocketAddr> {
        let mut inner = self.inner.lock();

        for _ in 0..inner.ahead.len() {
            let address = inner.ahead.pop_front()?;
            let Some(known) = inner.known.get_mut(&address) else {
                continue;
            };

            if known.is_banned || known.is_met || known.failures > MOST_FAILURES {
                continue;
            }

            if known.not_before.is_some_and(|at| at > now) {
                inner.ahead.push_back(address);
                continue;
            }

            known.is_met = true;

            return Some(address);
        }

        None
    }

    pub(crate) fn left(&self, address: SocketAddr, was_good: bool) {
        let mut inner = self.inner.lock();

        if let Some(known) = inner.known.get_mut(&address) {
            known.is_met = false;
            known.failures = if was_good { 0 } else { known.failures + 1 };
            known.not_before = Some(Instant::now() + PAUSE * (known.failures + 1));
            inner.ahead.push_back(address);
        }
    }

    pub(crate) fn meet_again(&self, people: impl IntoIterator<Item = SocketAddr>) {
        let mut inner = self.inner.lock();

        for address in people {
            if let Some(known) = inner.known.get_mut(&address) {
                known.is_met = false;
                known.not_before = None;
                inner.ahead.push_front(address);
            }
        }
    }

    pub(crate) fn ban(&self, address: SocketAddr) {
        self.inner
            .lock()
            .known
            .entry(address)
            .or_default()
            .is_banned = true;
    }

    pub(crate) fn is_banned(&self, address: SocketAddr) -> bool {
        self.inner
            .lock()
            .known
            .get(&address)
            .is_some_and(|known| known.is_banned)
    }

    pub(crate) fn size(&self) -> u32 {
        let known = self.inner.lock().known.len() as u32;

        known.max(self.people.load(Ordering::Relaxed))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.inner.lock().known.is_empty()
    }
}

pub(crate) fn compact_people(bytes: &[u8]) -> impl Iterator<Item = SocketAddr> {
    bytes.as_chunks::<6>().0.iter().map(|six| {
        SocketAddr::from((
            Ipv4Addr::new(six[0], six[1], six[2], six[3]),
            u16::from_be_bytes([six[4], six[5]]),
        ))
    })
}

pub(crate) fn compact_people_of_six(bytes: &[u8]) -> impl Iterator<Item = SocketAddr> {
    bytes.as_chunks::<18>().0.iter().map(|all| {
        let sixteen: [u8; 16] = std::array::from_fn(|place| all[place]);

        SocketAddr::from((
            Ipv6Addr::from(sixteen),
            u16::from_be_bytes([all[16], all[17]]),
        ))
    })
}

pub(crate) fn compact(address: SocketAddr) -> Option<[u8; 6]> {
    let SocketAddr::V4(address) = address else {
        return None;
    };
    let [a, b, c, d] = address.ip().octets();
    let [high, low] = address.port().to_be_bytes();

    Some([a, b, c, d, high, low])
}

pub(crate) fn compact_of_six(address: SocketAddr) -> Option<[u8; 18]> {
    let SocketAddr::V6(address) = address else {
        return None;
    };
    let octets = address.ip().octets();
    let [high, low] = address.port().to_be_bytes();

    Some(std::array::from_fn(|place| match place {
        0..16 => octets[place],
        16 => high,
        _ => low,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_met_once_and_the_bad_ones_never_again() {
        let crowd = Crowd::default();
        let one = SocketAddr::from(([10, 0, 0, 1], 5));
        let now = Instant::now();

        crowd.add([one, one, SocketAddr::from(([10, 0, 0, 2], 0))]);

        assert_eq!(crowd.next(now), Some(one));
        assert_eq!(crowd.next(now), None);

        crowd.left(one, true);

        assert_eq!(crowd.next(now), None);
        assert_eq!(crowd.next(now + PAUSE * 2), Some(one));

        crowd.meet_again([one]);

        assert_eq!(crowd.next(now), Some(one));

        crowd.ban(one);
        crowd.left(one, true);

        assert_eq!(crowd.next(now + PAUSE * 9), None);
        assert!(crowd.is_banned(one));
    }

    #[test]
    fn addresses_are_packed_and_unpacked() {
        let one = SocketAddr::from(([10, 0, 0, 1], 6881));
        let packed = compact(one).expect("six bytes");

        assert_eq!(compact_people(&packed).collect::<Vec<_>>(), [one]);

        let six = SocketAddr::from((Ipv6Addr::LOCALHOST, 6881));
        let packed_six = compact_of_six(six).expect("eighteen bytes");

        assert_eq!(
            compact_people_of_six(&packed_six).collect::<Vec<_>>(),
            [six]
        );
        assert!(compact(six).is_none());
        assert!(compact_of_six(one).is_none());
    }
}
