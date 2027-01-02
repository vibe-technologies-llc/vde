use std::collections::VecDeque;

use rustix::io::Errno;
use vde_sftp::Answer;

const MOST_ON_THE_WAY: usize = 4 << 20;

#[derive(Debug)]
pub struct Behind<T> {
    sent: VecDeque<(usize, T)>,
    on_the_way: usize,
    failed: Option<Errno>,
}

impl<T> Default for Behind<T> {
    fn default() -> Self {
        Self {
            sent: VecDeque::new(),
            on_the_way: 0,
            failed: None,
        }
    }
}

impl<T> Behind<T> {
    pub fn takes(
        &mut self,
        length: usize,
        sent: T,
        is_answered: impl Fn(&T) -> bool,
        mut settle: impl FnMut(T) -> Answer<()>,
    ) {
        self.sent.push_back((length, sent));
        self.on_the_way += length;

        while self
            .sent
            .front()
            .is_some_and(|(_, sent)| self.on_the_way > MOST_ON_THE_WAY || is_answered(sent))
        {
            self.settles_the_first(&mut settle);
        }
    }

    pub fn drains(&mut self, mut settle: impl FnMut(T) -> Answer<()>) -> Answer<()> {
        while !self.sent.is_empty() {
            self.settles_the_first(&mut settle);
        }

        self.trouble()
    }

    pub fn trouble(&self) -> Answer<()> {
        self.failed.map_or(Ok(()), Err)
    }

    fn settles_the_first(&mut self, settle: &mut impl FnMut(T) -> Answer<()>) {
        let Some((length, sent)) = self.sent.pop_front() else {
            return;
        };

        self.on_the_way -= length;

        if let Err(errno) = settle(sent) {
            self.failed.get_or_insert(errno);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use rustix::io::Errno;

    use super::{Behind, MOST_ON_THE_WAY};

    #[test]
    fn writes_go_on_without_waiting_until_much_is_on_the_way() {
        let waited_for = RefCell::new(Vec::new());
        let mut behind = Behind::default();
        let piece = MOST_ON_THE_WAY / 4;

        for number in 0..6 {
            behind.takes(
                piece,
                number,
                |_| false,
                |number| {
                    waited_for.borrow_mut().push(number);
                    Ok(())
                },
            );
        }

        assert_eq!(*waited_for.borrow(), [0, 1]);
    }

    #[test]
    fn a_write_that_failed_is_told_of_at_every_flush_after_it() {
        let mut behind = Behind::default();
        let failing = |number| match number {
            1 => Err(Errno::NOSPC),
            2 => Err(Errno::IO),
            _ => Ok(()),
        };

        for number in 0..3 {
            behind.takes(1, number, |_| false, failing);
        }

        assert_eq!(behind.trouble(), Ok(()));
        assert_eq!(behind.drains(failing), Err(Errno::NOSPC));
        assert_eq!(behind.drains(failing), Err(Errno::NOSPC));
    }
}
