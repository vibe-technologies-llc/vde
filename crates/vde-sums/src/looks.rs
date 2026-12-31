use std::ops::RangeInclusive;

use crate::{
    parse::{Action, Constant, Operator, Step, parsed},
    ways::DecimalMark,
};

pub fn looks_like_a_sum(text: &str) -> bool {
    let text = text.trim();

    !is_a_time_or_a_date(text)
        && [DecimalMark::Point, DecimalMark::Comma]
            .into_iter()
            .find_map(|mark| parsed(text, mark, false).ok())
            .is_some_and(|steps| does_something(&steps))
}

fn is_a_time_or_a_date(text: &str) -> bool {
    is_a_time(text)
        || ['-', '/']
            .into_iter()
            .any(|between| is_a_date(text, between))
}

fn is_a_time(text: &str) -> bool {
    let mut parts = text.split(':');

    let hours = parts.next().is_some_and(|hours| is_digits(hours, 1..=2));
    let rest: Vec<&str> = parts.collect();

    hours && (1..=2).contains(&rest.len()) && rest.iter().all(|part| is_digits(part, 2..=2))
}

fn is_a_date(text: &str, between: char) -> bool {
    let parts: Vec<&str> = text.split(between).collect();
    let [first, month, last] = parts[..] else {
        return false;
    };

    let year_first = is_digits(first, 4..=4) && is_digits(last, 1..=2);
    let year_last = is_digits(first, 1..=2) && is_digits(last, 4..=4);

    is_digits(month, 1..=2) && (year_first || year_last)
}

fn is_digits(part: &str, length: RangeInclusive<usize>) -> bool {
    length.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
}

fn does_something(steps: &[Step]) -> bool {
    let has_a_unit = steps
        .iter()
        .any(|step| matches!(step.action, Action::Unit(_)));

    let is_a_bare_e = |index: usize| {
        index
            .checked_sub(1)
            .is_some_and(|before| matches!(steps[before].action, Action::Constant(Constant::E)))
    };

    steps
        .iter()
        .enumerate()
        .any(|(index, step)| match step.action {
            Action::Binary(Operator::Implied) => !is_a_bare_e(index),
            Action::Binary(_) | Action::Call(..) | Action::Factorial | Action::Not => true,
            Action::Convert(_) => has_a_unit,
            Action::Number(_)
            | Action::Constant(_)
            | Action::Unit(_)
            | Action::Join
            | Action::Negate
            | Action::Percent => false,
        })
}
