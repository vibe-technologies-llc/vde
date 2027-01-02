use super::Pane;
use crate::searching::Found;

impl Pane {
    pub fn marks_no_matches(&mut self) {
        if let Some(shell) = self.shell() {
            shell.terminal().stop_searching();
            self.keeps_clear_of_the_find_row(false);
            self.is_touched = true;
        }
    }

    pub fn steps_over_matches(&mut self, steps: i32) -> Option<Found> {
        let mut terminal = self.shell()?.terminal();

        for _ in 0..steps.unsigned_abs() {
            terminal.next_match(steps > 0);
        }

        let found = Found::in_the(&terminal);

        drop(terminal);
        self.is_touched = true;
        Some(found)
    }
}
