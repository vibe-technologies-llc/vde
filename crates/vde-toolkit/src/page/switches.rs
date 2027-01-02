use std::rc::Rc;

use vde_widgets::{Along, Entry, Glider, Icon, Ink, Measure, Rect, Size, Touch, mixed, options_in};

use super::{Deed, ICON, Pen};
use crate::{
    element::{Choice, Menus},
    heard::Label,
};

pub const TALL: f32 = 32.0;

const BETWEEN_WORDS: f32 = 20.0;
const LEAST_BETWEEN_WORDS: f32 = 10.0;
const LINE: f32 = 2.0;

pub struct Laid {
    pub words: Vec<Rect>,
    pub parts: Vec<Rect>,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_pages(
        &mut self,
        choices: &[Choice<M>],
        chosen: Option<usize>,
        rect: Rect,
        who: u64,
    ) {
        const A_STRIP_IS_WIDER_BY: f32 = 1.3;

        let wear = *self.on.wear;
        let thin = self.on.thin();
        let names: Vec<&str> = choices.iter().map(|choice| choice.text.as_str()).collect();
        let wanted = wide_of_pages(names.iter().copied(), self.on.measure);

        if rect.width > wanted * A_STRIP_IS_WIDER_BY {
            let hairline = Rect {
                y: rect.bottom() - thin,
                height: thin,
                ..rect
            };

            self.on.fill(hairline, wear.line, 0.0);
        }

        let rect = Rect {
            width: rect.width.min(wanted),
            ..rect
        };
        let Laid { words, parts } = laid(&names, rect, self.on.measure);

        for (place, ((choice, word), part)) in choices.iter().zip(&words).zip(&parts).enumerate() {
            let touch = self.touch_of_a_part(who, *part);
            let tone = self.colour_of(choice.tone);

            let colour = if chosen == Some(place) || touch != Touch::Rest {
                tone
            } else {
                wear.faint
            };

            self.on
                .middle(*word, &choice.text, Ink::of(colour, self.behind));
            self.light_the_line_under((who, place), *word, touch);
        }

        if let Some(word) = chosen.and_then(|chosen| words.get(chosen)) {
            self.draw_the_line_under(*word, Glider::Of(who));
        }

        self.call(who, || {
            Label::default().of_choices(choices.iter().map(|choice| choice.text.as_str()))
        });
        self.ring(who, rect);
        self.target(
            who,
            rect,
            Deed::Choose {
                means: choices.iter().map(|choice| choice.means.clone()).collect(),
                chosen,
                parts,
            },
            None,
        );
    }

    fn line_under(&self, word: Rect) -> Rect {
        let tall = self.on.of(LINE).round().max(self.on.thin());

        Rect {
            y: word.bottom() - tall,
            height: tall,
            ..word
        }
    }

    fn draw_the_line_under(&mut self, word: Rect, who: Glider) {
        let line = self.line_under(word);
        let colour = self.on.wear.accent_ink;

        self.on
            .gliding(who, Along::Across, line, colour, line.height / 2.0);
    }

    fn light_the_line_under(&mut self, who: (u64, usize), word: Rect, touch: Touch) {
        const SEEN: f32 = 0.25;

        let line = self.line_under(word);
        let over = mixed(self.behind, self.on.wear.text, SEEN);

        self.light_a_part(who, line, (self.behind, over), line.height / 2.0, touch);
    }

    fn room_of_an_icon(&self, part: Rect) -> Rect {
        part.centered(self.on.of(ICON + 2.0), part.height)
    }

    pub(super) fn draw_icons(
        &mut self,
        who: u64,
        options: &[(Icon, M)],
        chosen: Option<usize>,
        rect: Rect,
    ) -> Deed<M> {
        let wear = *self.on.wear;
        let parts = options_in(options.len(), rect);

        for (place, ((icon, _), part)) in options.iter().zip(&parts).enumerate() {
            let touch = self.touch_of_a_part(who, *part);
            let ink = if chosen == Some(place) || touch != Touch::Rest {
                wear.text
            } else {
                wear.faint
            };

            self.on.icon_within(*part, ICON, *icon, ink, self.behind);
            self.light_the_line_under((who, place), self.room_of_an_icon(*part), touch);
        }

        if let Some(part) = chosen.and_then(|chosen| parts.get(chosen)) {
            self.draw_the_line_under(self.room_of_an_icon(*part), Glider::Of(who));
        }

        Deed::Choose {
            means: options.iter().map(|(_, means)| means.clone()).collect(),
            chosen,
            parts,
        }
    }
}

pub fn menu_of_a_choice<M: Clone + 'static>(
    options: &[(String, M)],
    chosen: Option<usize>,
) -> Menus<M> {
    let options = options.to_vec();

    Rc::new(move || {
        let entries = options
            .iter()
            .enumerate()
            .map(|(place, (text, means))| Entry {
                means: means.clone(),
                icon: if chosen == Some(place) {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: text.clone(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    })
}

pub fn wide_of_pages<'a>(names: impl Iterator<Item = &'a str>, measure: &Measure) -> f32 {
    let widths = widths_of(names, measure);
    let between = measure.of(BETWEEN_WORDS) * widths.len().saturating_sub(1) as f32;

    widths.iter().sum::<f32>() + between
}

fn laid(names: &[&str], within: Rect, measure: &Measure) -> Laid {
    let widths = widths_of(names.iter().copied(), measure);
    let gaps = widths.len().saturating_sub(1).max(1) as f32;

    let between = ((within.width - widths.iter().sum::<f32>()) / gaps)
        .min(measure.of(BETWEEN_WORDS))
        .floor();

    if between < measure.of(LEAST_BETWEEN_WORDS) && widths.len() > 1 {
        let parts = options_in(names.len(), within);
        let words = parts
            .iter()
            .map(|part| {
                let apart = measure.of(LEAST_BETWEEN_WORDS);

                Rect {
                    width: (part.width - apart).max(0.0),
                    ..*part
                }
            })
            .collect();

        return Laid { words, parts };
    }

    let mut left = within.x;

    let words: Vec<Rect> = widths
        .into_iter()
        .map(|width| {
            let from = left;

            left += width + between;
            Rect {
                x: from,
                width,
                ..within
            }
        })
        .collect();
    let parts = words
        .iter()
        .enumerate()
        .map(|(place, word)| {
            let from = if place == 0 {
                word.x
            } else {
                word.x - between / 2.0
            };
            let to = if place + 1 == words.len() {
                word.right()
            } else {
                word.right() + between / 2.0
            };

            Rect {
                x: from,
                width: to - from,
                ..*word
            }
        })
        .collect();

    Laid { words, parts }
}

fn widths_of<'a>(names: impl Iterator<Item = &'a str>, measure: &Measure) -> Vec<f32> {
    names
        .map(|name| measure.width_in(Size::Plain, name).ceil())
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Icon, Measure, Rect};

    use super::{laid, menu_of_a_choice, wide_of_pages};

    #[test]
    fn words_stand_side_by_side_from_the_left_and_their_parts_leave_no_gap() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let names = ["General", "Permissions", "Details"];

        let wide = wide_of_pages(names.into_iter(), &measure);

        for width in [wide + 200.0, wide, wide - 15.0, wide / 2.0] {
            let within = Rect::new(12.0, 0.0, width, 32.0);
            let laid = laid(&names, within, &measure);

            assert!((laid.words[0].x - 12.0).abs() < 0.01);
            assert!(laid.parts[2].right() <= within.right() + 0.01);
            assert!(
                laid.parts
                    .windows(2)
                    .all(|pair| (pair[0].right() - pair[1].x).abs() < 1.1)
            );
            assert!(
                laid.words
                    .windows(2)
                    .all(|pair| pair[1].x - pair[0].right() >= 9.0)
            );
        }
    }

    #[test]
    fn the_menu_of_a_choice_marks_the_chosen_one_alone() {
        let options =
            [("Fill", 1), ("Fit", 2), ("Tile", 3)].map(|(text, means)| (text.to_owned(), means));
        let entries = menu_of_a_choice(&options, Some(1))().concat();

        assert_eq!(
            entries.iter().map(|entry| entry.means).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(
            entries.iter().map(|entry| entry.icon).collect::<Vec<_>>(),
            [Icon::Blank, Icon::Check, Icon::Blank]
        );
    }
}
