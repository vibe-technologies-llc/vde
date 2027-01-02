use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};

use cosmic_text::LayoutGlyph;
use unicode_script::{Script, UnicodeScript};
use vde_core::{Columns, LetterSpan, columns, is_read_leftward};

use super::{Fonts, Line, SetIn, Spoken, spans_of};
use crate::voice::Voice;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Written,
    Tab,
    Shown,
    Unseen,
}

#[derive(Default)]
struct Laid {
    letters: Vec<LetterSpan>,
    glyphs: Vec<LayoutGlyph>,
    width: f32,
}

impl Part {
    fn of(letter: char) -> Self {
        match letter {
            '\t' => Self::Tab,
            '\r' | '\n' => Self::Unseen,

            '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
                Self::Shown
            }

            letter if letter.is_control() => Self::Shown,
            _ => Self::Written,
        }
    }
}

impl Laid {
    fn blank(range: Range<usize>, width: f32, is_leftward: bool) -> Self {
        Self {
            letters: vec![LetterSpan {
                start: range.start,
                end: range.end,
                left: 0.0,
                right: width,
                is_leftward,
            }],
            glyphs: Vec::new(),
            width,
        }
    }

    fn moved(&mut self, along: f32, bytes: usize) {
        for letter in &mut self.letters {
            letter.start += bytes;
            letter.end += bytes;
            letter.left += along;
            letter.right += along;
        }

        for glyph in &mut self.glyphs {
            glyph.start += bytes;
            glyph.end += bytes;
            glyph.x += along;
        }
    }
}

impl Fonts {
    pub fn line_in_columns(&mut self, text: &str, voice: &Voice, set_in: Columns) -> Arc<Line> {
        let spoken = Spoken {
            set_in: Some(SetIn::from(set_in)),
            ..Spoken::from(voice)
        };

        self.kept_line(spoken, text, |fonts| {
            fonts.set_in_columns(text, voice, set_in)
        })
    }

    fn set_in_columns(&mut self, text: &str, voice: &Voice, set_in: Columns) -> Line {
        let tab = set_in.width * set_in.tab as f32;
        let mut pieces = Vec::new();
        let mut reached = 0.0;

        for (part, range) in parts_of(text) {
            let mut piece = match part {
                Part::Written => self.written_in_columns(&text[range.clone()], voice, set_in),
                Part::Shown => self.shown_in_columns(range.len(), voice, set_in),
                Part::Unseen => Laid::blank(0..range.len(), 0.0, set_in.is_leftward),

                Part::Tab => {
                    let stops = (reached / tab + 0.001).floor() + 1.0;

                    Laid::blank(0..range.len(), stops * tab - reached, set_in.is_leftward)
                }
            };

            piece.moved(0.0, range.start);
            reached += piece.width;
            pieces.push(piece);
        }

        let width = reached;
        let mut before = 0.0;
        let mut letters = Vec::new();
        let mut glyphs = Vec::new();

        for mut piece in pieces {
            let along = if set_in.is_leftward {
                width - before - piece.width
            } else {
                before
            };

            before += piece.width;
            piece.moved(along, 0);
            letters.append(&mut piece.letters);
            glyphs.append(&mut piece.glyphs);
        }

        Line {
            width,
            glyphs,
            axes: 0,
            letters: OnceLock::from(Arc::from(letters)),
        }
    }

    fn shown_in_columns(&mut self, bytes: usize, voice: &Voice, set_in: Columns) -> Laid {
        const IN_ITS_PLACE: &str = "·";

        let line = self.set(IN_ITS_PLACE, voice);
        let width = if set_in.are_kept {
            set_in.width
        } else {
            line.width
        };
        let mut laid = Laid::blank(0..bytes, width, set_in.is_leftward);

        laid.glyphs = line.glyphs;

        for glyph in &mut laid.glyphs {
            glyph.start = 0;
            glyph.end = bytes;
        }

        laid
    }

    fn written_in_columns(&mut self, text: &str, voice: &Voice, set_in: Columns) -> Laid {
        const FROM_THE_LEFT: &str = "\u{200e}";
        const FROM_THE_RIGHT: &str = "\u{200f}";

        let begins_leftward = is_read_leftward(text) == Some(true);
        let mark = match set_in.is_leftward {
            is_leftward if is_leftward == begins_leftward => "",
            true => FROM_THE_RIGHT,
            false => FROM_THE_LEFT,
        };
        let marked = [mark, text].concat();

        let mut line = self.set(&marked, voice);

        let mut letters: Vec<LetterSpan> = spans_of(&marked, &line.glyphs)
            .iter()
            .filter(|letter| letter.start >= mark.len())
            .map(|letter| LetterSpan {
                start: letter.start - mark.len(),
                end: letter.end - mark.len(),
                ..*letter
            })
            .collect();

        line.glyphs.retain(|glyph| glyph.start >= mark.len());

        for glyph in &mut line.glyphs {
            glyph.start -= mark.len();
            glyph.end -= mark.len();
        }

        let mut as_seen: Vec<usize> = (0..letters.len()).collect();

        as_seen.sort_by(|a, b| {
            let (a, b) = (&letters[*a], &letters[*b]);

            a.left.total_cmp(&b.left).then(a.right.total_cmp(&b.right))
        });

        let was: Vec<f32> = letters.iter().map(|letter| letter.left).collect();
        let mut width = 0.0;

        for at in as_seen {
            let letter = &mut letters[at];
            let taken = room_of(
                &text[letter.start..letter.end],
                letter.right - letter.left,
                set_in,
            );

            letter.left = width;
            width += taken;
            letter.right = width;
        }

        for glyph in &mut line.glyphs {
            let first = letters.partition_point(|letter| letter.end <= glyph.start);
            let covered = letters[first..]
                .partition_point(|letter| letter.start < glyph.end.max(glyph.start + 1));

            let along = (first..first + covered).map(|at| (was[at], letters[at].left));

            if let Some((from, to)) =
                along.reduce(|(from, to), (other, at)| (from.min(other), to.min(at)))
            {
                glyph.x += to - from;
            }
        }

        Laid {
            letters,
            glyphs: line.glyphs,
            width,
        }
    }
}

fn parts_of(text: &str) -> Vec<(Part, Range<usize>)> {
    let mut parts: Vec<(Part, Range<usize>)> = Vec::new();

    for (at, letter) in text.char_indices() {
        let part = Part::of(letter);
        let end = at + letter.len_utf8();

        match parts.last_mut() {
            Some((Part::Written, range)) if part == Part::Written => range.end = end,
            _ => parts.push((part, at..end)),
        }
    }

    parts
}

fn room_of(letter: &str, natural: f32, set_in: Columns) -> f32 {
    const A_LITTLE_OVER: f32 = 0.25;

    if !set_in.are_kept {
        return natural;
    }

    if is_a_picture(letter) {
        let first = letter.chars().next().map_or(0, columns) as f32;
        let taken = (natural / set_in.width - A_LITTLE_OVER).ceil();

        return taken.max(first) * set_in.width;
    }

    if keeps_to_columns(letter) {
        letter.chars().map(columns).sum::<usize>() as f32 * set_in.width
    } else {
        natural
    }
}

fn is_a_picture(letter: &str) -> bool {
    let is_a_wide_sign = letter
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '\u{2300}'..='\u{2bff}') && columns(first) == 2);

    is_a_wide_sign
        || letter
            .chars()
            .any(|part| matches!(part, '\u{fe0f}' | '\u{20e3}' | '\u{1f000}'..='\u{1faff}'))
}

fn keeps_to_columns(letter: &str) -> bool {
    const DRAWS_WORDS_OUT: char = '\u{640}';

    letter.chars().next().is_some_and(|first| {
        first != DRAWS_WORDS_OUT
            && matches!(
                first.script(),
                Script::Common
                    | Script::Inherited
                    | Script::Unknown
                    | Script::Latin
                    | Script::Greek
                    | Script::Cyrillic
                    | Script::Armenian
                    | Script::Georgian
                    | Script::Han
                    | Script::Hiragana
                    | Script::Katakana
                    | Script::Hangul
                    | Script::Bopomofo
                    | Script::Braille
            )
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use unicode_segmentation::UnicodeSegmentation;
    use vde_core::{Columns, LetterSpan};

    use crate::{
        fonts::Fonts,
        voice::{Family, Voice},
    };

    fn voice() -> Voice {
        Voice::of(Family::Fixed, 14.0)
    }

    fn set_in(fonts: &mut Fonts, is_leftward: bool) -> Columns {
        Columns {
            width: fonts.metrics(&voice()).width,
            tab: 4,
            are_kept: true,
            is_leftward,
        }
    }

    fn spans(text: &str, is_leftward: bool) -> (f32, Arc<[LetterSpan]>) {
        let mut fonts = Fonts::default();

        let columns = set_in(&mut fonts, is_leftward);
        let line = fonts.line_in_columns(text, &voice(), columns);

        (columns.width, line.letter_spans(text))
    }

    fn as_seen(text: &str, spans: &[LetterSpan]) -> String {
        let mut order: Vec<&LetterSpan> = spans.iter().collect();

        order.sort_by(|a, b| a.left.total_cmp(&b.left));
        order
            .iter()
            .map(|span| &text[span.start..span.end])
            .collect()
    }

    #[test]
    fn plain_letters_stand_in_their_columns_and_tabs_go_on_to_the_next_stop() {
        let text = "ab\té漢x\u{1}y";
        let (cell, spans) = spans(text, false);

        let placed: Vec<(&str, f32, f32)> = spans
            .iter()
            .map(|span| {
                (
                    &text[span.start..span.end],
                    span.left / cell,
                    span.right / cell,
                )
            })
            .collect();

        assert_eq!(
            placed,
            [
                ("a", 0.0, 1.0),
                ("b", 1.0, 2.0),
                ("\t", 2.0, 4.0),
                ("é", 4.0, 5.0),
                ("漢", 5.0, 7.0),
                ("x", 7.0, 8.0),
                ("\u{1}", 8.0, 9.0),
                ("y", 9.0, 10.0),
            ]
        );
    }

    #[test]
    fn what_is_read_from_the_right_keeps_that_order_among_plain_letters() {
        let text = "ab \u{5d0}\u{5d1}\u{5d2} cd";
        let (cell, spans) = spans(text, false);

        assert_eq!(as_seen(text, &spans), "ab \u{5d2}\u{5d1}\u{5d0} cd");
        assert_eq!(spans.len(), text.graphemes(true).count());
        assert!(spans.iter().all(|span| span.right > span.left), "{spans:?}");

        for span in &spans[7..] {
            assert!((span.right - span.left - cell).abs() < 0.01, "{spans:?}");
        }
    }

    #[test]
    fn a_line_from_the_right_counts_its_columns_from_there() {
        let text = "\u{5d0}\u{5d1}\tabc.";
        let (cell, spans) = spans(text, true);

        assert_eq!(as_seen(text, &spans), ".abc\t\u{5d1}\u{5d0}");

        let tab = spans
            .iter()
            .find(|span| &text[span.start..span.end] == "\t");
        let tab = tab.unwrap();
        let widest = spans.iter().map(|span| span.right).fold(0.0, f32::max);

        assert!((widest - tab.left - 4.0 * cell).abs() < 0.01, "{spans:?}");
    }

    #[test]
    fn letters_that_join_are_as_wide_as_they_are_joined() {
        let mut fonts = Fonts::default();

        let columns = set_in(&mut fonts, true);
        let joined = "\u{633}\u{644}\u{627}\u{645}";
        let apart = "\u{633} \u{644} \u{627} \u{645}";

        let whole = fonts.line_in_columns(joined, &voice(), columns).width;
        let spread = fonts.line_in_columns(apart, &voice(), columns).width;

        assert!(whole > 0.0);
        assert!(whole < spread - 2.0 * columns.width, "{whole} {spread}");
    }

    #[test]
    fn a_picture_of_several_people_takes_no_more_than_its_own_room() {
        let mut fonts = Fonts::default();

        if !fonts
            .families()
            .iter()
            .any(|family| family.contains("Emoji"))
        {
            return;
        }

        let columns = set_in(&mut fonts, false);
        let text = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{270c}\u{1f3fd}x";

        let line = fonts.line_in_columns(text, &voice(), columns);
        let spans = line.letter_spans(text);

        let wide: Vec<f32> = spans
            .iter()
            .map(|span| (span.right - span.left) / columns.width)
            .collect();

        assert_eq!(wide, [2.0, 2.0, 1.0]);
    }

    #[test]
    fn letters_of_their_own_widths_are_as_wide_as_the_font_has_them() {
        let mut fonts = Fonts::default();
        let voice = Voice::of(Family::Interface, 14.0);
        let columns = Columns {
            are_kept: false,
            ..set_in(&mut fonts, false)
        };

        let wide = fonts.line_in_columns("mmmm", &voice, columns).width;
        let narrow = fonts.line_in_columns("iiii", &voice, columns).width;

        assert!(wide > 2.0 * narrow, "{wide} {narrow}");
        assert_eq!(wide, fonts.line("mmmm", &voice).width);
    }
}
