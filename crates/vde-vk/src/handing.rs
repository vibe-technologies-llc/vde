use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};

use rustix::ioctl::{Setter, ioctl, opcode};

const IS_WRITTEN: u32 = 2;

#[repr(C)]
struct Drawn {
    how: u32,
    once: RawFd,
}

pub fn is_drawn_once(memory: BorrowedFd<'_>, done: impl AsFd) -> bool {
    const TAKES_A_FENCE: u32 = opcode::write::<Drawn>(b'b', 3);

    let drawn = Drawn {
        how: IS_WRITTEN,
        once: done.as_fd().as_raw_fd(),
    };

    unsafe { ioctl(memory, Setter::<TAKES_A_FENCE, Drawn>::new(drawn)) }.is_ok()
}

#[cfg(test)]
mod tests {
    use std::{fs::File, os::fd::AsFd};

    use super::is_drawn_once;

    #[test]
    fn what_is_no_memory_of_a_card_takes_no_fence() {
        let nothing = File::open("/dev/null").unwrap();

        assert!(!is_drawn_once(nothing.as_fd(), &nothing));
    }
}
