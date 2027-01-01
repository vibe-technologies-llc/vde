use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use vde_core::Picture;
use vde_picture::{Call, Playing};

#[derive(Clone, Debug)]
pub struct Frame {
    pub of: u64,
    pub halvings: Arc<[Picture]>,
}

#[derive(Debug, Default)]
struct Wished {
    is_paused: bool,
    steps: u32,
    is_over: bool,
}

#[derive(Debug)]
pub struct Player {
    pub path: PathBuf,
    pub number: u64,
    pub frame: Option<Arc<[Picture]>>,
    wished: Arc<(Mutex<Wished>, Condvar)>,
    call: Call,
}

impl Player {
    pub fn of(path: PathBuf, number: u64, shows: impl Fn(Frame) -> bool + Send + 'static) -> Self {
        let wished = Arc::<(Mutex<Wished>, Condvar)>::default();
        let (heeded, played) = (Arc::clone(&wished), path.clone());
        let call = Call::default();
        let calls = call.clone();

        thread::spawn(move || play(&played, number, &calls, &heeded, &shows));

        Self {
            path,
            number,
            frame: None,
            wished,
            call,
        }
    }

    pub fn is_paused(&self) -> bool {
        self.wished.0.lock().is_paused
    }

    pub fn plays_or_pauses(&self) {
        let mut wished = self.wished.0.lock();

        wished.is_paused = !wished.is_paused;
        wished.steps = 0;
        drop(wished);
        self.wished.1.notify_all();
    }

    pub fn steps(&self) {
        let mut wished = self.wished.0.lock();

        wished.steps += u32::from(wished.is_paused);
        wished.is_paused = true;
        drop(wished);
        self.wished.1.notify_all();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.wished.0.lock().is_over = true;
        self.wished.1.notify_all();
        self.call.off();
    }
}

fn play(
    path: &Path,
    number: u64,
    call: &Call,
    wished: &(Mutex<Wished>, Condvar),
    shows: &impl Fn(Frame) -> bool,
) {
    const LATEST: Duration = Duration::from_millis(100);

    let Ok(Some(mut playing)) = Playing::open(path, true, call) else {
        return;
    };
    let mut due = Instant::now();

    let mut shown_at = due;

    while let Ok(Some(lasts)) = playing.advance() {
        let late = due.elapsed();
        let is_left_out = late > lasts && shown_at.elapsed() < LATEST;

        if !is_left_out {
            let Ok(halvings) = playing.frame() else {
                return;
            };

            if !is_reached(&mut due, wished) {
                return;
            }

            shown_at = Instant::now();

            if !shows(Frame {
                of: number,
                halvings: halvings.into(),
            }) {
                return;
            }
        }

        due = if late > LATEST {
            Instant::now()
        } else {
            due + lasts
        };
    }
}

fn is_reached(due: &mut Instant, (wished, changed): &(Mutex<Wished>, Condvar)) -> bool {
    let mut wished = wished.lock();

    loop {
        if wished.is_over {
            return false;
        }

        if wished.is_paused {
            if wished.steps > 0 {
                wished.steps -= 1;
                *due = Instant::now();
                return true;
            }

            changed.wait(&mut wished);
            *due = Instant::now();
        } else if changed.wait_until(&mut wished, *due).timed_out() {
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_core::{Lit, Written};

    use super::Player;
    use crate::scratch::Scratch;

    #[test]
    fn frames_of_sixteen_bits_keep_their_depth() {
        const SOON: Duration = Duration::from_secs(10);
        const GREYS: [u16; 2] = [30_000, 30_009];

        let scratch = Scratch::new("playing-deep");
        let path = scratch.deep_moving("moving.png", &GREYS);

        let (says, heard) = channel();
        let player = Player::of(path, 7, move |frame| says.send(frame).is_ok());

        let next = || {
            let level = heard.recv_timeout(SOON).unwrap().halvings[0].clone();

            assert!(matches!(level.written(), Written::InHalfFloats(_)));
            Lit::light_of(level.bytes.as_chunks().0[0])[0]
        };

        let (first, second, third) = (next(), next(), next());

        assert!(second > first);
        assert_eq!(first, third);

        drop(player);
    }

    #[test]
    fn frames_come_at_their_pace_until_paused_and_then_one_by_one() {
        const SOON: Duration = Duration::from_secs(10);
        const A_WHILE: Duration = Duration::from_millis(120);

        let scratch = Scratch::new("playing");
        let path = scratch.moving("moving.gif", 4);

        let (says, heard) = channel();
        let player = Player::of(path, 7, move |frame| says.send(frame).is_ok());

        let shade = |wait: Duration| {
            heard
                .recv_timeout(wait)
                .ok()
                .map(|frame| frame.halvings[0].bytes[0])
        };

        let seen: Vec<_> = (0..5).map(|_| shade(SOON).unwrap()).collect();

        assert_eq!(seen[0], seen[4]);
        assert!(seen[0] < seen[1] && seen[1] < seen[2] && seen[2] < seen[3]);

        player.plays_or_pauses();

        while shade(A_WHILE).is_some() {}

        assert!(player.is_paused());

        player.steps();

        assert!(shade(SOON).is_some());
        assert_eq!(shade(A_WHILE), None);

        player.plays_or_pauses();

        assert!(shade(SOON).is_some());

        drop(player);

        while shade(A_WHILE).is_some() {}
    }
}
