use std::{borrow::Cow, fmt, sync::Arc};

use unicode_segmentation::UnicodeSegmentation;
use vde_core::{Columns, LetterSpan, columns};

use crate::shape::Lettered;

pub const HUGE_BY_LARGE: f32 = 3.6;
pub const DISPLAY_BY_LARGE: f32 = 2.4;
pub const CLOCK_BY_LARGE: f32 = 1.85;
pub const EMOJI_BY_LARGE: f32 = 1.15;
pub const HEADING_BY_PLAIN: f32 = 14.5 / 13.0;
pub const TITLE_BY_PLAIN: f32 = 16.0 / 13.0;
pub const WELCOME_BY_LARGE: f32 = 1.2;
pub const OF_A_PICTURE: f32 = 10.5 / 13.0;
pub const OF_A_SMALL_PICTURE: f32 = 7.3 / 13.0;
pub const POINTS_OF_A_CELL: f32 = 9.75;
const LOST_BY_ROUNDING: f32 = 1.1;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn holds(&self, x: f32, y: f32) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn inset(&self, by: f32) -> Self {
        Self {
            x: self.x + by,
            y: self.y + by,
            width: (self.width - 2.0 * by).max(0.0),
            height: (self.height - 2.0 * by).max(0.0),
        }
    }

    pub fn moved(&self, x: f32, y: f32) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..*self
        }
    }

    pub fn turned_round(&self) -> Self {
        Self {
            x: self.right(),
            width: -self.width,
            ..*self
        }
    }

    pub fn centered(&self, width: f32, height: f32) -> Self {
        Self {
            x: (self.x + (self.width - width) / 2.0).round(),
            y: (self.y + (self.height - height) / 2.0).round(),
            width,
            height,
        }
    }

    pub fn shared_with(&self, other: &Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);

        Self {
            x,
            y,
            width: (self.right().min(other.right()) - x).max(0.0),
            height: (self.bottom().min(other.bottom()) - y).max(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Size {
    OfASmallPicture,
    OfAPicture,
    Small,
    #[default]
    Plain,
    Heading,
    Title,
    Large,
    Welcome,
    Emoji,
    Huge,
    Display,
    Clock,
    Fixed,
    Code,
}

impl Size {
    pub const fn is_fixed(self) -> bool {
        matches!(self, Self::Fixed | Self::Code)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowFont {
    Cells(f32),
    Interface,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wrapping<'a> {
    pub text: &'a str,
    pub size: Size,
    pub is_bold: bool,
    pub across: f32,
    pub most: usize,
}

pub trait Ruler: fmt::Debug + Send + Sync {
    fn width_of(&self, text: &str, size: Size, is_bold: bool) -> f32;

    fn cells_at(&self, _share: f32) -> Option<Letters> {
        None
    }

    fn cells_of(&self, _lettered: &Lettered) -> Option<Letters> {
        None
    }

    fn lines_of(
        &self,
        _wrapping: Wrapping<'_>,
        wrapped: &dyn Fn() -> Vec<String>,
    ) -> Arc<[String]> {
        wrapped().into()
    }

    fn letter_spans(&self, _text: &str, _size: Size, _is_bold: bool) -> Option<Arc<[LetterSpan]>> {
        None
    }

    fn spans_in_columns(
        &self,
        _text: &str,
        _font: RowFont,
        _columns: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        None
    }

    fn bold_spans_in_columns(
        &self,
        _text: &str,
        _font: RowFont,
        _columns: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letters {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub capital: f32,
}

#[derive(Clone, Debug)]
pub struct Measure {
    pub scale: f32,
    pub small: Letters,
    pub plain: Letters,
    pub large: Letters,
    pub fixed: Letters,
    pub code: Letters,
    pub ruler: Option<Arc<dyn Ruler>>,
}

#[derive(Debug)]
struct SizedRuler {
    inner: Arc<dyn Ruler>,
    size: Size,
    is_bold: bool,
}

impl SizedRuler {
    const fn mapped(&self, size: Size, is_bold: bool) -> (Size, bool) {
        if matches!(size, Size::Plain) {
            (self.size, is_bold || self.is_bold)
        } else {
            (size, is_bold)
        }
    }
}

impl Ruler for SizedRuler {
    fn width_of(&self, text: &str, size: Size, is_bold: bool) -> f32 {
        let (size, is_bold) = self.mapped(size, is_bold);

        self.inner.width_of(text, size, is_bold)
    }

    fn cells_at(&self, share: f32) -> Option<Letters> {
        self.inner.cells_at(share)
    }

    fn cells_of(&self, lettered: &Lettered) -> Option<Letters> {
        self.inner.cells_of(lettered)
    }

    fn lines_of(&self, wrapping: Wrapping<'_>, wrapped: &dyn Fn() -> Vec<String>) -> Arc<[String]> {
        let (size, is_bold) = self.mapped(wrapping.size, wrapping.is_bold);

        self.inner.lines_of(
            Wrapping {
                size,
                is_bold,
                ..wrapping
            },
            wrapped,
        )
    }

    fn letter_spans(&self, text: &str, size: Size, is_bold: bool) -> Option<Arc<[LetterSpan]>> {
        let (size, is_bold) = self.mapped(size, is_bold);

        self.inner.letter_spans(text, size, is_bold)
    }

    fn spans_in_columns(
        &self,
        text: &str,
        font: RowFont,
        columns: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        self.inner.spans_in_columns(text, font, columns)
    }

    fn bold_spans_in_columns(
        &self,
        text: &str,
        font: RowFont,
        columns: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        self.inner.bold_spans_in_columns(text, font, columns)
    }
}

impl Letters {
    fn larger(self, by: f32) -> Self {
        let of = |length: f32| (length * by).round();

        Self {
            width: of(self.width),
            height: of(self.height),
            baseline: of(self.baseline),
            capital: self.capital * by,
        }
    }

    pub fn like(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            baseline: (height * 0.78).round(),
            capital: (height * 0.56).round(),
        }
    }

    pub fn top_within(&self, y: f32, height: f32) -> f32 {
        y.round() + ((height + self.capital) / 2.0).round() - self.baseline
    }
}

impl Measure {
    pub fn like(scale: f32, width: f32, height: f32) -> Self {
        let letters = |share: f32| Letters::like((width * share).round(), (height * share).round());

        Self {
            scale,
            small: letters(0.9),
            plain: letters(1.0),
            large: letters(1.6),
            fixed: letters(1.2),
            code: letters(0.9),
            ruler: None,
        }
    }

    pub fn of(&self, length: f32) -> f32 {
        (length * self.scale).round()
    }

    pub fn as_plain(&self, size: Size, is_bold: bool) -> Self {
        if size == Size::Plain && !is_bold {
            return self.clone();
        }

        let ruler = if size.is_fixed() {
            None
        } else {
            self.ruler.as_ref().map(|inner| {
                Arc::new(SizedRuler {
                    inner: Arc::clone(inner),
                    size,
                    is_bold,
                }) as Arc<dyn Ruler>
            })
        };

        Self {
            plain: self.letters(size),
            ruler,
            ..self.clone()
        }
    }

    pub fn cells(&self, share: f32) -> Letters {
        self.ruler
            .as_ref()
            .and_then(|ruler| ruler.cells_at(share))
            .unwrap_or_else(|| self.fixed.larger(share))
    }

    pub fn cells_of(&self, lettered: &Lettered) -> Letters {
        self.ruler
            .as_ref()
            .and_then(|ruler| ruler.cells_of(lettered))
            .unwrap_or_else(|| self.fixed.larger(lettered.points / POINTS_OF_A_CELL))
    }

    pub fn letters(&self, size: Size) -> Letters {
        match size {
            Size::OfASmallPicture => self.plain.larger(OF_A_SMALL_PICTURE),
            Size::OfAPicture => self.plain.larger(OF_A_PICTURE),
            Size::Small => self.small,
            Size::Plain => self.plain,
            Size::Heading => self.plain.larger(HEADING_BY_PLAIN),
            Size::Title => self.plain.larger(TITLE_BY_PLAIN),
            Size::Large => self.large,
            Size::Welcome => self.large.larger(WELCOME_BY_LARGE),
            Size::Emoji => self.large.larger(EMOJI_BY_LARGE),
            Size::Huge => self.large.larger(HUGE_BY_LARGE),
            Size::Display => self.large.larger(DISPLAY_BY_LARGE),
            Size::Clock => self.large.larger(CLOCK_BY_LARGE),
            Size::Fixed => self.fixed,
            Size::Code => self.code,
        }
    }

    pub fn width_of(&self, text: &str) -> f32 {
        self.width_in(Size::Plain, text)
    }

    pub fn width_in(&self, size: Size, text: &str) -> f32 {
        self.width_as(size, false, text)
    }

    pub fn width_as(&self, size: Size, is_bold: bool, text: &str) -> f32 {
        match &self.ruler {
            Some(ruler) if !size.is_fixed() => ruler.width_of(text, size, is_bold).ceil(),
            _ => text.chars().map(columns).sum::<usize>() as f32 * self.letters(size).width,
        }
    }

    pub fn letter_spans(&self, text: &str) -> Arc<[LetterSpan]> {
        let shaped = self
            .ruler
            .as_ref()
            .and_then(|ruler| ruler.letter_spans(text, Size::Plain, false));

        shaped.unwrap_or_else(|| {
            let mut column = 0usize;

            text.grapheme_indices(true)
                .map(|(start, letter)| {
                    let end = start + letter.len();
                    let left = column as f32 * self.plain.width;

                    column += letter.chars().map(columns).sum::<usize>();

                    let right = column as f32 * self.plain.width;

                    LetterSpan {
                        start,
                        end,
                        left,
                        right,
                        is_leftward: false,
                    }
                })
                .collect()
        })
    }

    pub fn fitted(&self, text: &str, width: f32) -> String {
        self.fitted_in(Size::Plain, text, width)
    }

    pub fn fitted_in(&self, size: Size, text: &str, width: f32) -> String {
        self.fitted_as(size, false, text, width)
    }

    pub fn is_cut(&self, size: Size, is_bold: bool, text: &str, width: f32) -> bool {
        !text.is_empty() && self.width_as(size, is_bold, text) > width + LOST_BY_ROUNDING
    }

    pub fn fitted_as(&self, size: Size, is_bold: bool, text: &str, width: f32) -> String {
        self.fitted_with_its_width(size, is_bold, text, width)
            .0
            .into_owned()
    }

    pub fn fitted_with_its_width<'a>(
        &self,
        size: Size,
        is_bold: bool,
        text: &'a str,
        width: f32,
    ) -> (Cow<'a, str>, f32) {
        const CUT: char = '…';

        let whole = self.width_as(size, is_bold, text);

        if whole <= width + LOST_BY_ROUNDING {
            return (Cow::Borrowed(text), whole);
        }

        let cut_at = |end: usize| format!("{}{CUT}", &text[..end]);
        let end = longest(text, |end| {
            self.width_as(size, is_bold, &cut_at(end)) <= width
        });

        let fitted = end.map(cut_at).unwrap_or_default();
        let taken = self.width_as(size, is_bold, &fitted);

        (Cow::Owned(fitted), taken)
    }

    pub fn wrapped(&self, size: Size, text: &str, width: f32, most: usize) -> Arc<[String]> {
        self.wrapped_as(Wrapping {
            text,
            size,
            is_bold: false,
            across: width,
            most,
        })
    }

    pub fn wrapped_as(&self, wrapping: Wrapping<'_>) -> Arc<[String]> {
        let Wrapping {
            text,
            size,
            is_bold,
            across,
            most,
        } = wrapping;

        let anew = || {
            wrapped(text, across + LOST_BY_ROUNDING, most, |text| {
                self.width_as(size, is_bold, text)
            })
        };

        match &self.ruler {
            Some(ruler) if !size.is_fixed() => ruler.lines_of(wrapping, &anew),
            _ => anew().into(),
        }
    }

    pub fn start_that_fits<'a>(
        &self,
        size: Size,
        is_bold: bool,
        text: &'a str,
        width: f32,
    ) -> &'a str {
        let end = longest(text, |end| {
            self.width_as(size, is_bold, &text[..end]) <= width
        });

        &text[..end.unwrap_or(0)]
    }

    pub fn fitted_at_both_ends(&self, text: &str, width: f32, is_bold: bool) -> String {
        let width_of = |text: &str| self.width_as(Size::Plain, is_bold, text);

        if width_of(text) <= width + LOST_BY_ROUNDING {
            return text.to_owned();
        }

        let start = self.fitted_as(Size::Plain, is_bold, text, width * 0.4);
        let mut places: Vec<usize> = text.char_indices().map(|(place, _)| place).collect();

        places.push(text.len());

        let first = places
            .partition_point(|place| width_of(&format!("{start}{}", &text[*place..])) > width);

        format!(
            "{start}{}",
            places.get(first).map_or("", |place| &text[*place..])
        )
    }
}

pub fn wrapped(
    text: &str,
    across: f32,
    most: usize,
    width_of: impl Fn(&str) -> f32,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();

    for line in text.lines() {
        let mut row = String::new();

        for word in words_and_amounts(line) {
            let mut word = word;

            if !row.is_empty() && width_of(&format!("{row} {word}")) > across {
                lines.push(std::mem::take(&mut row));
            }

            while width_of(word) > across {
                let end = longest(word, |end| width_of(&word[..end]) <= across)
                    .unwrap_or(0)
                    .max(word.chars().next().map_or(0, char::len_utf8));

                lines.push(word[..end].to_owned());
                word = &word[end..];
            }

            if word.is_empty() {
                continue;
            }

            if !row.is_empty() {
                row.push(' ');
            }

            row.push_str(word);
        }

        lines.push(row);
    }

    lines.truncate(most);
    lines
}

fn words_and_amounts(line: &str) -> Vec<&str> {
    let is_a_number = |word: &str| {
        word.ends_with(|last: char| last.is_ascii_digit())
            && word.starts_with(|first: char| first.is_ascii_digit())
    };
    let is_a_unit = |word: &str| {
        let word = word.trim_end_matches([',', '.', ')']);
        let size = word.strip_suffix("/s").unwrap_or(word);

        matches!(word, "%" | "°C" | "°F")
            || matches!(
                size,
                "B" | "kB" | "MB" | "GB" | "TB" | "KiB" | "MiB" | "GiB" | "TiB"
            )
    };

    let mut all: Vec<&str> = Vec::new();
    let mut began = 0;
    let mut before = "";

    for word in line.split_whitespace() {
        let at = word.as_ptr().addr() - line.as_ptr().addr();

        if is_a_number(before) && is_a_unit(word) {
            all.pop();
            all.push(&line[began..at + word.len()]);
        } else {
            began = at;
            all.push(word);
        }

        before = word;
    }

    all
}

pub fn longest(text: &str, fits: impl Fn(usize) -> bool) -> Option<usize> {
    let mut places: Vec<usize> = text.char_indices().map(|(place, _)| place).collect();

    places.push(text.len());

    let count = places.partition_point(|place| fits(*place));

    count.checked_sub(1).map(|last| places[last])
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use super::{HUGE_BY_LARGE, Letters, Measure, Rect, Ruler, Size, columns, wrapped};

    #[derive(Debug)]
    struct Uneven;

    impl Ruler for Uneven {
        fn width_of(&self, text: &str, size: Size, is_bold: bool) -> f32 {
            let share = |letter: char| match letter {
                'i' | 'l' | 'j' | '.' | ' ' | '1' => 0.32,
                'm' | 'w' | '%' | '…' | '?' => 0.93,
                _ => 0.61,
            };
            let pixels = match size {
                Size::Small => 12.0,
                Size::Large => 20.0,
                _ => 13.0,
            };

            let weight = if is_bold { 1.08 } else { 1.0 };

            text.chars().map(share).sum::<f32>() * pixels * weight
        }
    }

    pub fn uneven() -> Measure {
        Measure {
            ruler: Some(Arc::new(Uneven)),
            ..Measure::like(1.0, 8.0, 16.0)
        }
    }

    fn measure() -> Measure {
        Measure::like(1.0, 10.0, 20.0)
    }

    #[test]
    fn words_in_a_place_of_their_own_width_are_whole_wherever_it_lies() {
        for scale in [1.0, 1.25, 1.5, 1.75] {
            let measure = Measure::like(scale, 8.0 * scale, 16.0 * scale);

            for left in 0..400_u16 {
                let left = f32::from(left) * 1.37;
                let text = "Fingerprint does not match";

                let whole = Rect::new(left, 0.0, measure.of(20.0) + measure.width_of(text), 20.0);
                let width = whole.right() - (left + measure.of(14.0) + measure.of(6.0));

                assert_eq!(measure.fitted(text, width), text);
                assert_eq!(*measure.wrapped(Size::Plain, text, width, 3), [text]);
            }
        }
    }

    #[test]
    fn capitals_have_as_much_room_above_as_below_to_the_pixel() {
        for (height, capital) in [(26.0, 9.0), (28.0, 10.0), (57.0, 9.0), (34.0, 9.45)] {
            let letters = Letters {
                width: 8.0,
                height: 17.0,
                baseline: 13.0,
                capital,
            };

            let above = letters.top_within(0.0, height) + letters.baseline - letters.capital;
            let below = height - above - capital;

            assert!((below - above).abs() <= 1.0, "{height} {capital}");
        }
    }

    #[test]
    fn huge_letters_are_large_ones_seen_from_nearer() {
        let measure = measure();
        let (large, huge) = (measure.letters(Size::Large), measure.letters(Size::Huge));

        assert_eq!(huge.height, (large.height * HUGE_BY_LARGE).round());
        assert_eq!(huge.width, (large.width * HUGE_BY_LARGE).round());
    }

    #[test]
    fn text_too_wide_is_cut_with_a_mark_and_still_fits() {
        for (text, width, expected) in [
            ("short", 50.0, "short"),
            ("longer", 50.0, "long…"),
            ("漢字漢字", 50.0, "漢字…"),
            ("漢字漢字", 40.0, "漢…"),
            ("any", 5.0, ""),
        ] {
            let fitted = measure().fitted(text, width);

            assert_eq!(fitted, expected);
            assert!(measure().width_of(&fitted) <= width);
        }
    }

    #[test]
    fn a_title_too_wide_keeps_its_start_and_more_of_its_end() {
        let fitted = measure().fitted_at_both_ends("me@here:/a/long/way/down", 100.0, false);

        assert_eq!(fitted, "me@…y/down");
        assert_eq!(measure().fitted_at_both_ends("short", 50.0, false), "short");
        assert!(
            measure().width_of(&measure().fitted_at_both_ends("漢字漢字漢字", 70.0, false)) <= 70.0
        );
    }

    fn cells(text: &str) -> f32 {
        text.chars().map(columns).sum::<usize>() as f32
    }

    #[test]
    fn a_text_is_broken_between_words_and_a_word_too_long_wherever_it_must() {
        assert_eq!(
            wrapped("the font is not installed", 11.0, 9, cells),
            ["the font is", "not", "installed"]
        );
        assert_eq!(
            wrapped("/a/very/long/path x", 8.0, 9, cells),
            ["/a/very/", "long/pat", "h x"]
        );
        assert_eq!(wrapped("漢字漢字", 5.0, 9, cells), ["漢字", "漢字"]);
        assert_eq!(wrapped("a b c", 1.0, 2, cells), ["a", "b"]);
    }

    #[test]
    fn an_amount_is_never_parted_from_its_unit() {
        assert_eq!(
            wrapped("3.1 GB of 8.0 GB · 43 °C", 20.0, 9, cells),
            ["3.1 GB of 8.0 GB ·", "43 °C"]
        );
        assert_eq!(
            wrapped("at 47 MB/s, then", 10.0, 9, cells),
            ["at", "47 MB/s,", "then"]
        );
        assert_eq!(
            wrapped("take 3 B sides", 7.0, 9, cells),
            ["take", "3 B", "sides"]
        );
    }

    #[test]
    fn a_rectangle_holds_its_first_corner_and_not_its_last() {
        let rect = Rect::new(10.0, 10.0, 5.0, 5.0);

        assert!(rect.holds(10.0, 10.0));
        assert!(!rect.holds(15.0, 15.0));
        assert_eq!(
            rect.shared_with(&Rect::new(12.0, 0.0, 10.0, 12.0)),
            Rect::new(12.0, 10.0, 3.0, 2.0)
        );
        assert_eq!(
            rect.shared_with(&Rect::new(90.0, 90.0, 1.0, 1.0)).width,
            0.0
        );
    }
}
