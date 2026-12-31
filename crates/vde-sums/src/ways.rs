#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecimalMark {
    #[default]
    Point,
    Comma,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Angles {
    #[default]
    Degrees,
    Radians,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grouping {
    pub between: &'static str,
    pub sizes: &'static [i64],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub significant: u32,
    pub whole: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub bits: u32,
    pub is_signed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ways {
    pub decimal_mark: DecimalMark,
    pub angles: Angles,
    pub grouping: Option<Grouping>,
    pub room: Room,
    pub word: Option<Word>,
}

impl DecimalMark {
    pub(crate) fn written(self) -> char {
        match self {
            Self::Point => '.',
            Self::Comma => ',',
        }
    }

    pub(crate) fn between_groups(self) -> char {
        match self {
            Self::Point => ',',
            Self::Comma => '.',
        }
    }
}

impl Default for Room {
    fn default() -> Self {
        Self {
            significant: 12,
            whole: 40,
        }
    }
}

impl Word {
    pub const fn mask(self) -> u64 {
        u64::MAX >> (64 - self.bits)
    }
}

impl Default for Ways {
    fn default() -> Self {
        Self::USUAL
    }
}

impl Ways {
    pub const USUAL: Self = Self {
        decimal_mark: DecimalMark::Point,
        angles: Angles::Degrees,
        grouping: None,
        room: Room {
            significant: 12,
            whole: 40,
        },
        word: None,
    };

    pub(crate) fn grouped(&self, digits: &str) -> String {
        const BY_THREES: &[i64] = &[3, 3];

        let mut marked = [0; 4];

        let (between, sizes) = match self.grouping {
            Some(grouping) => (grouping.between, grouping.sizes),
            None => (
                &*self.decimal_mark.between_groups().encode_utf8(&mut marked),
                BY_THREES,
            ),
        };

        if between.starts_with(self.decimal_mark.written()) {
            return digits.to_owned();
        }

        let mut sizes = sizes.iter().copied();

        let mut size = sizes.next().unwrap_or(-1);
        let mut groups = Vec::new();
        let mut left = digits;

        while let Ok(taken @ 1..) = usize::try_from(size)
            && left.len() > taken
        {
            let (before, group) = left.split_at(left.len() - taken);

            groups.push(group);
            left = before;
            size = sizes.next().unwrap_or(size);
        }

        groups.push(left);
        groups.reverse();
        groups.join(between)
    }
}
