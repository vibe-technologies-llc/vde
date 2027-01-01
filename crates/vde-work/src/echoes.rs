#[derive(Debug)]
pub struct Echoes<T>(Vec<T>);

impl<T> Default for Echoes<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: PartialEq> Echoes<T> {
    pub fn sent(&mut self, said: T) {
        const MOST_AWAITED: usize = 256;

        if self.0.len() == MOST_AWAITED {
            self.0.remove(0);
        }

        self.0.push(said);
    }

    pub fn is_older_than_what_was_said_last(&mut self, heard: &T) -> bool {
        match self.0.iter().rposition(|sent| sent == heard) {
            Some(at) => {
                self.0.drain(..=at);
                !self.0.is_empty()
            }

            None => {
                self.0.clear();
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Echoes;

    #[test]
    fn what_comes_back_of_what_was_said_earlier_does_not_undo_what_was_said_since() {
        let mut echoes = Echoes::default();

        for said in [110, 120, 130] {
            echoes.sent(said);
        }

        assert!(echoes.is_older_than_what_was_said_last(&110));
        assert!(echoes.is_older_than_what_was_said_last(&120));
        assert!(!echoes.is_older_than_what_was_said_last(&130));
        assert!(!echoes.is_older_than_what_was_said_last(&110));
    }

    #[test]
    fn what_somebody_else_said_counts_at_once() {
        let mut echoes = Echoes::default();

        echoes.sent(110);
        echoes.sent(120);

        assert!(!echoes.is_older_than_what_was_said_last(&90));
    }
}
