use vde_toolkit::widgets::{Measure, Rect, Size};
use vde_words::common;

pub const EDITOR: f32 = 170.0;
pub const TOP: f32 = 34.0;
pub const BESIDE_THE_TEXT: f32 = 46.0;
const AFTER_THE_TEXT: f32 = 8.0;
const AROUND_THE_BUTTONS: f32 = 8.0;
const BUTTON: f32 = 28.0;

pub const WHOLE_TALL: f32 = TOP + EDITOR + 2.0 * AROUND_THE_BUTTONS + BUTTON;

#[derive(Clone, Copy, Debug)]
pub struct Open {
    pub row: usize,
    pub rect: Rect,
    pub top: Rect,
    pub body: Rect,
    pub cancel: Rect,
    pub save: Rect,
}

impl Open {
    pub fn laid(row: usize, rect: Rect, measure: &Measure) -> Self {
        const BETWEEN: f32 = 6.0;
        const AROUND_WORDS: f32 = 14.0;

        let of = |length: f32| measure.of(length).round();

        let top = Rect {
            height: of(TOP),
            ..rect
        };
        let body = Rect {
            x: rect.x + of(BESIDE_THE_TEXT),
            y: top.bottom(),
            width: rect.width - of(BESIDE_THE_TEXT) - of(AFTER_THE_TEXT),
            height: of(EDITOR),
        };

        let named = |name: &str, right: f32| {
            let wide = measure.width_as(Size::Plain, true, name).ceil() + 2.0 * of(AROUND_WORDS);

            Rect::new(
                right - wide,
                rect.bottom() - of(AROUND_THE_BUTTONS + BUTTON),
                wide,
                of(BUTTON),
            )
        };
        let save = named(common::save(), rect.right() - of(AROUND_THE_BUTTONS));

        Self {
            row,
            rect,
            top,
            body,
            cancel: named(common::cancel(), save.x - of(BETWEEN)),
            save,
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::widgets::{Measure, Rect};

    use super::{Open, WHOLE_TALL};

    #[test]
    fn the_buttons_below_what_is_edited_end_with_it_and_as_far_from_the_foot() {
        for scale in [1.0, 1.25, 1.5] {
            let measure = Measure::like(scale, 8.0 * scale, 17.0 * scale);
            let rect = Rect::new(5.0, 40.0, 332.0 * scale, measure.of(WHOLE_TALL));

            let open = Open::laid(0, rect, &measure);

            assert_eq!(open.save.right(), open.body.right());
            assert_eq!(
                rect.right() - open.save.right(),
                rect.bottom() - open.save.bottom()
            );
        }
    }
}
