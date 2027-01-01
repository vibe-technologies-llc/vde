use vde_wayland::PointerButton;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stepping {
    Back,
    Forward,
}

#[derive(Clone, Debug)]
pub struct Visited<P> {
    before: Vec<P>,
    after: Vec<P>,
}

impl Stepping {
    #[must_use]
    pub const fn by(button: PointerButton) -> Option<Self> {
        match button {
            PointerButton::Back => Some(Self::Back),
            PointerButton::Forward => Some(Self::Forward),
            _ => None,
        }
    }
}

impl<P> Default for Visited<P> {
    fn default() -> Self {
        Self {
            before: Vec::new(),
            after: Vec::new(),
        }
    }
}

impl<P: PartialEq> Visited<P> {
    pub fn leaves(&mut self, page: P) {
        const REMEMBERED: usize = 100;

        if self.before.last() != Some(&page) {
            self.before.push(page);
        }

        if self.before.len() > REMEMBERED {
            self.before.remove(0);
        }

        self.after.clear();
    }

    pub fn steps(
        &mut self,
        stepping: Stepping,
        from: P,
        is_there: impl Fn(&P) -> bool,
    ) -> Option<P> {
        let (taken, left) = match stepping {
            Stepping::Back => (&mut self.before, &mut self.after),
            Stepping::Forward => (&mut self.after, &mut self.before),
        };

        while let Some(page) = taken.pop() {
            if page != from && is_there(&page) {
                left.push(from);
                return Some(page);
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Stepping, Visited};

    #[test]
    fn what_was_left_is_gone_back_to_and_forward_again() {
        let mut visited = Visited::default();

        visited.leaves("drives");
        visited.leaves("health");

        assert_eq!(visited.steps(Stepping::Forward, "log", |_| true), None);

        assert_eq!(
            visited.steps(Stepping::Back, "log", |_| true),
            Some("health")
        );
        assert_eq!(
            visited.steps(Stepping::Back, "health", |_| true),
            Some("drives")
        );
        assert_eq!(visited.steps(Stepping::Back, "drives", |_| true), None);

        assert_eq!(
            visited.steps(Stepping::Forward, "drives", |_| true),
            Some("health")
        );

        visited.leaves("health");

        assert_eq!(visited.steps(Stepping::Forward, "speed", |_| true), None);
    }

    #[test]
    fn a_page_that_is_gone_is_passed_over() {
        let mut visited = Visited::default();

        visited.leaves("drives");
        visited.leaves("a stick");

        assert_eq!(
            visited.steps(Stepping::Back, "health", |page| *page != "a stick"),
            Some("drives")
        );
    }
}
