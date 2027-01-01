use std::rc::Rc;

use jiff::{ToSpan, civil::Date};
use vde_dates::Dates;
use vde_toolkit::Element;

use crate::Message;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calendar {
    months_from_now: i32,
}

impl Calendar {
    pub fn turn(&mut self, months: i32) {
        const FURTHEST: i32 = 12 * 200;

        self.months_from_now = (self.months_from_now + months).clamp(-FURTHEST, FURTHEST);
    }

    pub fn come_back(&mut self) {
        self.months_from_now = 0;
    }

    pub fn view(self, today: Date, dates: Dates) -> Element<Message> {
        Element::calendar(vde_toolkit::Calendar {
            key: "calendar".to_owned(),
            month: self.first_of_the_month(today),
            today,
            chosen: None,
            dates,
            turned: Rc::new(Message::TurnTheCalendar),
            picked: None,
            entered: None,
        })
    }

    fn first_of_the_month(self, today: Date) -> Date {
        let first = today.first_of_month();

        first
            .checked_add(self.months_from_now.months())
            .unwrap_or(first)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::Calendar;

    #[test]
    fn turning_the_calendar_goes_over_the_end_of_a_year() {
        let today = date(2026, 12, 31);
        let mut calendar = Calendar::default();

        calendar.turn(2);

        assert_eq!(calendar.first_of_the_month(today), date(2027, 2, 1));

        calendar.turn(-15);

        assert_eq!(calendar.first_of_the_month(today), date(2025, 11, 1));

        calendar.come_back();

        assert_eq!(calendar.first_of_the_month(today), date(2026, 12, 1));
    }
}
