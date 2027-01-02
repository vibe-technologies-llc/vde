use std::{
    collections::BTreeMap,
    fmt::{Display, Write as _},
    fs, io,
    str::FromStr,
};

use vde_drives::{Disk, Health, Readings, Verdict};
use vde_toolkit::config::state_file;

const KEPT_AT: &str = "vde/drives";
const DRIVE: &str = "drive";
const DAY: &str = "day";
const UNKNOWN: &str = "-";
const AN_HOUR: u64 = 60 * 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub day: u64,
    pub life_used: Option<u8>,
    pub was_written: Option<u64>,
    pub errors: Option<u64>,
    pub bad_sectors: u64,
    pub was_read: Option<u64>,
    pub worked: Option<u64>,
    pub cut_off: Option<u64>,
    pub begun: Option<u64>,
    pub warmth: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worse {
    HasErrors,
    IsWorn,
    IsFailing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Known {
    verdict: Verdict,
    flaws: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Past {
    known: Known,
    samples: Vec<Sample>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History(BTreeMap<String, Past>);

impl Sample {
    fn of(health: &Health, readings: &Readings, day: u64) -> Self {
        Self {
            day,
            life_used: readings.life_used,
            was_written: readings.was_written,
            errors: readings.errors,
            bad_sectors: health.bad_sectors,
            was_read: readings.was_read,
            worked: health.worked.map(|worked| worked.as_secs() / AN_HOUR),
            cut_off: readings.cut_off,
            begun: readings.begun,
            warmth: health
                .warmth
                .map(|warmth| warmth.round().clamp(0.0, 999.0) as u16),
        }
    }

    fn flaws(&self) -> u64 {
        self.bad_sectors
            .saturating_add(self.errors.unwrap_or_default())
    }

    fn read<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(Self {
            day: words.next()?.parse().ok()?,
            life_used: known_in(words.next()?),
            was_written: known_in(words.next()?),
            errors: known_in(words.next()?),
            bad_sectors: words.next()?.parse().ok()?,
            was_read: words.next().and_then(known_in),
            worked: words.next().and_then(known_in),
            cut_off: words.next().and_then(known_in),
            begun: words.next().and_then(known_in),
            warmth: words.next().and_then(known_in),
        })
    }
}

impl Known {
    fn of(health: &Health, readings: &Readings, sample: &Sample) -> Self {
        let flaws = sample.flaws();
        let verdict = if health.verdict == Verdict::Failing {
            Verdict::Failing
        } else if flaws > 0 || readings.are_worth_watching() {
            Verdict::Watch
        } else {
            Verdict::Good
        };

        Self { verdict, flaws }
    }

    const fn when_first_seen(self) -> Self {
        Self {
            verdict: match self.verdict {
                Verdict::Failing => Verdict::Good,
                verdict => verdict,
            },
            ..self
        }
    }

    fn is_worse_than(self, before: Self) -> Option<Worse> {
        let has_many_more_flaws = self.flaws > before.flaws.saturating_mul(2);
        let is_in_a_worse_state = self.verdict > before.verdict;

        if is_in_a_worse_state && self.verdict == Verdict::Failing {
            Some(Worse::IsFailing)
        } else if has_many_more_flaws {
            Some(Worse::HasErrors)
        } else if is_in_a_worse_state {
            Some(Worse::IsWorn)
        } else {
            None
        }
    }

    fn or_worse(self, other: Self) -> Self {
        Self {
            verdict: self.verdict.max(other.verdict),
            flaws: self.flaws.max(other.flaws),
        }
    }

    fn read<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(Self {
            verdict: match words.next()? {
                "good" => Verdict::Good,
                "watch" => Verdict::Watch,
                "failing" => Verdict::Failing,
                _ => return None,
            },
            flaws: words.next()?.parse().ok()?,
        })
    }
}

impl Past {
    pub fn since(&self, days: u64) -> &[Sample] {
        let newest = self.samples.last().map_or(0, |last| last.day);
        let first = self
            .samples
            .partition_point(|sample| sample.day + days < newest);

        &self.samples[first..]
    }

    fn gains(&mut self, sample: Sample) {
        const MOST: usize = 730;

        self.samples.retain(|known| known.day < sample.day);
        self.samples.push(sample);

        let too_many = self.samples.len().saturating_sub(MOST);

        self.samples.drain(..too_many);
    }
}

impl History {
    pub fn read() -> Self {
        state_file(KEPT_AT)
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| Self::told_by(&text))
            .unwrap_or_default()
    }

    pub fn is_kept(&self) -> io::Result<()> {
        let path = state_file(KEPT_AT).ok_or(io::ErrorKind::NotFound)?;

        vde_programs::written_whole(&path, &self.written())
    }

    pub fn of(&self, disk: &Disk) -> Option<&Past> {
        self.0.get(&key_of(disk)?)
    }

    pub fn learns(&mut self, disk: &Disk, readings: &Readings, day: u64) -> Option<Worse> {
        let health = disk.health.as_ref()?;
        let sample = Sample::of(health, readings, day);

        let now = Known::of(health, readings, &sample);

        let past = self.0.entry(key_of(disk)?).or_insert_with(|| Past {
            known: now.when_first_seen(),
            samples: Vec::new(),
        });
        let worse = now.is_worse_than(past.known);

        if worse.is_some() {
            past.known = past.known.or_worse(now);
        }

        past.gains(sample);
        worse
    }

    fn told_by(text: &str) -> Self {
        let mut all = Self::default();
        let mut drive = None;

        for line in text.lines() {
            let mut words = line.split('\t');

            match words.next() {
                Some(DRIVE) => {
                    drive = words
                        .next()
                        .zip(Known::read(&mut words))
                        .map(|(key, known)| {
                            all.0.entry(key.to_owned()).or_insert_with(|| Past {
                                known,
                                samples: Vec::new(),
                            });
                            key
                        });
                }

                Some(DAY) => {
                    let past = drive.and_then(|drive| all.0.get_mut(drive));

                    if let (Some(past), Some(sample)) = (past, Sample::read(words)) {
                        past.samples.push(sample);
                    }
                }

                _ => {}
            }
        }

        all
    }

    fn written(&self) -> String {
        let mut text = String::new();

        for (key, Past { known, samples }) in &self.0 {
            let verdict = match known.verdict {
                Verdict::Good => "good",
                Verdict::Watch => "watch",
                Verdict::Failing => "failing",
            };

            let _ = writeln!(text, "{DRIVE}\t{key}\t{verdict}\t{}", known.flaws);

            for sample in samples {
                let _ = writeln!(
                    text,
                    "{DAY}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    sample.day,
                    or_unknown(sample.life_used),
                    or_unknown(sample.was_written),
                    or_unknown(sample.errors),
                    sample.bad_sectors,
                    or_unknown(sample.was_read),
                    or_unknown(sample.worked),
                    or_unknown(sample.cut_off),
                    or_unknown(sample.begun),
                    or_unknown(sample.warmth)
                );
            }
        }

        text
    }
}

pub fn key_of(disk: &Disk) -> Option<String> {
    (!disk.serial.is_empty())
        .then(|| format!("{} {}", disk.name, disk.serial).replace(char::is_control, " "))
}

fn known_in<T: FromStr>(word: &str) -> Option<T> {
    word.parse().ok()
}

fn or_unknown(number: Option<impl Display>) -> String {
    number.map_or_else(|| UNKNOWN.to_owned(), |number| number.to_string())
}

#[cfg(test)]
mod tests {
    use vde_drives::{Disk, Health, Readings, Verdict};

    use super::{History, Sample, Worse};
    use crate::tests::{disk, readings};

    fn with(verdict: Verdict, bad_sectors: u64) -> Disk {
        let mut disk = disk("Norden");

        let mut health = Health::imagined(verdict);

        health.bad_sectors = bad_sectors;
        disk.health = Some(health);
        disk
    }

    fn with_errors(errors: u64) -> Readings {
        Readings {
            errors: Some(errors),
            ..readings()
        }
    }

    #[test]
    fn a_drive_that_gets_worse_is_told_of_once_for_each_time_it_does() {
        let mut history = History::default();
        let good = with(Verdict::Good, 0);
        let failing = with(Verdict::Failing, 0);

        let told: Vec<Option<Worse>> = [
            (&good, 0),
            (&good, 1),
            (&good, 1),
            (&good, 2),
            (&good, 3),
            (&failing, 3),
            (&failing, 4),
            (&good, 4),
            (&failing, 4),
        ]
        .into_iter()
        .enumerate()
        .map(|(day, (disk, errors))| history.learns(disk, &with_errors(errors), day as u64))
        .collect();

        assert_eq!(
            told,
            [
                None,
                Some(Worse::HasErrors),
                None,
                None,
                Some(Worse::HasErrors),
                Some(Worse::IsFailing),
                None,
                None,
                None,
            ]
        );
    }

    #[test]
    fn errors_from_before_it_was_known_are_not_news_and_a_failing_drive_is() {
        let old_errors = with(Verdict::Watch, 8);

        assert_eq!(History::default().learns(&old_errors, &readings(), 1), None);
        assert_eq!(
            History::default().learns(&with(Verdict::Failing, 0), &readings(), 1),
            Some(Worse::IsFailing)
        );
    }

    #[test]
    fn a_drive_that_is_only_warm_has_not_got_worse_and_one_at_its_end_has() {
        let mut history = History::default();
        let worn = Readings {
            life_used: Some(100),
            ..readings()
        };

        history.learns(&with(Verdict::Good, 0), &readings(), 1);

        assert_eq!(
            history.learns(&with(Verdict::Watch, 0), &readings(), 2),
            None
        );
        assert_eq!(
            history.learns(&with(Verdict::Good, 0), &worn, 3),
            Some(Worse::IsWorn)
        );
        assert_eq!(history.learns(&with(Verdict::Good, 0), &worn, 4), None);
    }

    #[test]
    fn the_numbers_of_the_months_are_kept_one_a_day_and_read_back() {
        let mut history = History::default();
        let good = with(Verdict::Good, 0);
        let later = Readings {
            life_used: Some(5),
            was_written: readings().was_written.map(|bytes| bytes + 700),
            ..with_errors(1)
        };

        history.learns(&good, &readings(), 100);
        history.learns(&good, &readings(), 100);

        assert_eq!(history.of(&good).unwrap().since(365).len(), 1);

        history.learns(&with(Verdict::Watch, 3), &later, 190);

        let read = History::told_by(&history.written());
        let kept = read.of(&good).unwrap();

        assert_eq!(read, history);
        assert_eq!(kept.since(365).len(), 2);
        assert_eq!(kept.since(30).len(), 1);
        assert_eq!(
            kept.since(365).last(),
            Some(&Sample {
                day: 190,
                life_used: Some(5),
                was_written: later.was_written,
                errors: Some(1),
                bad_sectors: 3,
                was_read: readings().was_read,
                worked: None,
                cut_off: readings().cut_off,
                begun: readings().begun,
                warmth: None,
            })
        );
    }

    #[test]
    fn a_day_written_before_all_numbers_were_kept_is_still_read() {
        let good = with(Verdict::Good, 0);
        let mut history = History::default();

        history.learns(&good, &readings(), 1);

        let of_old = history
            .written()
            .lines()
            .map(|line| line.split('\t').take(6).collect::<Vec<_>>().join("\t"))
            .collect::<Vec<_>>()
            .join("\n");
        let read = History::told_by(&of_old);
        let first = read.of(&good).unwrap().since(365)[0];

        assert_eq!((first.life_used, first.was_read), (Some(2), None));
    }

    #[test]
    fn a_damaged_line_costs_no_other_and_a_drive_without_a_number_is_not_mixed_up_with_another() {
        let mut history = History::default();
        let good = with(Verdict::Good, 0);

        history.learns(&good, &readings(), 1);

        let damaged = format!("day\t3\nnoise\n{}day\tnever\t1\n", history.written());

        assert_eq!(History::told_by(&damaged), history);

        let mut nameless = good;

        nameless.serial.clear();

        assert_eq!(history.learns(&nameless, &readings(), 2), None);
        assert!(history.of(&nameless).is_none());
    }
}
