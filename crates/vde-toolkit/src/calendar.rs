use jiff::{ToSpan, civil::Date};
use vde_dates::Dates;

pub const A_WEEK: usize = 7;
pub const WEEKS: usize = 6;

pub fn days_of(month: Date, dates: &Dates) -> impl Iterator<Item = Date> + use<> {
    let first = month.first_of_month();
    let before = i64::from(dates.days_since_the_week_began(first));

    (0..(A_WEEK * WEEKS) as i64)
        .filter_map(move |day| first.checked_add((day - before).days()).ok())
}

pub fn months_between(from: Date, to: Date) -> i32 {
    let years = i32::from(to.year()) - i32::from(from.year());

    years * 12 + i32::from(to.month()) - i32::from(from.month())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use vde_dates::Dates;

    use super::{days_of, months_between};

    #[test]
    fn a_month_is_shown_in_whole_weeks_from_a_monday() {
        let dates = Dates::default();
        let days: Vec<_> = days_of(date(2026, 3, 1), &dates).collect();

        assert_eq!(days.len(), 42);
        assert_eq!(days[0], date(2026, 2, 23));
        assert_eq!(days[6], date(2026, 3, 1));
        assert_eq!(
            days_of(date(2026, 6, 1), &dates).next(),
            Some(date(2026, 6, 1))
        );
    }

    #[test]
    fn months_are_counted_over_the_end_of_a_year() {
        assert_eq!(months_between(date(2026, 12, 1), date(2027, 2, 28)), 2);
        assert_eq!(months_between(date(2026, 12, 31), date(2025, 11, 1)), -13);
    }
}
