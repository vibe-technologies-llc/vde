use std::{collections::VecDeque, mem, sync::Arc};

use parking_lot::Mutex;
use rustix::io::Errno;
use vde_sftp::Answer;

const FIRST_AHEAD: u64 = 256 << 10;
const MOST_AHEAD: u64 = 4 << 20;
const SKIPPED_AT_MOST: u64 = 256 << 10;

#[derive(Debug)]
enum Got<T> {
    Coming(T),
    Came(Arc<Vec<u8>>),
    Failed(Errno),
}

#[derive(Debug)]
pub struct Piece<T> {
    pub offset: u64,
    pub length: u32,
    got: Mutex<Got<T>>,
}

#[derive(Debug)]
pub struct Ahead<T> {
    pieces: VecDeque<Arc<Piece<T>>>,
    asked_until: u64,
    reached: u64,
    window: u64,
    ends_at: Option<u64>,
}

impl<T> Piece<T> {
    pub fn data(&self, settle: impl FnOnce(T) -> Answer<Vec<u8>>) -> Answer<Arc<Vec<u8>>> {
        let mut got = self.got.lock();

        *got = match mem::replace(&mut *got, Got::Failed(Errno::IO)) {
            Got::Coming(asked) => match settle(asked) {
                Ok(data) => Got::Came(Arc::new(data)),
                Err(errno) => Got::Failed(errno),
            },
            settled => settled,
        };

        match &*got {
            Got::Came(data) => Ok(Arc::clone(data)),
            Got::Failed(errno) => Err(*errno),
            Got::Coming(_) => Err(Errno::IO),
        }
    }
}

impl<T> Ahead<T> {
    pub fn of_a_file(size: u64) -> Self {
        Self {
            pieces: VecDeque::new(),
            asked_until: 0,
            reached: 0,
            window: 0,
            ends_at: (size > 0).then_some(size),
        }
    }

    pub fn wants(
        &mut self,
        offset: u64,
        size: u32,
        piece: u32,
        mut ask: impl FnMut(u64, u32) -> T,
    ) -> Vec<Arc<Piece<T>>> {
        let end = offset.saturating_add(u64::from(size));
        let low = self
            .pieces
            .front()
            .map_or(self.asked_until, |piece| piece.offset);
        let is_past_the_end = self.ends_at.is_some_and(|ends_at| offset >= ends_at);

        let follows = offset >= low
            && offset <= self.asked_until.saturating_add(SKIPPED_AT_MOST)
            && !is_past_the_end;

        if !follows {
            self.forgets();
            self.asked_until = offset;
            self.reached = offset;

            if is_past_the_end {
                self.ends_at = None;
            }
        } else if end > self.reached && self.reached > 0 {
            self.window = (self.window * 2).clamp(FIRST_AHEAD, MOST_AHEAD);
        }

        let until = self
            .ends_at
            .map_or(u64::MAX, |ends_at| ends_at.max(end))
            .min(end.saturating_add(self.window));

        while self.asked_until < until {
            let length = if self.window == 0 {
                u64::from(piece).min(end - self.asked_until) as u32
            } else {
                piece
            };

            self.pieces.push_back(Arc::new(Piece {
                offset: self.asked_until,
                length,
                got: Mutex::new(Got::Coming(ask(self.asked_until, length))),
            }));
            self.asked_until += u64::from(length);
        }

        self.reached = self.reached.max(end);

        while self
            .pieces
            .front()
            .is_some_and(|first| first.offset + u64::from(first.length) + SKIPPED_AT_MOST <= offset)
        {
            self.pieces.pop_front();
        }

        self.pieces
            .iter()
            .filter(|piece| piece.offset < end && piece.offset + u64::from(piece.length) > offset)
            .cloned()
            .collect()
    }

    pub fn ends(&mut self, at: u64) {
        self.ends_at = Some(at);
    }

    pub fn forgets(&mut self) {
        self.pieces.clear();
        self.asked_until = 0;
        self.reached = 0;
        self.window = 0;
    }

    pub fn is_changed(&mut self) {
        self.forgets();
        self.ends_at = None;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use rustix::io::Errno;

    use super::{Ahead, MOST_AHEAD};

    const PIECE: u32 = 128 << 10;

    fn asked(ahead: &mut Ahead<u64>, offset: u64, size: u32) -> Vec<u64> {
        let asked = RefCell::new(Vec::new());

        ahead.wants(offset, size, PIECE, |offset, _| {
            asked.borrow_mut().push(offset);
            offset
        });
        asked.into_inner()
    }

    #[test]
    fn reading_in_order_asks_ever_further_ahead_up_to_a_bound() {
        let mut ahead = Ahead::of_a_file(1 << 30);
        let mut furthest = 0;

        for read in 0..200_u64 {
            let offset = read * u64::from(PIECE);
            let asked = asked(&mut ahead, offset, PIECE);

            furthest = asked.last().copied().unwrap_or(furthest);

            assert!(furthest <= offset + MOST_AHEAD + u64::from(PIECE), "{read}");

            if read > 8 {
                assert_eq!(asked.len(), 1, "{read}");
                assert!(furthest >= offset + MOST_AHEAD / 2, "{read}");
            }
        }
    }

    #[test]
    fn a_read_from_another_place_asks_for_no_more_than_it_wants() {
        let mut ahead = Ahead::of_a_file(1 << 30);

        assert_eq!(asked(&mut ahead, 0, 4096), [0]);
        assert_eq!(asked(&mut ahead, 500 << 20, 4096), [500 << 20]);
        assert_eq!(asked(&mut ahead, 3 << 20, 8192), [3 << 20]);
    }

    #[test]
    fn reads_that_overtake_each_other_still_count_as_being_in_order() {
        let mut ahead = Ahead::of_a_file(1 << 30);
        let size = PIECE;

        asked(&mut ahead, 0, size);
        asked(&mut ahead, u64::from(size) * 2, size);

        assert_eq!(asked(&mut ahead, u64::from(size), size), Vec::<u64>::new());
    }

    #[test]
    fn nothing_is_asked_beyond_the_end_until_a_read_starts_there() {
        let mut ahead = Ahead::of_a_file(u64::from(PIECE) * 2);

        asked(&mut ahead, 0, PIECE);

        assert_eq!(
            asked(&mut ahead, u64::from(PIECE), PIECE),
            [u64::from(PIECE)]
        );
        assert_eq!(
            asked(&mut ahead, u64::from(PIECE) * 2, PIECE),
            [u64::from(PIECE) * 2]
        );
    }

    #[test]
    fn a_piece_is_waited_for_once_however_often_it_is_read() {
        let mut ahead = Ahead::of_a_file(100);

        let pieces = ahead.wants(0, 100, PIECE, |_, _| ());

        assert_eq!(*pieces[0].data(|()| Ok(vec![1, 2])).unwrap(), [1, 2]);
        assert_eq!(*pieces[0].data(|()| Err(Errno::IO)).unwrap(), [1, 2]);
    }
}
