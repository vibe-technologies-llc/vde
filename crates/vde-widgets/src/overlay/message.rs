use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use super::Room;
use crate::{Entrance, Ink, Measure, Moving, Rect, Size, Sketch, Tint};

const LASTS: Duration = Duration::from_secs(6);
const BRIEF_ONE_LASTS: Duration = Duration::from_millis(700);
const MOST_LINES: usize = 10;
const FROM_THE_EDGE: f32 = 14.0;
const FROM_THE_FOOT: f32 = 44.0;
const ASIDE: f32 = 13.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub until: Instant,
    pub drains_from: Option<Instant>,
}

impl Message {
    pub fn new(text: &str, now: Instant) -> Self {
        Self {
            text: text.to_owned(),
            until: now + LASTS,
            drains_from: None,
        }
    }

    pub fn brief(text: &str, now: Instant) -> Self {
        Self {
            until: now + BRIEF_ONE_LASTS,
            ..Self::new(text, now)
        }
    }

    pub fn draw(&self, room: &Room, under: Option<Rect>, on: &mut Sketch<'_>) {
        let margin = on.of(FROM_THE_EDGE);
        let top = under.map_or(room.body.y, |under| under.bottom()) + margin;

        on.enter(Entrance::Message, (0.0, -8.0));
        self.draw_at(room, on, |width, _| {
            (room.body.right() - margin - width, top)
        });
        on.entered();
    }

    pub fn draw_above_the_foot(&self, room: &Room, on: &mut Sketch<'_>) {
        let card = self.card_above_the_foot(room, on.measure);

        on.enter(Entrance::Message, (0.0, 8.0));
        self.draw_at(room, on, |_, _| (card.x, card.y));
        on.entered();
    }

    pub fn card_above_the_foot(&self, room: &Room, measure: &Measure) -> Rect {
        let above = measure.of(FROM_THE_FOOT);
        let (_, width, height) = self.laid(room, measure);
        let tall = height + measure.of(18.0);

        Rect::new(
            (room.body.x + (room.body.width - width) / 2.0).round(),
            (room.body.bottom() - above - tall).round(),
            width,
            tall,
        )
    }

    fn laid(&self, room: &Room, measure: &Measure) -> (Arc<[String]>, f32, f32) {
        let aside = measure.of(ASIDE);
        let widest = room.body.width - 2.0 * measure.of(FROM_THE_EDGE);

        let lines = measure.wrapped(Size::Plain, &self.text, widest - 2.0 * aside, MOST_LINES);
        let longest = lines
            .iter()
            .map(|line| measure.width_of(line))
            .fold(0.0, f32::max);
        let height = line_of(measure) * lines.len() as f32;

        (lines, (longest + 2.0 * aside).ceil(), height)
    }

    pub fn draw_at_the_foot(&self, room: &Room, on: &mut Sketch<'_>) {
        let margin = on.of(FROM_THE_EDGE);

        on.enter(Entrance::Address, (0.0, 8.0));
        self.draw_at(room, on, |_, tall| {
            (room.body.x + margin, room.body.bottom() - margin - tall)
        });
        on.entered();
    }

    fn draw_at(
        &self,
        room: &Room,
        on: &mut Sketch<'_>,
        corner: impl FnOnce(f32, f32) -> (f32, f32),
    ) {
        let wear = *on.wear;

        let aside = on.of(ASIDE);
        let line = line_of(on.measure);
        let (lines, width, height) = self.laid(room, on.measure);
        let tall = height + on.of(18.0);

        let (left, top) = corner(width, tall);

        let card = Rect::new(left.round(), top.round(), width, tall);

        on.card(card, wear.raised, on.of(9.0));

        if let Some(from) = self.drains_from {
            let aside = on.of(9.0);
            let line = Rect {
                x: card.x + aside,
                y: card.bottom() - on.of(4.0),
                width: card.width - 2.0 * aside,
                height: on.of(2.0).max(1.0),
            };

            on.moving(Moving::Drain {
                rect: line,
                tint: Tint::solid(wear.accent),
                from,
                until: self.until,
            });
        }

        let top = card.y + ((card.height - height) / 2.0).round();

        for (place, text) in lines.iter().enumerate() {
            let row = Rect::new(
                card.x + aside,
                top + line * place as f32,
                card.width - aside,
                line,
            );

            on.left(row, text, Ink::of(wear.text, wear.raised));
        }
    }
}

fn line_of(measure: &Measure) -> f32 {
    measure.plain.height + measure.of(2.0)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use vde_theme::{Appearance, Theme};

    use super::Message;
    use crate::{
        Rect, Shape, Sketch, Tabs, Wear,
        overlay::tests::{WINDOW, measure, room},
    };

    #[test]
    fn a_message_is_written_within_the_window() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let tabs = Tabs::with_one("one".to_owned());

        let message = Message::new(
            "The font Iosevka is not installed. Hack is used.\nAnother line.",
            Instant::now(),
        );

        let room = room(&tabs, None);
        let mut sketch = Sketch::new(&wear, &measure);

        message.draw(&room, None, &mut sketch);

        let mut written = String::new();

        for shape in &sketch.shapes {
            if let Shape::Text {
                x, y, text, size, ..
            } = shape
            {
                let width = measure.width_in(*size, text);

                assert!(*x >= 0.0 && x + width <= WINDOW.width, "{text}");
                assert!(*y >= 0.0 && *y < WINDOW.height, "{text}");

                written.push_str(text);
                written.push(' ');
            }
        }

        assert!(written.contains("Iosevka"));
        assert!(written.contains("Another"));

        let card_of = |under: Option<Rect>| {
            let mut sketch = Sketch::new(&wear, &measure);

            message.draw(&room, under, &mut sketch);
            sketch
                .shapes
                .iter()
                .find_map(|shape| match shape {
                    Shape::Border { rect, .. } => Some(*rect),
                    _ => None,
                })
                .unwrap()
        };
        let card = card_of(None);
        let search = Rect::new(500.0, 40.0, 200.0, 40.0);

        assert!(card.right() > room.body.right() - 20.0 && card.y < room.body.y + 20.0);
        assert!(card_of(Some(search)).y > search.bottom());
    }
}
