use std::time::{SystemTime, UNIX_EPOCH};

use crate::words;

pub fn changed_ago(changed: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs().cast_signed());

    if changed <= 0 {
        return String::new();
    }

    told_after((now - changed).max(0).unsigned_abs())
}

fn told_after(seconds: u64) -> String {
    const HOUR: u64 = 3600;
    const DAY: u64 = 24 * HOUR;
    const MONTH: u64 = 30 * DAY;
    const YEAR: u64 = 365 * DAY;

    match seconds {
        0..HOUR => words::changed_just_now().to_owned(),
        HOUR..DAY => words::changed_hours_ago(seconds / HOUR),
        DAY..MONTH => words::changed_days_ago(seconds / DAY),
        MONTH..YEAR => words::changed_months_ago(seconds / MONTH),
        YEAR.. => words::changed_years_ago(seconds / YEAR),
    }
}

#[cfg(test)]
mod tests {
    use super::{changed_ago, told_after};

    #[test]
    fn a_change_is_told_in_the_largest_unit_that_fits() {
        const DAY: u64 = 24 * 3600;

        assert_eq!(told_after(40), "Changed just now");
        assert_eq!(told_after(3 * 3600), "Changed 3 hours ago");
        assert_eq!(told_after(DAY), "Changed 1 day ago");
        assert_eq!(told_after(2 * DAY + 5), "Changed 2 days ago");
        assert_eq!(told_after(70 * DAY), "Changed 2 months ago");
        assert_eq!(told_after(800 * DAY), "Changed 2 years ago");
    }

    #[test]
    fn nothing_is_said_where_the_time_is_not_known() {
        assert_eq!(changed_ago(0), "");
    }
}
