use std::ops::Range;

use vde_widgets::{Ink, Rect};

use super::Pen;

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn write_a_name(&mut self, rect: Rect, name: &str, ink: Ink) -> f32 {
        let marks = self
            .sought
            .as_ref()
            .map(|words| sought_in(name, words))
            .unwrap_or_default();

        if marks.is_empty() {
            return self.on.left(rect, name, ink);
        }

        let marked = Ink {
            colour: self.on.wear.accent_ink,
            ..ink.bold()
        };
        let parts = parts_of(name, &marks);
        let width_of = |(part, is_marked): &(&str, bool)| {
            self.on
                .measure
                .width_as(ink.size, *is_marked || ink.is_bold, part)
        };

        let widths: Vec<f32> = parts.iter().map(width_of).collect();
        let whole: f32 = widths.iter().sum();

        if whole > rect.width {
            return self.on.left(rect, name, ink);
        }

        let mut x = rect.x;

        for ((part, is_marked), width) in parts.into_iter().zip(widths) {
            let at = Rect {
                x,
                width: width.ceil(),
                ..rect
            };

            self.on.left(at, part, if is_marked { marked } else { ink });
            x += width;
        }

        whole
    }
}

fn sought_in(name: &str, words: &[String]) -> Vec<Range<usize>> {
    let letters: Vec<(usize, char)> = name
        .char_indices()
        .map(|(place, letter)| (place, letter.to_lowercase().next().unwrap_or(letter)))
        .collect();
    let end_of = |after: usize| letters.get(after).map_or(name.len(), |(place, _)| *place);

    let mut marks: Vec<Range<usize>> = words
        .iter()
        .filter_map(|word| {
            let word: Vec<char> = word.chars().collect();
            let fits = |at: &[(usize, char)]| at.iter().map(|(_, letter)| letter).eq(&word);

            let first = (!word.is_empty())
                .then(|| letters.windows(word.len()).position(fits))
                .flatten()?;

            Some(letters[first].0..end_of(first + word.len()))
        })
        .collect();

    marks.sort_unstable_by_key(|mark| mark.start);
    marks.dedup_by(|next, before| {
        let meets = next.start <= before.end;

        if meets {
            before.end = before.end.max(next.end);
        }

        meets
    });
    marks
}

fn parts_of<'a>(name: &'a str, marks: &[Range<usize>]) -> Vec<(&'a str, bool)> {
    let mut parts = Vec::with_capacity(2 * marks.len() + 1);
    let mut from = 0;

    for mark in marks {
        parts.extend([
            (&name[from..mark.start], false),
            (&name[mark.clone()], true),
        ]);
        from = mark.end;
    }

    parts.push((&name[from..], false));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

#[cfg(test)]
mod tests {
    use super::{parts_of, sought_in};

    fn told(name: &str, words: &[&str]) -> Vec<(String, bool)> {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();

        parts_of(name, &sought_in(name, &words))
            .into_iter()
            .map(|(part, is_marked)| (part.to_owned(), is_marked))
            .collect()
    }

    #[test]
    fn the_letters_that_were_sought_are_marked_and_the_others_are_not() {
        let plain = |part: &str| (part.to_owned(), false);
        let marked = |part: &str| (part.to_owned(), true);

        assert_eq!(
            told("Natural scrolling", &["scroll"]),
            [plain("Natural "), marked("scroll"), plain("ing")]
        );
        assert_eq!(
            told("Scrolling speed", &["sp", "scroll"]),
            [marked("Scroll"), plain("ing "), marked("sp"), plain("eed")]
        );
        assert_eq!(told("Scale", &["scal", "ale"]), [marked("Scale")]);
        assert_eq!(
            told("Größe", &["öß"]),
            [plain("Gr"), marked("öß"), plain("e")]
        );
        assert_eq!(told("Volume", &["x"]), [plain("Volume")]);
    }
}
