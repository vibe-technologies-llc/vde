use std::time::Duration;

const PARTS: [u32; 5] = [1, 2, 3, 4, 6];

#[derive(Clone, Copy, Debug)]
pub struct Tempo {
    at_most: u32,
    slowed: usize,
    usually: Duration,
}

impl Tempo {
    pub const fn of(at_most_a_second: u32) -> Self {
        Self {
            at_most: at_most_a_second,
            slowed: 0,
            usually: Duration::ZERO,
        }
    }

    pub fn fitting(at_most_a_second: u32, threads: usize) -> u32 {
        const MANY_THREADS: usize = 8;
        const ON_FEW_THREADS: u32 = 30;

        if threads < MANY_THREADS {
            at_most_a_second.min(ON_FEW_THREADS)
        } else {
            at_most_a_second
        }
    }

    pub const fn pictures_a_second(&self) -> u32 {
        let pictures = self.at_most / PARTS[self.slowed];

        if pictures == 0 { 1 } else { pictures }
    }

    pub fn took(&mut self, time: Duration) {
        const REMEMBERED: u32 = 16;
        const FULL_OF: f64 = 0.85;
        const ROOMY_AT: f64 = 0.6;

        self.usually = (self.usually * (REMEMBERED - 1) + time) / REMEMBERED;

        let busy = |part: usize| {
            self.usually.as_secs_f64() * f64::from(self.at_most) / f64::from(PARTS[part])
        };

        if busy(self.slowed) > FULL_OF && self.slowed + 1 < PARTS.len() {
            self.slowed += 1;
        } else if self.slowed > 0 && busy(self.slowed - 1) < ROOMY_AT {
            self.slowed -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Tempo;

    #[test]
    fn fewer_pictures_are_taken_while_coding_them_takes_too_long() {
        let mut tempo = Tempo::of(60);

        for _ in 0..200 {
            tempo.took(Duration::from_millis(25));
        }

        assert_eq!(tempo.pictures_a_second(), 30);

        for _ in 0..200 {
            tempo.took(Duration::from_millis(500));
        }

        assert_eq!(tempo.pictures_a_second(), 10);

        for _ in 0..200 {
            tempo.took(Duration::from_millis(2));
        }

        assert_eq!(tempo.pictures_a_second(), 60);
    }

    #[test]
    fn a_processor_with_few_threads_is_asked_for_half_as_many() {
        assert_eq!(Tempo::fitting(60, 4), 30);
        assert_eq!(Tempo::fitting(60, 16), 60);
        assert_eq!(Tempo::fitting(24, 2), 24);
    }
}
