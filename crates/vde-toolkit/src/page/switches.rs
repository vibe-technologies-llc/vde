use vde_widgets::{Along, Glider, Icon, Ink, Measure, Rect, Size, Touch, mixed, options_in};

use super::{Deed, ICON, Pen};
use crate::{
    element::{Choice, Offer, Offers},
    heard::Label,
    words,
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
        const A_STRIP_IS_WIDER_BY: f32 = 1.05;

        let wear = *self.on.wear;
        let thin = self.on.thin();
        let names: Vec<&str> = choices.iter().map(|choice| choice.text.as_str()).collect();
        let wanted = wide_of_pages(names.iter().copied(), self.on.measure);

        let stands_upright = is_upright(names.len(), rect, wanted, self.on.measure);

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
        let Laid { words, parts } = if stands_upright {
            laid_upright(&names, rect, self.on.measure)
        } else {
            laid(&names, rect, self.on.measure)
        };
        let along = if stands_upright {
            Along::Both
        } else {
            Along::Across
        };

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
            self.draw_the_line_under(*word, (Glider::Of(who), along));
        }

        self.call(who, || {
            Label::default().of_choices(choices.iter().map(|choice| choice.text.as_str()))
        });
        self.ring(who, rect);

        let any_cut = choices
            .iter()
            .zip(&words)
            .any(|(choice, word)| self.on.measure.width_of(&choice.text) > word.width);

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

        if any_cut
            && let Some(target) = self.targets.last_mut()
            && target.told.is_none()
        {
            target.told = Some(names.join(" · "));
        }
    }

    fn line_under(&self, word: Rect) -> Rect {
        let tall = self.on.of(LINE).round().max(self.on.thin());

        Rect {
            y: word.bottom() - tall,
            height: tall,
            ..word
        }
    }

    fn draw_the_line_under(&mut self, word: Rect, (who, along): (Glider, Along)) {
        let line = self.line_under(word);
        let colour = self.on.wear.accent_ink;

        self.on.gliding(who, along, line, colour, line.height / 2.0);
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
            self.draw_the_line_under(
                self.room_of_an_icon(*part),
                (Glider::Of(who), Along::Across),
            );
        }

        Deed::Choose {
            means: options.iter().map(|(_, means)| means.clone()).collect(),
            chosen,
            parts,
        }
    }
}

pub fn offers_of_a_choice<M: Clone>(options: &[(String, M)], chosen: Option<usize>) -> Offers<M> {
    Offers {
        all: options
            .iter()
            .map(|(text, means)| Offer {
                text: text.clone(),
                picture: None,
                means: means.clone(),
            })
            .collect(),
        chosen,
        unless_chosen: words::custom_value().to_owned(),
    }
}

pub fn wide_of_pages<'a>(names: impl Iterator<Item = &'a str>, measure: &Measure) -> f32 {
    let widths = widths_of(names, measure);
    let between = measure.of(BETWEEN_WORDS) * widths.len().saturating_sub(1) as f32;

    widths.iter().sum::<f32>() + between
}

fn shared_out(widths: Vec<f32>, room: f32) -> Vec<f32> {
    let mut sorted = widths.clone();

    sorted.sort_by(f32::total_cmp);

    let mut left = room;
    let mut most = f32::MAX;

    for (place, width) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - place) as f32;

        if *width > share {
            most = share.floor().max(1.0);
            break;
        }

        left -= width;
    }

    widths.into_iter().map(|width| width.min(most)).collect()
}

fn laid(names: &[&str], within: Rect, measure: &Measure) -> Laid {
    let widths = widths_of(names.iter().copied(), measure);
    let gaps = widths.len().saturating_sub(1).max(1) as f32;

    let between = ((within.width - widths.iter().sum::<f32>()) / gaps)
        .min(measure.of(BETWEEN_WORDS))
        .floor();

    let least = measure.of(LEAST_BETWEEN_WORDS);
    let (widths, between) = if between < least && widths.len() > 1 {
        (shared_out(widths, within.width - least * gaps), least)
    } else {
        (widths, between)
    };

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

fn is_upright(names: usize, within: Rect, wanted: f32, measure: &Measure) -> bool {
    const LEAST: f32 = 24.0;

    names > 1 && within.width < wanted && within.height >= measure.of(LEAST) * names as f32
}

fn laid_upright(names: &[&str], within: Rect, measure: &Measure) -> Laid {
    let tall = (within.height / names.len().max(1) as f32).floor();
    let parts: Vec<Rect> = (0..names.len())
        .map(|place| Rect {
            y: within.y + tall * place as f32,
            height: tall,
            ..within
        })
        .collect();
    let words = parts
        .iter()
        .zip(widths_of(names.iter().copied(), measure))
        .map(|(part, width)| part.centered(width.min(part.width), part.height))
        .collect();

    Laid { words, parts }
}

fn widths_of<'a>(names: impl Iterator<Item = &'a str>, measure: &Measure) -> Vec<f32> {
    names
        .map(|name| {
            measure
                .width_in(Size::Plain, name)
                .ceil()
                .max(measure.of(24.0))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Measure, Rect};

    use super::{is_upright, laid, laid_upright, wide_of_pages};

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
    fn words_stand_one_above_the_other_where_only_the_height_has_room_for_them() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let names = ["Photo", "Video"];

        let wanted = wide_of_pages(names.into_iter(), &measure);
        let within = Rect::new(4.0, 10.0, 72.0, 60.0);

        assert!(is_upright(names.len(), within, wanted, &measure));
        assert!(!is_upright(
            names.len(),
            Rect {
                height: 32.0,
                ..within
            },
            wanted,
            &measure
        ));
        assert!(!is_upright(
            names.len(),
            Rect {
                width: wanted,
                ..within
            },
            wanted,
            &measure
        ));

        let laid = laid_upright(&names, within, &measure);

        assert_eq!(laid.parts[0].bottom(), laid.parts[1].y);
        assert_eq!(laid.parts[1].bottom(), within.bottom());
        assert!(
            laid.words
                .iter()
                .zip(&laid.parts)
                .all(|(word, part)| (word.x - part.x - (part.right() - word.right())).abs() < 1.1)
        );
    }
}
