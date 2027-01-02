use std::{collections::BTreeMap, fmt::Write as _, fs, io, sync::LazyLock, time::Duration};

use parking_lot::Mutex;
use vde_drives::{Disk, Speed, Spot};
use vde_toolkit::config::state_file;

use crate::history::key_of;

const KEPT_AT: &str = "vde/drive-speeds";
const TEST: &str = "test";
const SPOT: &str = "at";
const UNKNOWN: &str = "-";

static WRITING: LazyLock<Mutex<()>> = LazyLock::new(Mutex::default);

#[derive(Clone, Debug, PartialEq)]
pub struct Tested {
    pub at: u64,
    pub speed: Speed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured(BTreeMap<String, Vec<Tested>>);

impl Measured {
    pub fn read() -> Self {
        state_file(KEPT_AT)
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| Self::told_by(&text))
            .unwrap_or_default()
    }

    pub fn of(&self, disk: &Disk) -> &[Tested] {
        key_of(disk)
            .and_then(|key| self.0.get(&key))
            .map_or(&[], Vec::as_slice)
    }

    pub fn gains(&mut self, disk: &Disk, tested: Tested) {
        const KEPT: usize = 2;

        let Some(key) = key_of(disk) else {
            return;
        };
        let all = self.0.entry(key).or_default();

        all.push(tested);
        all.drain(..all.len().saturating_sub(KEPT));
    }

    fn told_by(text: &str) -> Self {
        let mut all = Self::default();
        let mut last: Option<&mut Tested> = None;

        for line in text.lines() {
            let mut words = line.split('\t');

            match words.next() {
                Some(TEST) => {
                    last = None;

                    let (Some(key), Some(at)) = (
                        words.next(),
                        words.next().and_then(|word| word.parse().ok()),
                    ) else {
                        continue;
                    };
                    let writes_at = words.next().and_then(|word| word.parse().ok());
                    let answers_after = words
                        .next()
                        .and_then(|word| word.parse().ok())
                        .map(Duration::from_nanos);
                    let tests = all.0.entry(key.to_owned()).or_default();

                    tests.push(Tested {
                        at,
                        speed: Speed {
                            reads: Vec::new(),
                            answers_after,
                            writes_at,
                        },
                    });
                    last = tests.last_mut();
                }

                Some(SPOT) => {
                    let spot = words
                        .next()
                        .and_then(|word| word.parse().ok())
                        .zip(words.next().and_then(|word| word.parse().ok()));

                    if let (Some(test), Some((at, bytes_a_second))) = (last.as_mut(), spot) {
                        test.speed.reads.push(Spot { at, bytes_a_second });
                    }
                }

                _ => {}
            }
        }

        all
    }

    fn written(&self) -> String {
        let mut text = String::new();
        let or_unknown = |number: Option<String>| number.unwrap_or_else(|| UNKNOWN.to_owned());

        for (key, tests) in &self.0 {
            for Tested { at, speed } in tests {
                let _ = writeln!(
                    text,
                    "{TEST}\t{key}\t{at}\t{}\t{}",
                    or_unknown(speed.writes_at.map(|speed| format!("{speed:.0}"))),
                    or_unknown(speed.answers_after.map(|time| time.as_nanos().to_string())),
                );

                for spot in &speed.reads {
                    let _ = writeln!(text, "{SPOT}\t{}\t{:.0}", spot.at, spot.bytes_a_second);
                }
            }
        }

        text
    }
}

pub fn keeps(disk: &Disk, tested: Tested) -> io::Result<()> {
    let _writing = WRITING.lock();
    let path = state_file(KEPT_AT).ok_or(io::ErrorKind::NotFound)?;
    let mut all = Measured::read();

    all.gains(disk, tested);
    vde_programs::written_whole(&path, &all.written())
}

#[cfg(test)]
mod tests {
    use vde_drives::Disk;

    use super::{Measured, Tested};
    use crate::tests::{disk, speed};

    fn tested(at: u64) -> Tested {
        Tested { at, speed: speed() }
    }

    fn rounded(measured: &Measured, of: &Disk) -> Vec<(u64, usize, Option<u64>)> {
        measured
            .of(of)
            .iter()
            .map(|test| {
                let writes = test.speed.writes_at.map(|speed| speed as u64);

                (test.at, test.speed.reads.len(), writes)
            })
            .collect()
    }

    #[test]
    fn the_last_two_tests_of_a_drive_are_kept_and_read_back() {
        let mut measured = Measured::default();
        let norden = disk("Norden");

        for at in 1..=3 {
            measured.gains(&norden, tested(at));
        }

        let read = Measured::told_by(&measured.written());

        assert_eq!(
            rounded(&read, &norden),
            [(2, 48, Some(1_860_000_000)), (3, 48, Some(1_860_000_000))]
        );
        assert!(read.of(&disk("Boreal")).is_empty());
    }

    #[test]
    fn a_line_that_makes_no_sense_costs_no_other() {
        let mut measured = Measured::default();
        let norden = disk("Norden");

        measured.gains(&norden, tested(1));

        let damaged = format!("at\t0.5\t3\nnoise\n{}test\tno number\n", measured.written());

        assert_eq!(rounded(&Measured::told_by(&damaged), &norden).len(), 1);
    }
}
