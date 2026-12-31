use std::ops::Range;

use crate::{
    functions::{Function, of_an_angle, of_one},
    number::{Bitwise, Number, Reckoned, Snag},
    parse::{Action, Operator, Step, begins_a_word, parsed},
    trouble::{Result, Trouble},
    units::{Kind, Unit, begins_a_name, named, of_factor},
    ways::{Ways, Word},
    write::{Answer, answered},
};

struct Value {
    number: Number,
    unit: Option<&'static Unit>,
    is_percent: bool,
    at: Range<usize>,
}

struct Reckoner {
    ways: Ways,
    stack: Vec<Value>,
    work: u64,
}

impl Value {
    fn plain(number: Number, at: Range<usize>) -> Self {
        Self {
            number,
            unit: None,
            is_percent: false,
            at,
        }
    }

    fn kind(&self) -> Option<Kind> {
        self.unit.map(|unit| unit.kind)
    }

    fn without_unit(&self) -> Result<&Number> {
        match self.unit {
            Some(unit) => Err(Trouble::NotPlain {
                at: self.at.clone(),
                kind: unit.kind,
            }),
            None => Ok(&self.number),
        }
    }
}

impl Reckoner {
    fn pop(&mut self, at: &Range<usize>) -> Result<Value> {
        self.stack
            .pop()
            .ok_or_else(|| Trouble::MissingNumber { at: at.clone() })
    }

    fn spend(
        &mut self,
        left: &Number,
        right: &Number,
        divides: bool,
        at: &Range<usize>,
    ) -> Result<()> {
        const PER_DIVIDING: u64 = 32;

        let limbs = left.limbs() + right.limbs();
        let is_dividing = divides || left.is_fraction() || right.is_fraction();

        self.charge(
            limbs * limbs * if is_dividing { PER_DIVIDING } else { 1 },
            at,
        )
    }

    fn charge(&mut self, cost: u64, at: &Range<usize>) -> Result<()> {
        const MOST_WORK: u64 = 32_000_000;

        self.work = self.work.saturating_add(cost);

        if self.work > MOST_WORK {
            Err(Trouble::TooMuchWork { at: at.clone() })
        } else {
            Ok(())
        }
    }

    fn take(&mut self, step: Step) -> Result<()> {
        let Step { action, at } = step;

        if let Some(word) = self.ways.word {
            fits(&action, &at, word)?;
        }

        let value = match action {
            Action::Number(number) => Value::plain(number, at),
            Action::Constant(constant) => Value::plain(Number::Near(constant.value()), at),

            Action::Unit(unit) => {
                let value = self.pop(&at)?;
                let span = value.at.start..at.end;

                if value.unit.is_some() {
                    return Err(Trouble::MixedKinds {
                        at: span,
                        left: value.kind(),
                        right: Some(unit.kind),
                    });
                }

                Value {
                    unit: Some(unit),
                    is_percent: false,
                    at: span,
                    ..value
                }
            }

            Action::Join => {
                let right = self.pop(&at)?;
                let left = self.pop(&at)?;

                self.added(left, right, false)?
            }

            Action::Negate => {
                let value = self.pop(&at)?;

                Value {
                    number: value.number.negated(),
                    at: at.start..value.at.end,
                    ..value
                }
            }

            Action::Not => {
                let value = self.pop(&at)?;
                let span = at.start..value.at.end;

                let inverted = value
                    .without_unit()?
                    .inverted()
                    .map_err(|snag| snag.at(value.at.clone()))?;

                Value::plain(inverted, span)
            }

            Action::Percent => {
                let value = self.pop(&at)?;
                let span = value.at.start..at.end;

                self.spend(&value.number, &Number::whole(100), true, &span)?;

                let share = value
                    .number
                    .divided(&Number::whole(100))
                    .map_err(|snag| snag.at(span.clone()))?;

                Value {
                    number: share,
                    is_percent: true,
                    at: span,
                    ..value
                }
            }

            Action::Factorial => {
                let value = self.pop(&at)?;
                let span = value.at.start..at.end;

                let product = value
                    .without_unit()?
                    .factorial()
                    .map_err(|snag| snag.at(span.clone()))?;

                self.charge(product.limbs().pow(2), &span)?;

                Value::plain(product, span)
            }

            Action::Binary(operator) => {
                let right = self.pop(&at)?;
                let left = self.pop(&at)?;

                self.joined(operator, left, right)?
            }

            Action::Call(function, given) => {
                let from = self.stack.len().saturating_sub(given);
                let arguments = self.stack.split_off(from);

                self.called(function, arguments, at)?
            }

            Action::Convert(target) => {
                let value = self.pop(&at)?;
                let span = value.at.start..at.end;

                let unit = value
                    .unit
                    .filter(|unit| unit.kind == target.kind)
                    .ok_or_else(|| Trouble::MixedKinds {
                        at: span.clone(),
                        left: value.kind(),
                        right: Some(target.kind),
                    })?;
                let amount = unit
                    .converted(&value.number, target)
                    .map_err(|snag| snag.at(span.clone()))?;

                Value {
                    number: amount,
                    unit: Some(target),
                    is_percent: false,
                    at: span,
                }
            }
        };

        let value = match self.ways.word {
            Some(word) => Value {
                number: wrapped(&value.number, word).map_err(|snag| snag.at(value.at.clone()))?,
                ..value
            },
            None => value,
        };

        self.stack.push(value);

        Ok(())
    }

    fn added(&mut self, left: Value, right: Value, subtracts: bool) -> Result<Value> {
        let at = left.at.start..right.at.end;
        let of_the_left = right.is_percent && !left.is_percent && right.unit.is_none();

        self.spend(&left.number, &right.number, false, &at)?;

        let number = if of_the_left {
            let share = if subtracts {
                right.number.negated()
            } else {
                right.number.clone()
            };

            Number::whole(1)
                .plus(&share)
                .and_then(|factor| left.number.times(&factor))
        } else {
            let amount = match (left.unit, right.unit) {
                (None, None) => Ok(right.number.clone()),

                (Some(ours), Some(theirs)) if ours.kind == theirs.kind => {
                    theirs.difference(&right.number, ours)
                }

                _ => {
                    return Err(Trouble::MixedKinds {
                        at,
                        left: left.kind(),
                        right: right.kind(),
                    });
                }
            };

            amount.and_then(|amount| {
                if subtracts {
                    left.number.minus(&amount)
                } else {
                    left.number.plus(&amount)
                }
            })
        };

        Ok(Value {
            number: number.map_err(|snag| snag.at(at.clone()))?,
            unit: left.unit,
            is_percent: left.is_percent && right.is_percent,
            at,
        })
    }

    fn joined(&mut self, operator: Operator, left: Value, right: Value) -> Result<Value> {
        let at = left.at.start..right.at.end;

        match operator {
            Operator::Plus => self.added(left, right, false),
            Operator::Minus => self.added(left, right, true),
            Operator::Times | Operator::Implied => self.multiplied(left, right),
            Operator::Of if left.is_percent => self.multiplied(left, right),
            Operator::Of => Err(Trouble::NotAShare { at: left.at }),
            Operator::Divide => self.divided(left, right),
            Operator::Power => self.raised(left, right),

            Operator::Modulo => {
                self.spend(&left.number, &right.number, true, &at)?;

                let divisor = match (left.unit, right.unit) {
                    (None, None) => Ok(right.number.clone()),

                    (Some(ours), Some(theirs)) if ours.kind == theirs.kind => {
                        theirs.difference(&right.number, ours)
                    }

                    _ => {
                        return Err(Trouble::MixedKinds {
                            at,
                            left: left.kind(),
                            right: right.kind(),
                        });
                    }
                };

                let rest = divisor
                    .and_then(|divisor| left.number.remainder(&divisor))
                    .map_err(|snag| snag.at(right.at.clone()))?;

                Ok(Value {
                    unit: left.unit,
                    ..Value::plain(rest, at)
                })
            }

            Operator::And | Operator::Or | Operator::Xor | Operator::Up | Operator::Down => {
                let (ours, theirs) = (left.without_unit()?, right.without_unit()?);

                self.spend(ours, theirs, operator == Operator::Down, &at)?;

                let number = match operator {
                    Operator::And => ours.bitwise(Bitwise::And, theirs),
                    Operator::Or => ours.bitwise(Bitwise::Or, theirs),
                    Operator::Xor => ours.bitwise(Bitwise::Xor, theirs),
                    Operator::Up => ours.shifted_up(theirs),
                    _ => ours.shifted_down(theirs),
                };

                Ok(Value::plain(
                    number.map_err(|snag| snag.at(at.clone()))?,
                    at,
                ))
            }
        }
    }

    fn multiplied(&mut self, left: Value, right: Value) -> Result<Value> {
        let at = left.at.start..right.at.end;

        self.spend(&left.number, &right.number, false, &at)?;

        match (left.unit, right.unit) {
            (Some(ours), Some(theirs)) => {
                let kind = match (ours.kind, theirs.kind) {
                    (Kind::Length, Kind::Length) => Kind::Area,
                    (Kind::Length, Kind::Area) | (Kind::Area, Kind::Length) => Kind::Volume,
                    (Kind::Speed, Kind::Time) | (Kind::Time, Kind::Speed) => Kind::Length,
                    (Kind::Power, Kind::Time) | (Kind::Time, Kind::Power) => Kind::Energy,

                    _ => {
                        return Err(Trouble::NoSuchKind {
                            at,
                            left: left.kind(),
                            right: right.kind(),
                        });
                    }
                };

                combined(kind, (&left, ours), (&right, theirs), Number::times, at)
            }

            (ours, theirs) => {
                let product = left
                    .number
                    .times(&right.number)
                    .map_err(|snag| snag.at(at.clone()))?;

                Ok(Value {
                    unit: ours.or(theirs),
                    ..Value::plain(product, at)
                })
            }
        }
    }

    fn divided(&mut self, left: Value, right: Value) -> Result<Value> {
        let at = left.at.start..right.at.end;
        let no_such_kind = Trouble::NoSuchKind {
            at: at.clone(),
            left: left.kind(),
            right: right.kind(),
        };

        self.spend(&left.number, &right.number, true, &at)?;

        if right.number.is_zero() {
            return Err(Trouble::DividedByZero { at: right.at });
        }

        let quotient = match (left.unit, right.unit) {
            (Some(ours), Some(theirs)) => {
                let kind = match (ours.kind, theirs.kind) {
                    (Kind::Temperature, _) => return Err(no_such_kind),

                    (first, second) if first == second => {
                        let share = theirs
                            .difference(&right.number, ours)
                            .and_then(|divisor| left.number.divided(&divisor))
                            .map_err(|snag| snag.at(at.clone()))?;

                        return Ok(Value::plain(share, at));
                    }

                    (Kind::Length, Kind::Time) => Kind::Speed,
                    (Kind::Length, Kind::Speed) | (Kind::Energy, Kind::Power) => Kind::Time,
                    (Kind::Energy, Kind::Time) => Kind::Power,
                    (Kind::Area, Kind::Length) | (Kind::Volume, Kind::Area) => Kind::Length,
                    _ => return Err(no_such_kind),
                };

                return combined(kind, (&left, ours), (&right, theirs), Number::divided, at);
            }

            (None, Some(_)) => return Err(no_such_kind),
            _ if self.ways.word.is_some() => truncated(&left.number, &right.number),
            _ => left.number.divided(&right.number),
        };

        Ok(Value {
            unit: left.unit,
            ..Value::plain(quotient.map_err(|snag| snag.at(at.clone()))?, at)
        })
    }

    fn raised(&mut self, left: Value, right: Value) -> Result<Value> {
        let at = left.at.start..right.at.end;
        let exponent = right.without_unit()?;

        self.spend(&left.number, exponent, false, &at)?;

        let unit = match left.unit {
            None => None,
            Some(unit) if *exponent == Number::whole(1) => Some(unit),

            Some(unit) => {
                let kind = if unit.kind == Kind::Length && *exponent == Number::whole(2) {
                    Some(Kind::Area)
                } else if unit.kind == Kind::Length && *exponent == Number::whole(3) {
                    Some(Kind::Volume)
                } else {
                    None
                };

                let factor = unit
                    .factor()
                    .raised(exponent)
                    .map_err(|snag| snag.at(at.clone()))?;

                Some(
                    kind.and_then(|kind| of_factor(kind, &factor))
                        .filter(|raised| raised.factor() == factor)
                        .ok_or_else(|| Trouble::NoSuchKind {
                            at: at.clone(),
                            left: left.kind(),
                            right: None,
                        })?,
                )
            }
        };

        let power = left
            .number
            .raised(exponent)
            .map_err(|snag| snag.at(at.clone()))?;

        self.charge(power.limbs().pow(2), &at)?;

        Ok(Value {
            unit,
            ..Value::plain(power, at)
        })
    }

    fn called(
        &mut self,
        function: Function,
        arguments: Vec<Value>,
        at: Range<usize>,
    ) -> Result<Value> {
        let mut arguments = arguments.into_iter();

        let mut result = arguments
            .next()
            .ok_or_else(|| Trouble::MissingNumber { at: at.clone() })?;

        self.spend(&result.number, &result.number, false, &at)?;

        let snagged = |snag: Snag| snag.at(at.clone());

        let (number, unit) = match function {
            Function::Min | Function::Max => {
                for next in arguments {
                    let amount = match (result.unit, next.unit) {
                        (None, None) => next.number.clone(),

                        (Some(ours), Some(theirs)) if ours.kind == theirs.kind => {
                            theirs.converted(&next.number, ours).map_err(snagged)?
                        }

                        _ => {
                            return Err(Trouble::MixedKinds {
                                at: at.clone(),
                                left: result.kind(),
                                right: next.kind(),
                            });
                        }
                    };

                    self.spend(&result.number, &amount, false, &at)?;

                    let is_smaller = amount.compare(&result.number).is_lt();

                    if is_smaller == (function == Function::Min) {
                        result.number = amount;
                    }
                }

                (result.number, result.unit)
            }

            Function::Gcd | Function::Lcm => {
                let together: fn(&Number, &Number) -> Reckoned = if function == Function::Gcd {
                    Number::common_divisor
                } else {
                    Number::common_multiple
                };

                let mut number =
                    of_one(function, result.without_unit()?, &self.ways).map_err(snagged)?;

                for next in arguments {
                    let next = next.without_unit()?;

                    self.spend(&number, next, true, &at)?;
                    number = together(&number, next).map_err(snagged)?;
                }

                (number, None)
            }

            Function::Root => {
                let number = arguments
                    .next()
                    .ok_or_else(|| Trouble::MissingNumber { at: at.clone() })?;

                let root = number
                    .without_unit()?
                    .rooted(result.without_unit()?)
                    .map_err(snagged)?;

                (root, None)
            }

            Function::Abs | Function::Round | Function::Floor | Function::Ceil => (
                of_one(function, &result.number, &self.ways).map_err(snagged)?,
                result.unit,
            ),

            Function::Sin | Function::Cos | Function::Tan if result.kind() == Some(Kind::Angle) => {
                let number = match result.unit {
                    Some(unit) => of_an_angle(function, &result.number, unit),
                    None => of_one(function, &result.number, &self.ways),
                };

                (number.map_err(snagged)?, None)
            }

            _ => (
                of_one(function, result.without_unit()?, &self.ways).map_err(snagged)?,
                None,
            ),
        };

        Ok(Value {
            unit,
            ..Value::plain(number, at)
        })
    }
}

pub fn reckoned(text: &str, ways: &Ways) -> Result<Answer> {
    let steps = parsed(text, ways.decimal_mark, ways.word.is_some())?;
    let value = valued(steps, ways, text.len())?;

    let pattern = match ways.word {
        Some(word) => {
            Some(pattern_of(&value.number, word).map_err(|snag| snag.at(value.at.clone()))?)
        }

        None => None,
    };

    Ok(answered(&value.number, value.unit, pattern, ways))
}

pub fn converted(amount: &str, from: &str, to: &str, ways: &Ways) -> Result<Answer> {
    let steps = parsed(amount, ways.decimal_mark, false)?;
    let value = valued(steps, ways, amount.len())?;

    let unit_named = |name: &str| {
        named(name).ok_or(Trouble::UnknownWord {
            at: amount.len()..amount.len(),
        })
    };
    let (from, to) = (unit_named(from)?, unit_named(to)?);

    let number = value.without_unit()?;
    let mismatched = Trouble::MixedKinds {
        at: value.at.clone(),
        left: Some(from.kind),
        right: Some(to.kind),
    };

    if from.kind != to.kind {
        return Err(mismatched);
    }

    let number = from
        .converted(number, to)
        .map_err(|snag| snag.at(value.at.clone()))?;

    Ok(answered(&number, Some(to), None, ways))
}

pub fn is_unfinished(text: &str, trouble: &Trouble) -> bool {
    let end = text.trim_end().len();

    match trouble {
        Trouble::Empty { .. } => true,
        Trouble::MissingNumber { at } | Trouble::MissingUnit { at } => at.start >= end,
        Trouble::Arguments { wanted, found, .. } => found < wanted && !text[..end].ends_with(')'),

        Trouble::UnknownWord { at } | Trouble::Digits { at } if at.end >= end => {
            let word = &text[at.start..end.max(at.start)];
            let is_a_prefix_of_digits = ["0x", "0b", "0o"]
                .iter()
                .any(|prefix| word.eq_ignore_ascii_case(prefix));

            is_a_prefix_of_digits
                || matches!(trouble, Trouble::UnknownWord { .. })
                    && (begins_a_word(word) || begins_a_name(word))
        }

        _ => false,
    }
}

fn valued(steps: Vec<Step>, ways: &Ways, length: usize) -> Result<Value> {
    let mut reckoner = Reckoner {
        ways: *ways,
        stack: Vec::new(),
        work: 0,
    };

    for step in steps {
        reckoner.take(step)?;
    }

    reckoner.pop(&(0..length))
}

fn fits(action: &Action, at: &Range<usize>, word: Word) -> Result<()> {
    match action {
        Action::Number(number) => {
            let whole = number.exact_whole().map_err(|snag| snag.at(at.clone()))?;

            if whole.bits() > u64::from(word.bits) {
                Err(Trouble::TooWide {
                    at: at.clone(),
                    bits: word.bits,
                })
            } else {
                Ok(())
            }
        }

        Action::Unit(_) | Action::Convert(_) => Err(Trouble::Unexpected { at: at.clone() }),
        _ => Ok(()),
    }
}

fn pattern_of(number: &Number, word: Word) -> std::result::Result<u64, Snag> {
    let low = number.bitwise(Bitwise::And, &Number::whole(word.mask().into()))?;

    low.exact_whole()?
        .top()
        .to_u128()
        .and_then(|low| u64::try_from(low).ok())
        .ok_or(Snag::OutOfRange)
}

fn wrapped(number: &Number, word: Word) -> Reckoned {
    let pattern = pattern_of(number, word)?;
    let low = Number::whole(pattern.into());

    if word.is_signed && pattern >> (word.bits - 1) == 1 {
        low.minus(&Number::whole(1 << word.bits))
    } else {
        Ok(low)
    }
}

fn truncated(dividend: &Number, divisor: &Number) -> Reckoned {
    let quotient = dividend.divided(divisor)?;

    if quotient.is_negative() {
        quotient.ceiled()
    } else {
        quotient.floored()
    }
}

fn combined(
    kind: Kind,
    left: (&Value, &'static Unit),
    right: (&Value, &'static Unit),
    operation: fn(&Number, &Number) -> Reckoned,
    at: Range<usize>,
) -> Result<Value> {
    let snagged = |snag: Snag| snag.at(at.clone());

    let factor = operation(&left.1.factor(), &right.1.factor()).map_err(snagged)?;
    let unit = of_factor(kind, &factor).ok_or_else(|| Trouble::NoSuchKind {
        at: at.clone(),
        left: left.0.kind(),
        right: right.0.kind(),
    })?;

    let in_base = operation(&left.0.number, &right.0.number).map_err(snagged)?;
    let amount = in_base
        .times(&factor)
        .and_then(|amount| amount.divided(&unit.factor()))
        .map_err(snagged)?;

    Ok(Value {
        unit: Some(unit),
        ..Value::plain(amount, at)
    })
}
