use vde_toolkit::widgets::{Measure, Rect, Size};
use vde_words::common;

pub const EDITOR: f32 = 170.0;
pub const TOP: f32 = 34.0;
pub const BESIDE_THE_TEXT: f32 = 46.0;
const AFTER_THE_TEXT: f32 = 8.0;
const AROUND_THE_BUTTONS: f32 = 6.0;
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
        const BESIDE_THE_BUTTONS: f32 = 8.0;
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
        let save = named(common::save(), rect.right() - of(BESIDE_THE_BUTTONS));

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
