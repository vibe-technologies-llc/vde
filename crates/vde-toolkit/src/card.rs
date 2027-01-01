use std::{
    mem,
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Rgb, Size};
use vde_render::Renderer;
use vde_widgets::{Icon, Ink, Measure, Rect, Shape, Sketch, Spring, TabSign, Tiles, Wear, mixed};

use crate::{
    error::Result,
    mirror::Mirror,
    offscreen::{drawn, unmixed},
};

const WIDE: f32 = 420.0;
const HIGH: f32 = 240.0;
const BAR: f32 = 34.0;
const TAB: f32 = 26.0;
const BEFORE_THE_TAB: f32 = 36.0;
const AROUND_THE_CARD: f32 = 24.0;
const FINER: f32 = 2.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub(crate) title: String,
    pub(crate) icon: Option<Picture>,
    pub(crate) sign: Option<TabSign>,
    pub(crate) lines: Vec<String>,
    pub(crate) is_unsaved: bool,
    pub(crate) grab: f32,
    pub(crate) wide: f32,
}

#[derive(Debug)]
pub struct Growing {
    card: Card,
    share: Spring,
    last: Instant,
    pace: Option<f32>,
}

impl Growing {
    pub fn from_a_tab(card: Card, now: Instant, pace: Option<f32>) -> Self {
        Self {
            card,
            share: Spring::resting(if pace.is_some() { 0.0 } else { 1.0 }),
            last: now,
            pace,
        }
    }

    pub const fn card(&self) -> &Card {
        &self.card
    }

    pub const fn share(&self) -> f32 {
        self.share.at
    }

    pub fn goes_toward(&mut self, is_a_window: bool, now: Instant) -> bool {
        const QUICKNESS: f32 = 32.0;
        const NEAR: f32 = 0.004;
        const LONGEST_STEP: f32 = 0.05;

        let goal = if is_a_window { 1.0 } else { 0.0 };
        let before = self.share.at;
        let gone = now
            .saturating_duration_since(mem::replace(&mut self.last, now))
            .as_secs_f32()
            .min(LONGEST_STEP);

        match self.pace {
            Some(pace) => {
                self.share.go(goal, gone * pace, QUICKNESS, NEAR);
            }

            None => self.share = Spring::resting(goal),
        }

        self.share.at != before
    }

    pub fn goes_on_at(&self, is_a_window: bool, now: Instant) -> Option<Instant> {
        const EACH: Duration = Duration::from_millis(8);

        let goal = if is_a_window { 1.0 } else { 0.0 };

        (self.share.at != goal).then_some(now + EACH)
    }
}

impl Card {
    fn width_of_the_tab(&self, measure: &Measure) -> f32 {
        const LEAST: f32 = 60.0;
        const BESIDE_IT: f32 = 132.0;

        measure.of(self.wide.clamp(LEAST, WIDE - BESIDE_IT))
    }

    fn drawn(&self, share: f32, wear: &Wear, measure: &Measure) -> Vec<Shape> {
        const CORNERS: (f32, f32) = (7.0, 10.0);
        const LINES_COME_FASTER_BY: f32 = 1.4;

        let mut on = Sketch::new(wear, measure);

        let (bar, high) = (bar_of(measure), tab_of(measure));
        let around = on.of(AROUND_THE_CARD);
        let whole = Rect::new(around, around, on.of(WIDE), on.of(HIGH));

        let tab = Rect::new(
            whole.x + on.of(BEFORE_THE_TAB),
            whole.y + (bar - high) / 2.0,
            self.width_of_the_tab(measure),
            high,
        );
        let between = |from: f32, to: f32| (from + (to - from) * share).round();

        let (left, top) = (between(tab.x, whole.x), between(tab.y, whole.y));

        let card = Rect::new(
            left,
            top,
            between(tab.right(), whole.right()) - left,
            between(tab.bottom(), whole.bottom()) - top,
        );
        let head = Rect {
            height: between(high, bar),
            ..card
        };
        let corner = on.of(CORNERS.0 + (CORNERS.1 - CORNERS.0) * share);
        let thin = on.thin();

        on.card(card, wear.ground, corner);
        on.fill(head, wear.bar, corner);

        if card.bottom() - head.bottom() > corner {
            on.fill(
                Rect {
                    y: head.bottom() - corner,
                    height: corner,
                    ..head
                },
                wear.bar,
                0.0,
            );
        }

        self.draw_what_is_beside_the_tab(head, share, &mut on);
        self.draw_the_tab(tab, &mut on);
        self.draw_the_lines(
            card,
            whole,
            (share * LINES_COME_FASTER_BY).min(1.0),
            &mut on,
        );
        on.border(card, mixed(wear.bar, wear.line, share), corner, thin);
        on.shapes
    }

    fn draw_what_is_beside_the_tab(&self, head: Rect, share: f32, on: &mut Sketch<'_>) {
        const SIDE: f32 = 16.0;
        const BEFORE: f32 = 10.0;
        const BUTTON: f32 = 28.0;
        const SIGN: f32 = 13.0;

        let (bar, faint) = (on.wear.bar, on.wear.faint);

        let colour = mixed(bar, faint, share);
        let outer = on.clip_within(head);

        if let Some(icon) = &self.icon {
            let within = Rect {
                x: head.x + on.of(BEFORE),
                width: on.of(SIDE),
                ..head
            };

            on.picture_amid(within, on.of(SIDE), icon);

            if let Some(Shape::Picture { opacity, .. }) = on.shapes.last_mut() {
                *opacity *= share;
            }
        }

        for (place, icon) in (1_u8..).zip([Icon::Close, Icon::Maximize, Icon::Minimize]) {
            let within = Rect {
                x: head.right() - on.of(BUTTON) * f32::from(place) - on.of(4.0),
                width: on.of(BUTTON),
                ..head
            };

            on.icon_within(within, SIGN, icon, colour, bar);
        }

        on.clip_to(outer);
    }

    fn draw_the_tab(&self, tab: Rect, on: &mut Sketch<'_>) {
        const CORNER: f32 = 7.0;
        const BEFORE: f32 = 8.0;
        const SIGN: f32 = 16.0;
        const AFTER: f32 = 7.0;
        const AT_THE_END: f32 = 8.0;
        const DOT: f32 = 8.0;
        const AROUND_THE_DOT: f32 = 22.0;

        let (raised, text, accent) = (on.wear.raised, on.wear.text, on.wear.accent);

        on.fill(tab, raised, on.of(CORNER));

        let sign = Rect {
            x: tab.x + on.of(BEFORE),
            width: on.of(SIGN),
            ..tab
        };

        match &self.sign {
            Some(TabSign::Picture(picture)) => on.picture_amid(sign, on.of(SIGN), picture),
            Some(TabSign::Icon(icon)) => on.icon_within(sign, SIGN, *icon, text, raised),
            None => on.icon_within(sign, SIGN, Icon::File, text, raised),
        }

        let mut right = tab.right() - on.of(AT_THE_END);

        if self.is_unsaved {
            let end = Rect {
                x: tab.right() - on.of(AROUND_THE_DOT),
                width: on.of(AROUND_THE_DOT),
                ..tab
            };

            on.dot(end, DOT, accent);
            right = end.x;
        }

        let left = sign.right() + on.of(AFTER);

        on.left(
            Rect {
                x: left,
                width: (right - left).max(0.0),
                ..tab
            },
            &self.title,
            Ink::of(text, raised),
        );
    }

    fn draw_the_lines(&self, card: Rect, whole: Rect, opacity: f32, on: &mut Sketch<'_>) {
        const ASIDE: f32 = 14.0;
        const ABOVE: f32 = 10.0;
        const LINE: f32 = 19.0;

        let ground = on.wear.ground;
        let ink = Ink::of(ink_at(opacity, on.wear), ground).small();
        let outer = on.clip_within(card);
        let mut top = whole.y + bar_of(on.measure) + on.of(ABOVE);

        for line in &self.lines {
            if top + on.of(LINE) > whole.bottom() {
                break;
            }

            on.left(
                Rect::new(
                    whole.x + on.of(ASIDE),
                    top,
                    whole.width - on.of(ASIDE) * 2.0,
                    on.of(LINE),
                ),
                line,
                ink,
            );
            top += on.of(LINE);
        }

        on.clip_to(outer);
    }

    pub(crate) fn pictured(
        &self,
        share: f32,
        renderer: &Renderer,
        wear: &Wear,
        is_leftward: bool,
    ) -> Result<(Pixels, (i32, i32))> {
        let measure = renderer.letters().measure(FINER);
        let around = measure.of(AROUND_THE_CARD);

        let size = Size {
            width: even(measure.of(WIDE) + around * 2.0),
            height: even(measure.of(HIGH) + around * 2.0),
        };
        let mut shapes = self.drawn(share, wear, &measure);

        if is_leftward {
            shapes = Mirror::for_window(true, size.width as f32).shapes(&shapes, &measure);
        }

        let pixels = drawn(
            renderer,
            (&shapes, &[]),
            &Tiles::NONE,
            (0.0, 0.0),
            (size.width, size.height),
            FINER,
        )?;

        let grab = self
            .grab
            .clamp(0.0, self.width_of_the_tab(&measure) / FINER);
        let from_the_left = ((around + measure.of(BEFORE_THE_TAB)) / FINER + grab).round() as i32;
        let across = if is_leftward {
            size.width / FINER as i32 - from_the_left
        } else {
            from_the_left
        };
        let down = ((around + bar_of(&measure) / 2.0) / FINER).round() as i32;

        Ok((unmixed(pixels), (-across, -down)))
    }
}

fn ink_at(opacity: f32, wear: &Wear) -> Rgb {
    mixed(wear.ground, wear.faint, opacity)
}

fn bar_of(measure: &Measure) -> f32 {
    measure.of(BAR).max(measure.plain.height + measure.of(10.0))
}

fn tab_of(measure: &Measure) -> f32 {
    measure.of(TAB).max(measure.plain.height + measure.of(4.0))
}

fn even(length: f32) -> i32 {
    (length / FINER).ceil() as i32 * FINER as i32
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_theme::{Appearance, Theme};
    use vde_widgets::{Measure, Rect, Shape, Wear};

    use super::{Card, Growing};

    fn card() -> Card {
        Card {
            title: "view.rs".to_owned(),
            icon: None,
            sign: None,
            lines: vec!["use std::fs;".to_owned()],
            is_unsaved: false,
            grab: 40.0,
            wide: 220.0,
        }
    }

    fn ground_and_tab(share: f32) -> (Rect, Rect) {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let fills: Vec<(Rect, vde_core::Rgb)> = card()
            .drawn(share, &wear, &Measure::like(1.0, 8.0, 17.0))
            .into_iter()
            .filter_map(|shape| match shape {
                Shape::Fill { rect, tint, .. } => Some((rect, tint.colour)),
                _ => None,
            })
            .collect();

        let tab = fills
            .iter()
            .find(|(_, colour)| *colour == wear.raised)
            .unwrap();

        (fills[0].0, tab.0)
    }

    #[test]
    fn a_window_forms_around_the_tab_which_stays_where_it_is_held() {
        let (as_a_tab, tab) = ground_and_tab(0.0);
        let (half_way, still) = ground_and_tab(0.5);
        let (as_a_window, held) = ground_and_tab(1.0);

        assert_eq!(as_a_tab, tab);
        assert_eq!((still, held), (tab, tab));
        assert_eq!((as_a_window.width, as_a_window.height), (420.0, 240.0));
        assert!(as_a_tab.width < half_way.width && half_way.width < as_a_window.width);
        assert!(as_a_window.x < half_way.x && half_way.x < as_a_tab.x);
    }

    #[test]
    fn the_card_grows_soon_folds_over_a_bar_and_jumps_where_nothing_moves() {
        let began = Instant::now();
        let mut growing = Growing::from_a_tab(card(), began, Some(1.0));
        let mut now = began;

        let mut goes_for = |growing: &mut Growing, is_a_window: bool, millis: u64| {
            for _ in 0..millis / 8 {
                now += Duration::from_millis(8);
                growing.goes_toward(is_a_window, now);
            }

            growing.share()
        };

        assert_eq!(growing.share(), 0.0);
        assert!((0.5..0.95).contains(&goes_for(&mut growing, true, 80)));
        assert_eq!(goes_for(&mut growing, true, 480), 1.0);
        assert_eq!(growing.goes_on_at(true, began), None);
        assert!(growing.goes_on_at(false, began).is_some());
        assert_eq!(goes_for(&mut growing, false, 560), 0.0);

        let mut still = Growing::from_a_tab(card(), began, None);

        assert_eq!(still.share(), 1.0);
        assert!(still.goes_toward(false, began));
        assert_eq!(still.share(), 0.0);
    }
}
