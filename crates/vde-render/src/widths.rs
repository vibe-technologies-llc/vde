use std::{collections::HashMap, sync::Arc};

use vde_widgets::{Size as Written, Wrapping};

const MOST_KEPT: usize = 4096;
const MOST_BYTES_KEPT: usize = 256 * 1024;
const MOST_ACROSS: usize = 4;
const SIZES: usize = Written::Code as usize + 1;

type OfEachVoice<T> = [HashMap<Box<str>, T>; 2 * SIZES];

#[derive(Default)]
pub struct Widths {
    written_anew: u64,
    widths: OfEachVoice<f32>,
    lines: OfEachVoice<Vec<Lines>>,
    kept: usize,
    kept_bytes: usize,
}

struct Lines {
    across: f32,
    most: usize,
    lines: Arc<[String]>,
}

const fn voice_of(size: Written, is_bold: bool) -> usize {
    2 * size as usize + is_bold as usize
}

impl Widths {
    pub fn written_with(&mut self, written_anew: u64) -> &mut Self {
        if self.written_anew != written_anew {
            *self = Self {
                written_anew,
                ..Self::default()
            };
        }

        self
    }

    pub fn width_of(&self, text: &str, size: Written, is_bold: bool) -> Option<f32> {
        self.widths[voice_of(size, is_bold)].get(text).copied()
    }

    pub fn keep_the_width(&mut self, text: &str, size: Written, is_bold: bool, width: f32) {
        self.make_room_for(text.len());
        self.widths[voice_of(size, is_bold)].insert(Box::from(text), width);
    }

    pub fn lines_of(&self, wrapping: &Wrapping<'_>) -> Option<Arc<[String]>> {
        self.lines[voice_of(wrapping.size, wrapping.is_bold)]
            .get(wrapping.text)?
            .iter()
            .find(|known| known.across == wrapping.across && known.most == wrapping.most)
            .map(|known| Arc::clone(&known.lines))
    }

    pub fn keep_the_lines(&mut self, wrapping: &Wrapping<'_>, lines: Arc<[String]>) {
        let voice = voice_of(wrapping.size, wrapping.is_bold);

        self.make_room_for(2 * wrapping.text.len());

        let known = self.lines[voice]
            .entry(Box::from(wrapping.text))
            .or_default();

        if known.len() >= MOST_ACROSS {
            known.remove(0);
        }

        known.push(Lines {
            across: wrapping.across,
            most: wrapping.most,
            lines,
        });
    }

    fn make_room_for(&mut self, bytes: usize) {
        if self.kept >= MOST_KEPT || self.kept_bytes >= MOST_BYTES_KEPT {
            *self = Self {
                written_anew: self.written_anew,
                ..Self::default()
            };
        }

        self.kept += 1;
        self.kept_bytes += bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn across(text: &str, across: f32) -> Wrapping<'_> {
        Wrapping {
            text,
            size: Written::Plain,
            is_bold: false,
            across,
            most: 9,
        }
    }

    #[test]
    fn a_width_is_known_for_its_voice_and_until_the_fonts_are_others() {
        let mut widths = Widths::default();

        widths.keep_the_width("a", Written::Plain, false, 7.0);

        assert_eq!(widths.width_of("a", Written::Plain, false), Some(7.0));
        assert_eq!(widths.width_of("a", Written::Plain, true), None);
        assert_eq!(widths.width_of("a", Written::Small, false), None);
        assert_eq!(widths.width_of("b", Written::Plain, false), None);

        let widths = widths.written_with(1);

        assert_eq!(widths.width_of("a", Written::Plain, false), None);
    }

    #[test]
    fn lines_are_known_for_all_they_were_wrapped_by_and_for_the_last_widths_only() {
        let mut widths = Widths::default();
        let lines: Arc<[String]> = vec!["a".to_owned()].into();

        for nth in 0..2 * MOST_ACROSS {
            widths.keep_the_lines(&across("a", nth as f32), Arc::clone(&lines));
        }

        let last = across("a", (2 * MOST_ACROSS - 1) as f32);

        assert_eq!(widths.lines_of(&last), Some(lines));
        assert_eq!(widths.lines_of(&across("a", 0.0)), None);
        assert_eq!(widths.lines_of(&Wrapping { most: 1, ..last }), None);
        assert_eq!(
            widths.lines_of(&Wrapping {
                is_bold: true,
                ..last
            }),
            None
        );
    }

    #[test]
    fn no_more_is_kept_than_there_is_room_for() {
        let mut widths = Widths::default();

        for nth in 0..3 * MOST_KEPT {
            widths.keep_the_width(&nth.to_string(), Written::Plain, false, 1.0);

            assert!(widths.kept <= MOST_KEPT);
        }

        let long = "a".repeat(MOST_BYTES_KEPT / 8);

        for nth in 0..64 {
            widths.keep_the_lines(&across(&long, nth as f32), Arc::default());

            assert!(widths.kept_bytes < 2 * MOST_BYTES_KEPT);
        }
    }
}
