use vde_toolkit::widgets::{Measure, Rect};
use vde_words::common;

use super::{BETWEEN, BUTTON, INSIDE_A_ROW, button_before};

pub const EDITOR: f32 = 132.0;
pub const AROUND: f32 = 2.0;
const TOP: f32 = 38.0;

pub const WHOLE_TALL: f32 = TOP + EDITOR + INSIDE_A_ROW + BUTTON + INSIDE_A_ROW + 2.0 * AROUND;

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
    pub fn laid(row: usize, row_at: Rect, measure: &Measure) -> Self {
        let inside = measure.of(INSIDE_A_ROW);
        let around = measure.of(AROUND);

        let rect = Rect {
            y: row_at.y + around,
            height: row_at.height - 2.0 * around,
            ..row_at
        };
        let top = Rect {
            height: measure.of(TOP),
            ..rect
        };

        let body = Rect {
            x: rect.x + inside,
            y: top.bottom(),
            width: rect.width - 2.0 * inside,
            height: measure.of(EDITOR),
        };

        let buttons = rect.bottom() - inside - measure.of(BUTTON);
        let save = button_before(body.right(), buttons, (common::save(), true), measure);

        Self {
            row,
            rect,
            top,
            body,
            cancel: button_before(
                save.x - measure.of(BETWEEN),
                buttons,
                (common::cancel(), false),
                measure,
            ),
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
            let row = Rect::new(5.0, 40.0, 352.0 * scale, measure.of(WHOLE_TALL));

            let open = Open::laid(0, row, &measure);

            assert_eq!(open.save.right(), open.body.right());
            assert_eq!(
                open.rect.right() - open.save.right(),
                open.rect.bottom() - open.save.bottom()
            );
            assert_eq!(
                open.body.x - open.rect.x,
                open.rect.right() - open.body.right()
            );
        }
    }
}
