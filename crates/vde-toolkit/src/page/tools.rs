use vde_widgets::{Icon, Ink, Measure, Rect, Touch, mixed, named};
use vde_words::numbers;

use super::{Deed, OVER_THE_MAIN_ONE, Pen, canvas::Easel, heard::name_of_a_colour, tall, wide};
use crate::{
    element::{BarButton, Element, Leads},
    heard::Label,
    words,
};

const AROUND: f32 = 6.0;
const BETWEEN_IN_A_BAR: f32 = 2.0;
const ROUND_OF_A_BAR: f32 = 13.0;
const ROUND: f32 = 8.0;
const SIDE: f32 = 36.0;
const SMALL_SIDE: f32 = 32.0;
const SMALL_MAIN_SIDE: f32 = 30.0;
const SIGN: f32 = 18.0;
const SIGN_BESIDE_WORDS: f32 = 16.0;
const CHEVRON: f32 = 12.0;
const BEFORE_WORDS: f32 = 12.0;
const AFTER_WORDS: f32 = 12.0;
const AFTER_MAIN_WORDS: f32 = 14.0;
const BESIDE_SMALL_MAIN_WORDS: f32 = 10.0;
const BESIDE_LONE_MAIN_WORDS: f32 = 14.0;
const BETWEEN_SIGN_AND_WORDS: f32 = 8.0;
const STEP_OF_A_ZOOM: f32 = 28.0;
const SHARE_OF_A_ZOOM: f32 = 52.0;
const CHOSEN: f32 = 0.28;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_bar_of_buttons(&mut self, all: &[Element<M>], rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND_OF_A_BAR);
        let (around, between) = (self.on.of(AROUND), self.on.of(BETWEEN_IN_A_BAR));

        self.on.card(rect, wear.bar, radius);
        self.target(named((who, "ground")), rect, Deed::Nothing, None);

        let is_squeezed = wide_of_a_bar(all, self.on.measure) > rect.width;

        let behind = std::mem::replace(&mut self.behind, wear.bar);
        let inside = rect.height - 2.0 * around;
        let mut left = rect.x + around;

        for (place, element) in all.iter().enumerate() {
            let spared = if is_squeezed {
                spared_without_words(element, self.on.measure)
            } else {
                0.0
            };
            let width = wide(element, self.on.measure).round() - spared;
            let height = if matches!(element.bare(), Element::Fence(_)) {
                inside
            } else {
                tall(element, width, self.on.measure).min(inside)
            };
            let top = (rect.y + (rect.height - height) / 2.0).round();

            self.draw(
                element,
                Rect::new(left.round(), top, width, height),
                named((who, place)),
            );
            left += width + between;
        }

        self.behind = behind;
    }

    pub(super) fn draw_a_bar_button(&mut self, button: &BarButton<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let deed = self.deed_of(button.means.as_ref(), button.menu.as_ref());
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let is_held = can_be_pressed && self.touch_of(who, rect) == Touch::Held;

        let (rest, over, ink) = if button.is_main {
            (
                wear.accent,
                mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
                wear.on_accent,
            )
        } else if button.is_chosen {
            let chosen = mixed(wear.bar, wear.accent, CHOSEN);

            (chosen, chosen, mixed(wear.accent, wear.text, 0.55))
        } else {
            (self.behind, wear.lifted, wear.text)
        };

        let ink = if can_be_pressed { ink } else { wear.dim };

        let entry = named((who, &button.text));
        let marked = mixed(wear.bar, wear.accent, CHOSEN);

        let behind = if button.is_chosen && self.has_one_mark() {
            self.mark_if_chosen(entry, (rect, marked, radius), true);
            self.outline_if_marked(who, rect, radius);
            rest
        } else {
            if rest != self.behind {
                self.on.fill(rect, rest, radius);
            }

            let behind = self.light(who, rect, (rest, over), radius, can_be_pressed);

            self.mark_if_chosen(entry, (rect, marked, radius), button.is_chosen);
            behind
        };

        if let Some(colour) = button.swatch {
            let side = self.on.of(SIGN).round();
            let circle = rect.centered(side, side);
            let thin = self.on.thin();

            self.on.fill(circle, colour, side / 2.0);
            self.on
                .border(circle, mixed(colour, wear.text, 0.35), side / 2.0, thin);
        } else {
            match button.icon {
                Some(icon)
                    if button.text.is_empty()
                        || rect.width < wide_of_a_button(button, self.on.measure).round() =>
                {
                    self.draw_a_sign_that_answers(who, rect, (icon, SIGN), (ink, behind), is_held);
                }

                _ => self.draw_what_a_bar_button_says(button, rect, ink, behind),
            }
        }

        if button.leads == Leads::ToOthers {
            let (side, away) = (self.on.of(6.0).round(), self.on.of(4.0).round());

            let mark = Rect::new(
                rect.right() - away - side,
                rect.bottom() - away - side,
                side,
                side,
            );

            self.on
                .icon(mark, Icon::CornerMark, mixed(behind, ink, 0.6), behind);
        }

        self.ring(who, rect);

        if button.menu.is_some() && matches!(deed, Deed::Say(_) | Deed::Raise(_)) {
            self.holds.push(who);
        }

        self.call(who, || {
            let name = match button.swatch {
                Some(colour) if button.text.is_empty() => name_of_a_colour(colour),
                _ => button.text.clone(),
            };

            Label::named(name).chosen(button.is_chosen)
        });
        self.target(who, rect, deed, button.menu.clone());
    }

    fn draw_what_a_bar_button_says(
        &mut self,
        button: &BarButton<M>,
        rect: Rect,
        ink: vde_core::Rgb,
        behind: vde_core::Rgb,
    ) {
        let side = sign_beside_words(button);
        let mut left = rect.x + self.on.of(beside_words(button).0);

        if let Some(icon) = button.icon {
            let at = Rect {
                x: left.round(),
                width: self.on.of(side),
                ..rect
            };

            self.on.icon_within(at, side, icon, ink, behind);
            left += self.on.of(side + BETWEEN_SIGN_AND_WORDS);
        }

        let words = Rect {
            x: left.round(),
            width: (rect.right() - left).max(0.0),
            ..rect
        };
        let written = self.on.left(
            words,
            &button.text,
            Ink::of(ink, behind).bold_if(button.is_main),
        );

        if button.leads == Leads::ToAList {
            let at = Rect {
                x: (words.x + written + self.on.of(BETWEEN_SIGN_AND_WORDS)).round(),
                width: self.on.of(CHEVRON),
                ..rect
            };

            self.on.icon_within(at, CHEVRON, Icon::Down, ink, behind);
        }
    }

    pub(super) fn draw_a_zoom(&mut self, key: &str, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let step = self.on.of(STEP_OF_A_ZOOM).round();
        let share = said_of(&self.easels, key);

        self.on.card(rect, wear.bar, radius);
        self.target(named((who, "ground")), rect, Deed::Nothing, None);

        let less = Rect {
            width: step,
            ..rect
        };
        let more = Rect {
            x: rect.right() - step,
            width: step,
            ..rect
        };

        let now = Rect {
            x: less.right(),
            width: more.x - less.right(),
            ..rect
        };
        let parts = [
            (less, Some(Icon::Minus), Some(-1.0)),
            (now, None, None),
            (more, Some(Icon::Plus), Some(1.0)),
        ];

        for (place, (part, icon, notches)) in parts.into_iter().enumerate() {
            let who = named((who, place));
            let behind = self.light(who, part, (wear.bar, wear.lifted), radius, true);

            match (icon, &share) {
                (Some(icon), _) => self.on.icon_within(part, CHEVRON, icon, wear.text, behind),

                (None, Some(share)) => {
                    self.on
                        .middle(part, share, Ink::of(wear.faint, behind).small());
                }

                (None, None) => {}
            }

            self.ring(who, part);
            self.call(who, || {
                Label::named(match notches {
                    Some(notches) if notches < 0.0 => words::zoom_out().to_owned(),
                    Some(_) => words::zoom_in().to_owned(),
                    None => share.clone().unwrap_or_default(),
                })
            });
            self.target(
                who,
                part,
                Deed::Zoom {
                    key: key.to_owned(),
                    notches,
                },
                None,
            );
        }
    }
}

pub fn said_of(easels: &[(u64, Easel)], key: &str) -> Option<String> {
    let (_, easel) = easels.iter().find(|(_, easel)| easel.key == key)?;
    let share = f64::from((easel.scale() * 100.0).round());

    Some(words::percent(numbers().decimal(share, 0)))
}

const fn sign_beside_words<M>(button: &BarButton<M>) -> f32 {
    if button.is_main {
        SIGN_BESIDE_WORDS
    } else {
        SIGN
    }
}

const fn beside_words<M>(button: &BarButton<M>) -> (f32, f32) {
    match (button.is_small, button.is_main) {
        (true, true) if button.icon.is_none() => (BESIDE_LONE_MAIN_WORDS, BESIDE_LONE_MAIN_WORDS),
        (true, true) => (BESIDE_SMALL_MAIN_WORDS, BESIDE_SMALL_MAIN_WORDS),
        (false, true) => (BEFORE_WORDS, AFTER_MAIN_WORDS),
        (_, false) => (BEFORE_WORDS, AFTER_WORDS),
    }
}

pub(super) fn side_of_a_button<M>(button: &BarButton<M>, measure: &Measure) -> f32 {
    let side = match (button.is_small, button.is_main) {
        (true, true) => SMALL_MAIN_SIDE,
        (true, false) => SMALL_SIDE,
        (false, _) => SIDE,
    };

    measure
        .of(side)
        .max(super::line_height(vde_widgets::Size::Plain, measure))
        .round()
}

pub(super) fn wide_of_a_button<M>(button: &BarButton<M>, measure: &Measure) -> f32 {
    if button.text.is_empty() {
        return side_of_a_button(button, measure);
    }

    let icon = button
        .icon
        .map_or(0.0, |_| sign_beside_words(button) + BETWEEN_SIGN_AND_WORDS);
    let chevron = if button.leads == Leads::ToAList {
        BETWEEN_SIGN_AND_WORDS + CHEVRON
    } else {
        0.0
    };
    let (before, after) = beside_words(button);
    let words = if button.is_main {
        measure.width_as(vde_widgets::Size::Plain, true, &button.text)
    } else {
        measure.width_of(&button.text)
    };

    (words + measure.of(before + icon + chevron + after)).ceil()
}

pub(super) fn wide_of_a_bar<M>(all: &[Element<M>], measure: &Measure) -> f32 {
    let between = measure.of(BETWEEN_IN_A_BAR) * all.len().saturating_sub(1) as f32;
    let taken: f32 = all
        .iter()
        .map(|element| wide(element, measure).round())
        .sum();

    (taken + between + 2.0 * measure.of(AROUND)).ceil()
}

pub(super) fn wide_of_a_bar_within<M>(all: &[Element<M>], widest: f32, measure: &Measure) -> f32 {
    let wide = wide_of_a_bar(all, measure);

    if wide <= widest {
        return wide;
    }

    let spared: f32 = all
        .iter()
        .map(|element| spared_without_words(element, measure))
        .sum();

    wide - spared
}

fn spared_without_words<M>(element: &Element<M>, measure: &Measure) -> f32 {
    match element.bare() {
        Element::BarButton(button) if button.icon.is_some() && !button.text.is_empty() => {
            wide_of_a_button(button, measure).round() - side_of_a_button(button, measure)
        }

        _ => 0.0,
    }
}

pub(super) fn tall_of_a_bar<M>(all: &[Element<M>], width: f32, measure: &Measure) -> f32 {
    let tallest = all
        .iter()
        .filter(|element| !matches!(element.bare(), Element::Fence(_)))
        .map(|element| tall(element, width, measure))
        .fold(0.0, f32::max);

    (tallest + 2.0 * measure.of(AROUND)).round()
}

pub(super) fn wide_of_a_zoom(measure: &Measure) -> f32 {
    measure.of(2.0 * STEP_OF_A_ZOOM + SHARE_OF_A_ZOOM).round()
}
