use std::{f64::consts, ops::Range};

use crate::{
    functions::{Function, Takes},
    number::Number,
    scan::{Sign, Spotted, Token, scanned},
    trouble::{Result, Trouble},
    units::{Kind, Unit, named},
    ways::DecimalMark,
};

const KEYWORDS: [&str; 9] = ["in", "to", "as", "of", "mod", "and", "or", "xor", "not"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operator {
    Or,
    Xor,
    And,
    Up,
    Down,
    Plus,
    Minus,
    Times,
    Implied,
    Divide,
    Modulo,
    Of,
    Power,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Constant {
    Pi,
    Tau,
    E,
}

#[derive(Debug)]
pub(crate) enum Action {
    Number(Number),
    Constant(Constant),
    Unit(&'static Unit),
    Join,
    Negate,
    Not,
    Percent,
    Factorial,
    Binary(Operator),
    Call(Function, usize),
    Convert(&'static Unit),
}

#[derive(Debug)]
pub(crate) struct Step {
    pub action: Action,
    pub at: Range<usize>,
}

struct Parser<'text> {
    tokens: Vec<Spotted<'text>>,
    next: usize,
    end: usize,
    depth: usize,
    is_in_words: bool,
    steps: Vec<Step>,
}

impl Constant {
    const NAMES: [(&str, Self); 5] = [
        ("pi", Self::Pi),
        ("π", Self::Pi),
        ("tau", Self::Tau),
        ("τ", Self::Tau),
        ("e", Self::E),
    ];

    fn named(word: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(word))
            .map(|(_, constant)| *constant)
    }

    pub fn value(self) -> f64 {
        match self {
            Self::Pi => consts::PI,
            Self::Tau => consts::TAU,
            Self::E => consts::E,
        }
    }
}

impl<'text> Parser<'text> {
    fn token(&self, index: usize) -> Option<&Token<'text>> {
        self.tokens.get(index).map(|spotted| &spotted.token)
    }

    fn sign(&self, index: usize) -> Option<Sign> {
        match self.token(index) {
            Some(Token::Sign(sign)) => Some(*sign),
            _ => None,
        }
    }

    fn word(&self, index: usize) -> Option<&'text str> {
        match self.token(index) {
            Some(Token::Word(word)) => Some(*word),
            _ => None,
        }
    }

    fn is_word(&self, index: usize, wanted: &str) -> bool {
        self.word(index)
            .is_some_and(|word| word.eq_ignore_ascii_case(wanted))
    }

    fn here(&self) -> Range<usize> {
        self.tokens
            .get(self.next)
            .map_or(self.end..self.end, |spotted| spotted.at.clone())
    }

    fn taken(&mut self) -> Range<usize> {
        let at = self.here();

        self.next += 1;
        at
    }

    fn last_end(&self) -> usize {
        self.next
            .checked_sub(1)
            .and_then(|last| self.tokens.get(last))
            .map_or(self.end, |spotted| spotted.at.end)
    }

    fn push(&mut self, action: Action, at: Range<usize>) {
        self.steps.push(Step { action, at });
    }

    fn deeper(&mut self, inside: fn(&mut Self) -> Result<()>) -> Result<()> {
        const MOST_DEEP: usize = 64;

        if self.depth == MOST_DEEP {
            return Err(Trouble::TooDeep {
                at: self.here(),
                most: MOST_DEEP,
            });
        }

        self.depth += 1;
        inside(self)?;
        self.depth -= 1;

        Ok(())
    }

    fn converts(&self, index: usize) -> bool {
        self.sign(index) == Some(Sign::Arrow)
            || ["in", "to", "as"]
                .iter()
                .any(|word| self.is_word(index, word))
    }

    fn unit_at(&self, index: usize) -> Option<(&'static Unit, usize)> {
        const NEVER_UNITS: [&str; 8] = ["to", "as", "of", "mod", "and", "or", "xor", "not"];

        let word = self.word(index)?;

        let is_taken = NEVER_UNITS
            .iter()
            .any(|never| word.eq_ignore_ascii_case(never))
            || Constant::named(word).is_some()
            || Function::named(word).is_some() && self.sign(index + 1) == Some(Sign::Open);

        if is_taken {
            return None;
        }

        let (power, used) = self.unit_power(index + 1);
        let slash = index + 1 + used;

        if self.sign(slash) == Some(Sign::Divide)
            && let Some(under) = self.word(slash + 1)
        {
            let (under_power, under_used) = self.unit_power(slash + 2);
            let name = format!("{word}{power}/{under}{under_power}");

            if let Some(unit) = named(&name) {
                return Some((unit, used + under_used + 3));
            }
        }

        named(&format!("{word}{power}"))
            .map(|unit| (unit, used + 1))
            .or_else(|| named(word).map(|unit| (unit, 1)))
    }

    fn unit_power(&self, index: usize) -> (&'static str, usize) {
        let squared_or_cubed = |number: &Number| {
            [(2, "2"), (3, "3")]
                .into_iter()
                .find(|(power, _)| *number == Number::whole(*power))
                .map(|(_, written)| written)
        };

        match (self.token(index), self.token(index + 1)) {
            (Some(Token::Sign(Sign::Raised(2))), _) => ("2", 1),
            (Some(Token::Sign(Sign::Raised(_))), _) => ("3", 1),

            (Some(Token::Sign(Sign::Power | Sign::Caret)), Some(Token::Number(number))) => {
                squared_or_cubed(number).map_or(("", 0), |written| (written, 2))
            }

            _ => ("", 0),
        }
    }

    fn unit_here(&self) -> Option<(&'static Unit, usize)> {
        let is_the_conversion = self.is_word(self.next, "in")
            && self.unit_at(self.next + 1).is_some()
            && !(self.converts(self.next + 1) && self.unit_at(self.next + 2).is_some());

        if is_the_conversion {
            None
        } else {
            self.unit_at(self.next)
        }
    }

    fn attach(&mut self, unit: &'static Unit, used: usize) {
        let start = self.here().start;

        self.next += used;
        self.push(Action::Unit(unit), start..self.last_end());
    }

    fn whole_sum(&mut self) -> Result<()> {
        self.binary(0)?;

        if self.converts(self.next) {
            self.conversion()?;
        }

        if self.next < self.tokens.len() {
            let at = self.here();

            return Err(match self.word(self.next) {
                Some(word) if self.unit_at(self.next).is_none() && !is_known(word) => {
                    Trouble::UnknownWord { at }
                }

                _ => Trouble::Unexpected { at },
            });
        }

        Ok(())
    }

    fn conversion(&mut self) -> Result<()> {
        let has_a_unit = self
            .steps
            .iter()
            .any(|step| matches!(step.action, Action::Unit(_)));
        let counts_inches = !has_a_unit
            && self.is_word(self.next, "in")
            && self.unit_at(self.next + 1).is_some_and(|(target, used)| {
                target.kind == Kind::Length && self.next + 1 + used == self.tokens.len()
            });

        let at = self.taken();

        if counts_inches && let Some(inch) = named("in") {
            self.push(Action::Unit(inch), at.clone());
        }

        let Some((target, used)) = self.unit_at(self.next) else {
            let at = self.here();

            return Err(match self.word(self.next) {
                Some(word) if !is_known(word) => Trouble::UnknownWord { at },
                _ => Trouble::MissingUnit { at },
            });
        };

        self.next += used;
        self.push(Action::Convert(target), at.start..self.last_end());

        Ok(())
    }

    fn operator(&self) -> Option<(Operator, u8)> {
        const EITHER: u8 = 1;
        const ONE_OF: u8 = 2;
        const BOTH: u8 = 3;
        const SHIFT: u8 = 4;
        const ADD: u8 = 5;
        const MULTIPLY: u8 = 6;

        match self.token(self.next)? {
            Token::Sign(Sign::Plus) => Some((Operator::Plus, ADD)),
            Token::Sign(Sign::Minus) => Some((Operator::Minus, ADD)),
            Token::Sign(Sign::Times) => Some((Operator::Times, MULTIPLY)),
            Token::Sign(Sign::Divide) => Some((Operator::Divide, MULTIPLY)),
            Token::Sign(Sign::Pipe) => Some((Operator::Or, EITHER)),
            Token::Sign(Sign::Caret) if self.is_in_words => Some((Operator::Xor, ONE_OF)),
            Token::Sign(Sign::Ampersand) => Some((Operator::And, BOTH)),
            Token::Sign(Sign::Up) => Some((Operator::Up, SHIFT)),
            Token::Sign(Sign::Down) => Some((Operator::Down, SHIFT)),
            Token::Sign(Sign::Open | Sign::Root) => Some((Operator::Implied, MULTIPLY)),
            Token::Word(word) if starts_a_factor(word) => Some((Operator::Implied, MULTIPLY)),
            Token::Word(word) => [
                ("or", Operator::Or, EITHER),
                ("xor", Operator::Xor, ONE_OF),
                ("and", Operator::And, BOTH),
                ("mod", Operator::Modulo, MULTIPLY),
                ("of", Operator::Of, MULTIPLY),
            ]
            .into_iter()
            .find(|(name, ..)| word.eq_ignore_ascii_case(name))
            .map(|(_, operator, strength)| (operator, strength)),
            _ => None,
        }
    }

    fn binary(&mut self, weakest: u8) -> Result<()> {
        self.unary()?;

        while let Some((operator, strength)) = self.operator() {
            if strength < weakest {
                break;
            }

            let at = if operator == Operator::Implied {
                self.here()
            } else {
                self.taken()
            };

            self.binary(strength + 1)?;
            self.push(Action::Binary(operator), at);
        }

        Ok(())
    }

    fn unary(&mut self) -> Result<()> {
        let action = match self.token(self.next) {
            Some(Token::Sign(Sign::Minus)) => Some(Action::Negate),
            Some(Token::Sign(Sign::Plus)) => None,
            Some(Token::Sign(Sign::Tilde)) => Some(Action::Not),
            Some(Token::Word(word)) if word.eq_ignore_ascii_case("not") => Some(Action::Not),
            _ => return self.quantity(),
        };

        let at = self.taken();

        self.deeper(Self::unary)?;

        if let Some(action) = action {
            self.push(action, at);
        }

        Ok(())
    }

    fn quantity(&mut self) -> Result<()> {
        self.power()?;

        let Some((unit, used)) = self.unit_here() else {
            return Ok(());
        };

        self.attach(unit, used);

        while matches!(self.token(self.next), Some(Token::Number(_)))
            && self.unit_at(self.next + 1).is_some()
        {
            let at = self.here();

            self.power()?;

            let Some((unit, used)) = self.unit_here() else {
                return Err(Trouble::Unexpected { at });
            };

            self.attach(unit, used);
            self.push(Action::Join, at.start..self.last_end());
        }

        Ok(())
    }

    fn power(&mut self) -> Result<()> {
        self.postfix()?;

        if self.raises_next() {
            let at = self.taken();

            self.deeper(Self::exponent)?;
            self.push(Action::Binary(Operator::Power), at);
        }

        Ok(())
    }

    fn raises_next(&self) -> bool {
        match self.sign(self.next) {
            Some(Sign::Power) => true,
            Some(Sign::Caret) => !self.is_in_words,
            _ => false,
        }
    }

    fn exponent(&mut self) -> Result<()> {
        match self.sign(self.next) {
            Some(sign @ (Sign::Minus | Sign::Plus)) => {
                let at = self.taken();

                self.deeper(Self::exponent)?;

                if sign == Sign::Minus {
                    self.push(Action::Negate, at);
                }

                Ok(())
            }

            _ => self.power(),
        }
    }

    fn postfix(&mut self) -> Result<()> {
        self.primary()?;

        loop {
            match self.sign(self.next) {
                Some(Sign::Bang) => {
                    let at = self.taken();

                    self.push(Action::Factorial, at);
                }

                Some(Sign::Percent) => {
                    let at = self.taken();

                    self.push(Action::Percent, at);
                }

                Some(Sign::Raised(power)) => {
                    let at = self.taken();

                    self.push(Action::Number(Number::whole(power.into())), at.clone());
                    self.push(Action::Binary(Operator::Power), at);
                }

                _ => return Ok(()),
            }
        }
    }

    fn primary(&mut self) -> Result<()> {
        let at = self.here();

        match self.tokens.get(self.next).map(|spotted| &spotted.token) {
            Some(Token::Number(number)) => {
                let number = number.clone();

                self.next += 1;
                self.push(Action::Number(number), at);

                Ok(())
            }

            Some(Token::Sign(Sign::Open)) => {
                self.next += 1;
                self.deeper(Self::argument)?;
                self.close()
            }

            Some(Token::Sign(Sign::Root)) => {
                self.next += 1;
                self.deeper(Self::unary)?;
                self.push(Action::Call(Function::Sqrt, 1), at.start..self.last_end());

                Ok(())
            }

            Some(Token::Word(word)) => {
                let word = *word;

                if let Some(constant) = Constant::named(word) {
                    self.next += 1;
                    self.push(Action::Constant(constant), at);

                    Ok(())
                } else if let Some(function) = Function::named(word) {
                    self.next += 1;
                    self.call(function, at.start)
                } else if is_known(word) || self.unit_at(self.next).is_some() {
                    Err(Trouble::MissingNumber { at })
                } else {
                    Err(Trouble::UnknownWord { at })
                }
            }

            _ => Err(Trouble::MissingNumber { at }),
        }
    }

    fn close(&mut self) -> Result<()> {
        match self.sign(self.next) {
            Some(Sign::Close) => {
                self.next += 1;
                Ok(())
            }

            _ if self.next == self.tokens.len() || self.converts(self.next) => Ok(()),
            _ => Err(Trouble::Unexpected { at: self.here() }),
        }
    }

    fn call(&mut self, function: Function, start: usize) -> Result<()> {
        let given = if self.sign(self.next) == Some(Sign::Open) {
            self.next += 1;
            self.arguments()?
        } else if function.takes() == Takes::One {
            self.deeper(Self::bare_argument)?;
            1
        } else {
            return Err(Trouble::MissingNumber { at: self.here() });
        };

        let wanted = match function.takes() {
            Takes::One => Some(1),
            Takes::Two => Some(2),
            Takes::Many => None,
        };

        if let Some(wanted) = wanted.filter(|wanted| *wanted != given) {
            return Err(Trouble::Arguments {
                at: start..self.last_end(),
                wanted,
                found: given,
            });
        }

        self.push(Action::Call(function, given), start..self.last_end());

        Ok(())
    }

    fn arguments(&mut self) -> Result<usize> {
        let mut given = 1;

        self.deeper(Self::argument)?;

        while self.sign(self.next) == Some(Sign::Separator) {
            self.next += 1;
            self.deeper(Self::argument)?;
            given += 1;
        }

        self.close()?;

        Ok(given)
    }

    fn argument(&mut self) -> Result<()> {
        self.binary(0)
    }

    fn bare_argument(&mut self) -> Result<()> {
        self.unary()?;

        while self.word(self.next).and_then(Constant::named).is_some() {
            let at = self.here();

            self.unary()?;
            self.push(Action::Binary(Operator::Implied), at);
        }

        Ok(())
    }
}

pub(crate) fn parsed(text: &str, mark: DecimalMark, is_in_words: bool) -> Result<Vec<Step>> {
    let mut tokens = scanned(text, mark)?;

    tokens.pop_if(|last| matches!(last.token, Token::Sign(Sign::Equals)));

    if tokens.is_empty() {
        return Err(Trouble::Empty { at: 0..text.len() });
    }

    let mut parser = Parser {
        tokens,
        next: 0,
        end: text.len(),
        depth: 0,
        is_in_words,
        steps: Vec::new(),
    };

    parser.whole_sum()?;

    Ok(parser.steps)
}

fn starts_a_factor(word: &str) -> bool {
    Constant::named(word).is_some() || Function::named(word).is_some()
}

fn is_known(word: &str) -> bool {
    starts_a_factor(word)
        || KEYWORDS
            .iter()
            .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

pub(crate) fn begins_a_word(start: &str) -> bool {
    let start = start.to_lowercase();
    let constants = Constant::NAMES.iter().map(|(name, _)| *name);
    let functions = Function::NAMES.iter().map(|(name, _)| *name);

    constants
        .chain(functions)
        .chain(KEYWORDS)
        .any(|word| word.starts_with(&start))
}
