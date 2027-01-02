use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use opus_pure::{Application, MAX_PACKET_BYTES, OpusEncoder};
use parking_lot::{Condvar, Mutex};
use vde_reel::Sound as Track;
use vde_status::Ear;

use crate::{
    error::Result,
    writer::{Said, Says},
};

const CHANNELS: usize = Ear::CHANNELS as usize;
const RATE: usize = Ear::RATE as usize;
const OF_A_PACKET: usize = RATE / 50;
const WAITS_FOR_LATE_ONES: usize = RATE * 3 / 20;

pub type Hears = Box<dyn FnOnce(&mut dyn FnMut(&[f32]) -> bool) + Send>;

#[derive(Debug, Default)]
struct Kept {
    samples: VecDeque<f32>,
}

#[derive(Debug, Default)]
struct Desk {
    kept: Vec<Kept>,
    taken: usize,
    over: Option<usize>,
    rested: Duration,
    rests_since: Option<Instant>,
}

#[derive(Default)]
struct Dial {
    is_silent: AtomicBool,
    was_silent: AtomicBool,
    loudest: AtomicU32,
}

struct Shared {
    desk: Mutex<Desk>,
    ends: Condvar,
    is_over: AtomicBool,
    dials: Vec<Dial>,
}

pub struct Microphones {
    ears: Vec<Hears>,
    coder: OpusEncoder,
}

pub struct Sound {
    shared: Arc<Shared>,
    begun: Instant,
    codes: JoinHandle<()>,
}

impl Kept {
    fn hears(&mut self, samples: &[f32], now: usize, taken: usize) {
        let most = 2 * WAITS_FOR_LATE_ONES * CHANNELS;

        if self.samples.is_empty() {
            let began = now.saturating_sub(samples.len() / CHANNELS);

            let silence = began.saturating_sub(taken) * CHANNELS;

            self.samples.resize(silence.min(most), 0.0);
        }

        self.samples.extend(samples);

        if self.samples.len() > most {
            let kept = WAITS_FOR_LATE_ONES * CHANNELS;

            self.samples.drain(..self.samples.len() - kept);
        }
    }
}

impl Dial {
    fn hears(&self, samples: &mut [f32]) {
        let is_silent = self.is_silent.load(Ordering::Relaxed);
        let was_silent = self.was_silent.swap(is_silent, Ordering::Relaxed);

        match (was_silent, is_silent) {
            (false, false) => {}
            (true, true) => samples.fill(0.0),
            (false, true) => turned(samples, |share| 1.0 - share),
            (true, false) => turned(samples, |share| share),
        }

        let before = f32::from_bits(self.loudest.load(Ordering::Relaxed));

        self.loudest
            .store(peak_of(samples).max(before).to_bits(), Ordering::Relaxed);
    }
}

impl Desk {
    fn time_at(&self, now: Instant, begun: Instant) -> Duration {
        self.rests_since
            .map_or(now, |since| since.min(now))
            .saturating_duration_since(begun)
            .saturating_sub(self.rested)
    }

    fn next(&mut self, dials: &[Dial]) -> Vec<f32> {
        let mut mixed = vec![0.0; OF_A_PACKET * CHANNELS];
        let mut heard = vec![0.0; OF_A_PACKET * CHANNELS];

        for (kept, dial) in self.kept.iter_mut().zip(dials) {
            let there = kept.samples.len().min(heard.len());

            for (into, sample) in heard.iter_mut().zip(kept.samples.drain(..there)) {
                *into = sample;
            }

            heard[there..].fill(0.0);
            dial.hears(&mut heard);

            for (into, sample) in mixed.iter_mut().zip(&heard) {
                *into += sample;
            }
        }

        for sample in &mut mixed {
            *sample = sample.clamp(-1.0, 1.0);
        }

        self.taken += OF_A_PACKET;
        mixed
    }
}

impl Microphones {
    pub fn of(ears: Vec<Hears>) -> Result<Option<Self>> {
        const BITS_A_SECOND: i32 = 160_000;

        if ears.is_empty() {
            return Ok(None);
        }

        let mut coder = OpusEncoder::new(Ear::RATE.cast_signed(), CHANNELS, Application::Audio)?;

        coder.bitrate_bps = BITS_A_SECOND;
        Ok(Some(Self { ears, coder }))
    }

    pub fn track(&self) -> Track {
        Track {
            channels: Ear::CHANNELS,
            skipped_at_first: self.coder.lookahead() as u16,
        }
    }

    pub fn begin(self, begun: Instant, says: Says) -> Sound {
        let shared = Arc::new(Shared {
            desk: Mutex::new(Desk {
                kept: self.ears.iter().map(|_| Kept::default()).collect(),
                ..Desk::default()
            }),
            ends: Condvar::new(),
            is_over: AtomicBool::new(false),
            dials: self.ears.iter().map(|_| Dial::default()).collect(),
        });

        for (place, ear) in self.ears.into_iter().enumerate() {
            let shared = Arc::clone(&shared);

            thread::spawn(move || {
                ear(&mut |samples| {
                    if !samples.is_empty() {
                        let mut desk = shared.desk.lock();

                        if desk.rests_since.is_none() {
                            let now = samples_in(desk.time_at(Instant::now(), begun));
                            let taken = desk.taken;

                            desk.kept[place].hears(samples, now, taken);
                        }
                    }

                    !shared.is_over.load(Ordering::Relaxed)
                });
            });
        }

        let (coder, of_the_coder) = (self.coder, Arc::clone(&shared));

        Sound {
            codes: thread::spawn(move || code(coder, &of_the_coder, begun, &says)),
            shared,
            begun,
        }
    }
}

impl Sound {
    pub fn is_silenced(&self, ear: usize, is_silent: bool) {
        if let Some(dial) = self.shared.dials.get(ear) {
            dial.is_silent.store(is_silent, Ordering::Relaxed);
        }
    }

    pub fn loudest_since_last_asked(&self, ear: usize) -> f32 {
        self.shared.dials.get(ear).map_or(0.0, |dial| {
            f32::from_bits(dial.loudest.swap(0, Ordering::Relaxed))
        })
    }

    pub fn rests(&self, now: Instant) {
        self.shared.desk.lock().rests_since.get_or_insert(now);
    }

    pub fn goes_on(&self, now: Instant) {
        let mut desk = self.shared.desk.lock();

        if let Some(since) = desk.rests_since.take() {
            desk.rested += now.saturating_duration_since(since);
        }

        drop(desk);
        self.shared.ends.notify_all();
    }

    pub fn ends(self, now: Instant) {
        self.shared.is_over.store(true, Ordering::Relaxed);

        let mut desk = self.shared.desk.lock();

        desk.over = Some(samples_in(desk.time_at(now, self.begun)));
        drop(desk);
        self.shared.ends.notify_all();

        let _ = self.codes.join();
    }
}

fn code(mut coder: OpusEncoder, shared: &Shared, begun: Instant, says: &Says) {
    let mut packet = vec![0; MAX_PACKET_BYTES];
    let mut desk = shared.desk.lock();

    loop {
        let end = desk.taken + OF_A_PACKET;

        match desk.over {
            Some(over) if desk.taken >= over => return,
            Some(_) => {}

            None => {
                let due = time_of(end + WAITS_FOR_LATE_ONES)
                    .saturating_sub(desk.time_at(Instant::now(), begun));

                if desk.rests_since.is_some() && !due.is_zero() {
                    shared.ends.wait(&mut desk);
                    continue;
                }

                if !due.is_zero() {
                    shared.ends.wait_for(&mut desk, due);
                    continue;
                }
            }
        }

        let mixed = desk.next(&shared.dials);

        parking_lot::MutexGuard::unlocked(&mut desk, || {
            let coded = coder.encode(&mixed, OF_A_PACKET, &mut packet);

            match coded {
                Ok(length) => {
                    let _ = says.send(Said::Sound {
                        coded: packet[..length].to_vec(),
                        samples: OF_A_PACKET as u32,
                    });
                }

                Err(error) => eprintln!("a piece of the sound of a film is lost: {error}"),
            }
        });
    }
}

fn turned(samples: &mut [f32], loudness: impl Fn(f32) -> f32) {
    const WITHIN: usize = 10;

    let frames = RATE / 1000 * WITHIN;

    for (at, frame) in samples.chunks_mut(CHANNELS).enumerate() {
        let share = loudness((at as f32 / frames as f32).min(1.0));

        for sample in frame {
            *sample *= share;
        }
    }
}

fn peak_of(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| sample.abs().max(peak))
}

const fn samples_in(time: Duration) -> usize {
    (time.as_micros() * RATE as u128 / 1_000_000) as usize
}

const fn time_of(samples: usize) -> Duration {
    Duration::from_micros(samples as u64 * 1_000_000 / RATE as u64)
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{atomic::Ordering, mpsc::sync_channel},
        thread,
        time::{Duration, Instant},
    };

    use super::{
        CHANNELS, Desk, Dial, Hears, Kept, Microphones, OF_A_PACKET, RATE, WAITS_FOR_LATE_ONES,
    };
    use crate::writer::Said;

    #[test]
    fn what_is_heard_is_coded_and_how_loud_each_was_is_told_until_it_is_silenced() {
        fn as_loud_as(loudness: f32) -> Hears {
            Box::new(move |hears| {
                while hears(&[loudness; OF_A_PACKET * CHANNELS]) {
                    thread::sleep(Duration::from_millis(20));
                }
            })
        }

        let (says, said) = sync_channel(64);
        let microphones = Microphones::of(vec![as_loud_as(0.25), as_loud_as(0.5)])
            .unwrap()
            .unwrap();

        let sound = microphones.begin(Instant::now(), says);
        let next = || {
            let heard = said.recv_timeout(Duration::from_secs(5)).unwrap();

            assert!(matches!(heard, Said::Sound { samples: 960, .. }));
        };

        for _ in 0..4 {
            next();
        }

        assert_eq!(
            [0, 1, 2].map(|ear| sound.loudest_since_last_asked(ear)),
            [0.25, 0.5, 0.0]
        );

        sound.is_silenced(1, true);

        let fell_silent = (0..100).any(|_| {
            next();
            sound.loudest_since_last_asked(1) < f32::EPSILON
        });

        assert!(fell_silent);

        next();
        next();

        assert_eq!(sound.loudest_since_last_asked(0), 0.25);

        sound.ends(Instant::now());
    }

    #[test]
    fn what_is_heard_while_it_rests_is_left_out_and_what_follows_goes_on_right_after() {
        let begun = Instant::now();
        let ms = Duration::from_millis;

        let mut desk = Desk {
            rests_since: Some(begun + ms(500)),
            ..Desk::default()
        };

        assert_eq!(desk.time_at(begun + ms(400), begun), ms(400));
        assert_eq!(desk.time_at(begun + ms(9000), begun), ms(500));

        desk.rests_since = None;
        desk.rested = ms(8500);

        assert_eq!(desk.time_at(begun + ms(9000), begun), ms(500));
        assert_eq!(desk.time_at(begun + ms(9250), begun), ms(750));
    }

    #[test]
    fn what_is_first_heard_late_lies_where_it_was_heard() {
        let mut kept = Kept::default();

        kept.hears(&[1.0; 20], 110, 0);

        assert_eq!(kept.samples.len(), 110 * CHANNELS);
        assert_eq!(kept.samples[199], 0.0);
        assert_eq!(kept.samples[200], 1.0);
    }

    #[test]
    fn silence_after_a_long_stall_is_never_made_for_the_whole_time() {
        const AN_HOUR: usize = 3600 * RATE;

        let mut kept = Kept::default();

        kept.hears(&[1.0; 20], AN_HOUR, 0);

        let (silence, heard) = kept
            .samples
            .make_contiguous()
            .split_at(WAITS_FOR_LATE_ONES * CHANNELS - 20);

        assert!(silence.iter().all(|sample| *sample == 0.0));
        assert_eq!(heard, [1.0; 20]);
        assert!(kept.samples.capacity() < 8 * WAITS_FOR_LATE_ONES * CHANNELS);
    }

    #[test]
    fn what_is_muted_fades_away_and_back_so_that_nothing_clicks() {
        let dial = Dial::default();
        let steepest = |samples: &[f32]| {
            samples
                .chunks(CHANNELS)
                .map(|frame| frame[0])
                .collect::<Vec<f32>>()
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0, f32::max)
        };

        for is_silent in [true, false] {
            let mut samples = [0.5; OF_A_PACKET * CHANNELS];

            dial.is_silent.store(is_silent, Ordering::Relaxed);
            dial.hears(&mut samples);

            let (first, last) = (samples[0], samples[samples.len() - 1]);

            assert_eq!(
                (first, last),
                if is_silent { (0.5, 0.0) } else { (0.0, 0.5) }
            );
            assert!(steepest(&samples) < 0.01);
        }
    }

    #[test]
    fn two_that_are_heard_at_once_are_laid_over_each_other_and_never_too_loud() {
        let samples = [0.75; OF_A_PACKET * CHANNELS];
        let dials = [Dial::default(), Dial::default()];
        let mut desk = Desk {
            kept: vec![Kept::default(), Kept::default()],
            ..Desk::default()
        };

        desk.kept[0].hears(&samples, OF_A_PACKET, 0);

        assert_eq!(desk.next(&dials)[7], 0.75);

        desk.kept[0].hears(&samples, 2 * OF_A_PACKET, OF_A_PACKET);
        desk.kept[1].hears(&samples, 2 * OF_A_PACKET, OF_A_PACKET);

        assert_eq!(desk.next(&dials)[7], 1.0);
        assert_eq!(desk.next(&dials)[7], 0.0);
        assert_eq!(desk.taken, 3 * OF_A_PACKET);
    }

    #[test]
    fn what_piles_up_after_a_stall_is_let_go_so_that_sound_and_picture_stay_together() {
        let mut kept = Kept::default();

        kept.hears(&vec![1.0; 3 * WAITS_FOR_LATE_ONES * CHANNELS], 0, 0);

        assert_eq!(kept.samples.len(), WAITS_FOR_LATE_ONES * CHANNELS);
    }
}
