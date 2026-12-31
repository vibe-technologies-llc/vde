use std::f64::consts::TAU;

use crate::{
    number::{Number, Reckoned, Snag},
    ratio::Ratio,
    units::Unit,
    ways::{Angles, Ways},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Function {
    Sqrt,
    Cbrt,
    Root,
    Abs,
    Round,
    Floor,
    Ceil,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Ln,
    Log,
    Log2,
    Exp,
    Min,
    Max,
    Gcd,
    Lcm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Takes {
    One,
    Two,
    Many,
}

impl Function {
    pub const NAMES: [(&str, Self); 24] = [
        ("sqrt", Self::Sqrt),
        ("cbrt", Self::Cbrt),
        ("root", Self::Root),
        ("abs", Self::Abs),
        ("round", Self::Round),
        ("floor", Self::Floor),
        ("ceil", Self::Ceil),
        ("sin", Self::Sin),
        ("cos", Self::Cos),
        ("tan", Self::Tan),
        ("asin", Self::Asin),
        ("acos", Self::Acos),
        ("atan", Self::Atan),
        ("sinh", Self::Sinh),
        ("cosh", Self::Cosh),
        ("tanh", Self::Tanh),
        ("ln", Self::Ln),
        ("log", Self::Log),
        ("log2", Self::Log2),
        ("exp", Self::Exp),
        ("min", Self::Min),
        ("max", Self::Max),
        ("gcd", Self::Gcd),
        ("lcm", Self::Lcm),
    ];

    pub fn named(word: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(word))
            .map(|(_, function)| *function)
    }

    pub fn takes(self) -> Takes {
        match self {
            Self::Root => Takes::Two,
            Self::Min | Self::Max | Self::Gcd | Self::Lcm => Takes::Many,
            _ => Takes::One,
        }
    }
}

pub(crate) fn of_one(function: Function, number: &Number, ways: &Ways) -> Reckoned {
    match function {
        Function::Sqrt => number.rooted(&Number::whole(2)),
        Function::Cbrt => number.rooted(&Number::whole(3)),
        Function::Abs => Ok(number.magnitude()),
        Function::Round => number.rounded(),
        Function::Floor => number.floored(),
        Function::Ceil => number.ceiled(),
        Function::Asin | Function::Acos | Function::Atan => arc(function, number, ways.angles),
        Function::Sinh => Number::near(number.to_f64().sinh()),
        Function::Cosh => Number::near(number.to_f64().cosh()),
        Function::Tanh => Number::near(number.to_f64().tanh()),
        Function::Ln => logarithm(number, f64::ln, None),
        Function::Log => logarithm(number, f64::log10, Some(10)),
        Function::Log2 => logarithm(number, f64::log2, Some(2)),
        Function::Exp => Number::near(number.to_f64().exp()),
        Function::Sin | Function::Cos | Function::Tan => match ways.angles {
            Angles::Degrees => turned(function, &number.divided(&Number::whole(360))?),
            Angles::Radians => of_radians(function, number.to_f64()),
        },
        Function::Gcd => number.common_divisor(number),
        Function::Lcm => number.common_multiple(number),
        Function::Root | Function::Min | Function::Max => Ok(number.clone()),
    }
}

pub(crate) fn of_an_angle(function: Function, amount: &Number, unit: &Unit) -> Reckoned {
    match amount.times(&unit.factor())? {
        turns @ Number::Exact(_) => turned(function, &turns),
        Number::Near(turns) => of_radians(function, turns * TAU),
    }
}

fn turned(function: Function, turns: &Number) -> Reckoned {
    let Number::Exact(exact) = turns else {
        return of_radians(function, turns.to_f64() * TAU);
    };

    let within = exact.minus(&exact.floored());
    let degrees = within.times(&Ratio::whole(360));

    let found = degrees
        .to_i64()
        .and_then(|degrees| known_at(function, degrees));

    match found {
        Some(Some((top, bottom))) => {
            let magnitude = Number::fraction(top.unsigned_abs().into(), bottom);

            Ok(if top < 0 {
                magnitude.negated()
            } else {
                magnitude
            })
        }

        Some(None) => Err(Snag::Undefined),
        None => of_radians(function, within.to_f64() * TAU),
    }
}

fn known_at(function: Function, degrees: i64) -> Option<Option<(i8, u128)>> {
    let sine = |degrees: i64| match degrees.rem_euclid(360) {
        0 | 180 => Some((0, 1)),
        30 | 150 => Some((1, 2)),
        90 => Some((1, 1)),
        210 | 330 => Some((-1, 2)),
        270 => Some((-1, 1)),
        _ => None,
    };

    match function {
        Function::Sin => sine(degrees).map(Some),
        Function::Cos => sine(degrees + 90).map(Some),
        _ => match degrees.rem_euclid(180) {
            0 => Some(Some((0, 1))),
            45 => Some(Some((1, 1))),
            90 => Some(None),
            135 => Some(Some((-1, 1))),
            _ => None,
        },
    }
}

fn of_radians(function: Function, angle: f64) -> Reckoned {
    const NOISE: f64 = 1e-15;

    let nothing = angle.abs().max(1.0) * NOISE;
    let settled = |value: f64| {
        if value.abs() < nothing { 0.0 } else { value }
    };

    match function {
        Function::Sin => Number::near(settled(angle.sin())),
        Function::Cos => Number::near(settled(angle.cos())),
        _ if settled(angle.cos()) == 0.0 => Err(Snag::Undefined),
        _ => Number::near(settled(angle.tan())),
    }
}

fn arc(function: Function, number: &Number, angles: Angles) -> Reckoned {
    if angles == Angles::Degrees
        && let Some(degrees) = known_arc(function, number)
    {
        return Ok(degrees);
    }

    let ratio = number.to_f64();
    let radians = match function {
        Function::Asin => ratio.asin(),
        Function::Acos => ratio.acos(),
        _ => ratio.atan(),
    };

    Number::near(match angles {
        Angles::Degrees => radians.to_degrees(),
        Angles::Radians => radians,
    })
}

fn known_arc(function: Function, number: &Number) -> Option<Number> {
    let Number::Exact(ratio) = number else {
        return None;
    };

    let twice = ratio.times(&Ratio::whole(2)).to_i64()?;
    let degrees: i64 = match (function, twice) {
        (Function::Asin, -2) => -90,
        (Function::Asin, -1) => -30,
        (Function::Asin, 0) => 0,
        (Function::Asin, 1) => 30,
        (Function::Asin, 2) => 90,
        (Function::Acos, -2) => 180,
        (Function::Acos, -1) => 120,
        (Function::Acos, 0) => 90,
        (Function::Acos, 1) => 60,
        (Function::Acos, 2) => 0,
        (Function::Atan, -2) => -45,
        (Function::Atan, 0) => 0,
        (Function::Atan, 2) => 45,
        _ => return None,
    };

    let magnitude = Number::whole(degrees.unsigned_abs().into());

    Some(if degrees < 0 {
        magnitude.negated()
    } else {
        magnitude
    })
}

fn logarithm(number: &Number, nearly: fn(f64) -> f64, base: Option<u128>) -> Reckoned {
    if number.is_zero() || number.is_negative() {
        return Err(Snag::Undefined);
    }

    let near = match number {
        Number::Exact(ratio) if ratio.to_f64().is_infinite() || ratio.to_f64() == 0.0 => {
            return Err(Snag::OutOfRange);
        }

        _ => nearly(number.to_f64()),
    };

    if let Some(base) = base {
        let guess = Number::Exact(Ratio::from_integral(near.round()));

        if Number::whole(base).raised(&guess).as_ref() == Ok(number) {
            return Ok(guess);
        }
    }

    Number::near(near)
}
