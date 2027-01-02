use std::sync::Arc;

use crate::{belongs::Belongs, graphics::Drawn, machine::Flow};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Who {
    pub pid: u32,
    pub began: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Runs,
    Rests,
    WaitsForADisk,
    IsPaused,
    HasEnded,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub who: Who,
    pub parent: u32,
    pub person: u32,
    pub name: Arc<str>,
    pub command: Arc<[String]>,
    pub belongs: Arc<Belongs>,
    pub state: State,
    pub nice: i32,
    pub is_real_time: bool,
    pub threads: u32,
    pub processor: f32,
    pub memory: u64,
    pub disk: Option<Flow>,
    pub network: Option<Flow>,
    pub graphics: Option<Drawn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stat {
    pub name: String,
    pub state: State,
    pub parent: u32,
    pub is_of_the_kernel: bool,
    pub ticks: u64,
    pub nice: i32,
    pub is_real_time: bool,
    pub threads: u32,
    pub began: u64,
}

impl Stat {
    pub fn told_by(text: &str) -> Option<Self> {
        const OF_THE_KERNEL: u64 = 0x0020_0000;

        let (before, after) = text.rsplit_once(')')?;
        let name = before.split_once('(')?.1.to_owned();
        let fields: Vec<&str> = after.split_ascii_whitespace().collect();
        let number = |at: usize| fields.get(at)?.parse::<u64>().ok();

        Some(Self {
            name,
            state: State::told_by(fields.first()?),
            parent: number(1)?.try_into().ok()?,
            is_of_the_kernel: number(6)? & OF_THE_KERNEL != 0,
            ticks: number(11)?.saturating_add(number(12)?),
            nice: fields.get(16)?.parse().ok()?,
            is_real_time: number(37).unwrap_or_default() > 0,
            threads: number(17)?.try_into().ok()?,
            began: number(19)?,
        })
    }
}

impl State {
    fn told_by(letter: &str) -> Self {
        match letter {
            "R" => Self::Runs,
            "D" => Self::WaitsForADisk,
            "T" | "t" => Self::IsPaused,
            "Z" | "X" | "x" => Self::HasEnded,
            _ => Self::Rests,
        }
    }
}

pub(crate) fn command_in(text: &[u8]) -> Vec<String> {
    let text = text.strip_suffix(b"\0").unwrap_or(text);

    if text.is_empty() {
        return Vec::new();
    }

    text.split(|byte| *byte == 0)
        .map(|word| String::from_utf8_lossy(word).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Stat, State, command_in};

    #[test]
    fn a_name_may_hold_brackets_and_spaces_and_everything_after_it_is_still_found() {
        let told = "42 (a (b) c) S 7 42 42 0 -1 4194304 508 0 0 0 30 12 0 0 39 19 3 0 5129283 \
                    29376512 2150 18446744073709551615 1 1 1 0 0 0 0 0 0 0 0 0 17 11 5 1 0 0 0\n";

        assert_eq!(
            Stat::told_by(told),
            Some(Stat {
                name: "a (b) c".to_owned(),
                state: State::Rests,
                parent: 7,
                is_of_the_kernel: false,
                ticks: 42,
                nice: 19,
                is_real_time: true,
                threads: 3,
                began: 5_129_283,
            })
        );
    }

    #[test]
    fn what_is_cut_short_or_empty_is_no_process() {
        for told in ["", "42", "42 (cat", "42 (cat) S 7", ") ("] {
            assert_eq!(Stat::told_by(told), None, "{told}");
        }
    }

    #[test]
    fn a_command_line_keeps_empty_words_and_one_without_words_has_none() {
        assert_eq!(command_in(b"sh\0-c\0\0a b\0"), ["sh", "-c", "", "a b"]);
        assert_eq!(command_in(b"title of a process"), ["title of a process"]);
        assert!(command_in(b"").is_empty());
        assert!(command_in(b"\0").is_empty());
    }
}
