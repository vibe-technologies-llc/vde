use parking_lot::Mutex;

pub struct Sleeps<S>(Mutex<Kept<S>>);

enum Kept<S> {
    Uncovered(Option<S>),
    Covered,
}

impl<S> Default for Sleeps<S> {
    fn default() -> Self {
        Self(Mutex::new(Kept::Uncovered(None)))
    }
}

impl<S> Sleeps<S> {
    pub fn holds_up_until_covered(&self, sleep: S) {
        if let Kept::Uncovered(held) = &mut *self.0.lock() {
            *held = Some(sleep);
        }
    }

    pub fn are_covered(&self) {
        *self.0.lock() = Kept::Covered;
    }

    pub fn are_uncovered(&self) {
        *self.0.lock() = Kept::Uncovered(None);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Sleeps;

    fn a_sleep() -> (Arc<()>, impl Fn() -> bool) {
        let sleep = Arc::new(());
        let watched = Arc::downgrade(&sleep);

        (sleep, move || watched.strong_count() > 0)
    }

    #[test]
    fn a_sleep_is_held_up_until_the_screens_are_covered() {
        let sleeps = Sleeps::default();
        let (sleep, is_held_up) = a_sleep();

        sleeps.holds_up_until_covered(sleep);

        assert!(is_held_up());

        sleeps.are_covered();

        assert!(!is_held_up());
    }

    #[test]
    fn a_sleep_that_comes_as_the_screens_are_covered_is_let_go() {
        let sleeps = Sleeps::default();
        let (sleep, is_held_up) = a_sleep();

        sleeps.are_covered();
        sleeps.holds_up_until_covered(sleep);

        assert!(!is_held_up());
    }

    #[test]
    fn a_sleep_after_the_lock_has_opened_is_held_up_again() {
        let sleeps = Sleeps::default();
        let (sleep, is_held_up) = a_sleep();

        sleeps.are_covered();
        sleeps.are_uncovered();
        sleeps.holds_up_until_covered(sleep);

        assert!(is_held_up());
    }
}
