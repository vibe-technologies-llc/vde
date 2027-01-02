use vde_toolkit::widgets::{Measure, Rect};

use crate::parts::{AROUND_A_BAR, BETWEEN_TOOLS, TOOL};

pub const FROM_THE_EDGE: f32 = 12.0;
pub const TAG: f32 = 26.0;
pub const TAG_AWAY: f32 = 10.0;

const BESIDE_THE_PART: f32 = 14.0;
const PAST_THE_FRAME: f32 = 2.0;
const BESIDE_THE_MARK: f32 = 10.0;
const BESIDE_THE_RAIL: f32 = 8.0;

pub fn of_the_tag(
    part: Rect,
    screen: Rect,
    (width, height): (f32, f32),
    measure: &Measure,
) -> (f32, f32) {
    let away = measure.of(TAG_AWAY);
    let above = part.y - height - away;

    let (left, top) = if above >= screen.y + away {
        (part.x, above)
    } else {
        (part.x.max(screen.x) + away, part.y.max(screen.y) + away)
    };

    (
        within(left, (screen.x, screen.right()), width, 0.0),
        within(top, (screen.y, screen.bottom()), height, 0.0),
    )
}

pub fn of_the_rail(
    part: Rect,
    screen: Rect,
    (width, height): (f32, f32),
    measure: &Measure,
) -> (f32, f32) {
    let away = measure.of(BESIDE_THE_PART);
    let edge = measure.of(FROM_THE_EDGE);
    let (beside, before) = (part.right() + away, part.x - away - width);

    let (left, top) = if beside + width + edge <= screen.right() {
        (beside, part.y)
    } else if before >= screen.x + edge {
        (before, part.y)
    } else {
        (
            part.right().min(screen.right()) - away - width,
            part.y.max(screen.y) + away,
        )
    };

    (
        within(left, (screen.x, screen.right()), width, edge),
        within(top, (screen.y, screen.bottom()), height, edge),
    )
}

pub fn of_the_answers(
    part: Rect,
    rail: Rect,
    screen: Rect,
    (width, height): (f32, f32),
    measure: &Measure,
) -> (f32, f32) {
    let away = measure.of(BESIDE_THE_PART);
    let edge = measure.of(FROM_THE_EDGE);
    let beside = measure.of(BESIDE_THE_RAIL);
    let across = |left: f32| within(left, (screen.x, screen.right()), width, edge);

    let usual = across(part.right() + measure.of(PAST_THE_FRAME) - width);
    let after = across(rail.right() + beside);
    let before = across(rail.x - beside - width);

    let below = part.bottom() + away;
    let above = part.y - measure.of(TAG + 2.0 * TAG_AWAY) - height;
    let inside = part.bottom().min(screen.bottom()) - away - height;

    let fits = |&(left, top): &(f32, f32)| {
        top >= screen.y + edge
            && top + height + edge <= screen.bottom()
            && !meet(Rect::new(left, top, width, height), rail)
    };

    [
        (usual, below),
        (after, below),
        (before, below),
        (usual, rail.bottom().max(part.bottom()) + beside),
        (usual, above),
        (after, above),
        (before, above),
        (
            across(part.right().min(screen.right()) - away - width),
            inside,
        ),
        (before, inside),
        (after, inside),
    ]
    .into_iter()
    .find(fits)
    .unwrap_or_else(|| {
        (
            usual,
            within(inside, (screen.y, screen.bottom()), height, edge),
        )
    })
}

pub fn of_the_options_at_the_tool(
    (rail, tool): (Rect, usize),
    (part, mark): (Rect, Option<Rect>),
    screen: Rect,
    (width, height): (f32, f32),
    measure: &Measure,
) -> Option<(f32, f32)> {
    const ABOVE_THE_TOOL: f32 = 32.0;

    let beside = measure.of(BESIDE_THE_RAIL);
    let edge = measure.of(FROM_THE_EDGE);
    let (before, after) = (rail.x - beside - width, rail.right() + beside);

    let tool = rail.y + measure.of(AROUND_A_BAR) + tool as f32 * measure.of(TOOL.1 + BETWEEN_TOOLS);
    let top = within(
        tool - measure.of(ABOVE_THE_TOOL),
        (screen.y, screen.bottom()),
        height,
        edge,
    );

    let is_beside_the_part = rail.x >= part.right();
    let sides = if is_beside_the_part {
        [after, before]
    } else {
        [before, after]
    };

    sides
        .into_iter()
        .map(f32::round)
        .find(|left| {
            let card = Rect::new(*left, top, width, height);

            card.x >= screen.x + edge
                && card.right() + edge <= screen.right()
                && mark.is_none_or(|mark| !meet(card, mark))
        })
        .map(|left| (left, top))
}

pub fn of_the_options(
    mark: Rect,
    bar: Rect,
    screen: Rect,
    (width, height): (f32, f32),
    measure: &Measure,
) -> (f32, f32) {
    let away = measure.of(BESIDE_THE_MARK);
    let edge = measure.of(FROM_THE_EDGE);
    let across = within(
        mark.x + (mark.width - width) / 2.0,
        (screen.x, screen.right()),
        width,
        edge,
    );
    let down = within(
        mark.y + (mark.height - height) / 2.0,
        (screen.y, screen.bottom()),
        height,
        edge,
    );
    let fits = |&(left, top): &(f32, f32)| {
        let card = Rect::new(left, top, width, height);

        left >= screen.x + edge
            && top >= screen.y + edge
            && card.right() <= screen.right() - edge
            && card.bottom() <= screen.bottom() - edge
            && !meet(card, bar)
            && !meet(card, mark)
    };

    [
        (across, mark.bottom() + away),
        (across, mark.y - away - height),
        (mark.x - away - width, down),
        (mark.right() + away, down),
        (across, bar.y - away - height),
        (across, bar.bottom() + away),
    ]
    .into_iter()
    .find(fits)
    .unwrap_or((across, screen.y + edge))
}

pub fn of_the_loupe(
    (x, y): (f32, f32),
    screen: Rect,
    (width, height): (f32, f32),
    measure: &Measure,
) -> (f32, f32) {
    const BESIDE_THE_POINTER: f32 = 16.0;

    let away = measure.of(BESIDE_THE_POINTER);
    let beside = |at: f32, length: f32, end: f32| {
        if at + away + length <= end {
            away
        } else {
            -away - length
        }
    };

    (
        beside(x, width, screen.right()),
        beside(y, height, screen.bottom()),
    )
}

fn within(at: f32, (start, end): (f32, f32), length: f32, edge: f32) -> f32 {
    at.clamp(start + edge, (end - edge - length).max(start + edge))
        .round()
}

fn meet(one: Rect, other: Rect) -> bool {
    let shared = one.shared_with(&other);

    shared.width > 0.0 && shared.height > 0.0
}

#[cfg(test)]
mod tests {
    use vde_toolkit::widgets::{Measure, Rect};

    use super::{
        meet, of_the_answers, of_the_loupe, of_the_options, of_the_options_at_the_tool,
        of_the_rail, of_the_tag,
    };

    const SCREEN: Rect = Rect::new(0.0, 0.0, 1000.0, 600.0);

    fn measure() -> Measure {
        Measure::like(1.0, 8.0, 17.0)
    }

    #[test]
    fn the_tools_stand_at_the_right_of_the_area_else_at_its_left_else_within_it() {
        let at = |x, y, width, height| {
            of_the_rail(
                Rect::new(x, y, width, height),
                SCREEN,
                (44.0, 330.0),
                &measure(),
            )
        };

        assert_eq!(at(200.0, 100.0, 400.0, 200.0), (614.0, 100.0));
        assert_eq!(at(600.0, 100.0, 390.0, 200.0), (542.0, 100.0));
        assert_eq!(at(0.0, 0.0, 1000.0, 600.0), (942.0, 14.0));
        assert_eq!(at(200.0, 500.0, 400.0, 90.0), (614.0, 258.0));
    }

    #[test]
    fn what_to_do_lies_below_the_area_at_its_right_edge_and_never_on_the_tools() {
        let size = (400.0, 40.0);
        let at = |part: Rect| {
            let (left, top) = of_the_rail(part, SCREEN, (44.0, 330.0), &measure());

            let rail = Rect::new(left, top, 44.0, 330.0);
            let (x, y) = of_the_answers(part, rail, SCREEN, size, &measure());

            let card = Rect::new(x, y, size.0, size.1);

            assert!(!meet(card, rail), "{part:?}");
            assert!(x >= 12.0 && y >= 12.0, "{part:?}");
            assert!(card.right() <= 988.0 && card.bottom() <= 588.0, "{part:?}");

            (x, y)
        };

        assert_eq!(at(Rect::new(300.0, 100.0, 500.0, 300.0)), (402.0, 414.0));
        assert_eq!(at(Rect::new(300.0, 300.0, 500.0, 290.0)), (402.0, 214.0));
        assert_eq!(at(Rect::new(0.0, 0.0, 1000.0, 600.0)), (586.0, 546.0));
        assert_eq!(at(Rect::new(20.0, 100.0, 50.0, 50.0)), (136.0, 164.0));

        at(Rect::new(970.0, 20.0, 20.0, 20.0));
        at(Rect::new(0.0, 560.0, 40.0, 40.0));
        at(Rect::new(480.0, 280.0, 40.0, 40.0));
    }

    #[test]
    fn the_size_stands_above_the_area_and_within_it_where_there_is_no_room() {
        let at = |x, y| {
            of_the_tag(
                Rect::new(x, y, 300.0, 200.0),
                SCREEN,
                (100.0, 26.0),
                &measure(),
            )
        };

        assert_eq!(at(300.0, 100.0), (300.0, 64.0));
        assert_eq!(at(300.0, 10.0), (310.0, 20.0));
        assert_eq!(at(-50.0, 100.0), (0.0, 64.0));
    }

    #[test]
    fn what_a_tool_can_be_given_hangs_beside_it_away_from_the_area_where_there_is_room() {
        let size = (262.0, 74.0);
        let at = |part: Rect, mark| {
            let (left, top) = of_the_rail(part, SCREEN, (44.0, 330.0), &measure());

            let rail = Rect::new(left, top, 44.0, 330.0);

            of_the_options_at_the_tool((rail, 2), (part, mark), SCREEN, size, &measure())
        };
        let wide = Rect::new(100.0, 100.0, 800.0, 400.0);

        assert_eq!(
            at(Rect::new(100.0, 100.0, 300.0, 400.0), None),
            Some((466.0, 141.0))
        );
        assert_eq!(at(wide, None), Some((644.0, 141.0)));
        assert_eq!(at(wide, Some(Rect::new(700.0, 150.0, 50.0, 50.0))), None);
    }

    #[test]
    fn what_can_be_done_with_a_mark_never_covers_it_or_the_bar_and_stays_on_the_screen() {
        let bar = Rect::new(250.0, 450.0, 500.0, 48.0);
        let size = (300.0, 44.0);

        let at = |mark: Rect| {
            let (x, y) = of_the_options(mark, bar, SCREEN, size, &measure());

            let card = Rect::new(x, y, size.0, size.1);

            assert!(!meet(card, bar), "{mark:?}");
            assert!(!meet(card, mark), "{mark:?}");
            assert!(x >= 0.0 && y >= 0.0, "{mark:?}");
            assert!(card.right() <= 1000.0 && card.bottom() <= 600.0, "{mark:?}");

            (x, y)
        };

        assert_eq!(at(Rect::new(400.0, 100.0, 200.0, 80.0)), (350.0, 190.0));
        assert_eq!(at(Rect::new(400.0, 320.0, 200.0, 120.0)), (350.0, 266.0));
        assert_eq!(at(Rect::new(500.0, 20.0, 100.0, 400.0)), (190.0, 198.0));
        assert_eq!(at(Rect::new(0.0, 0.0, 60.0, 40.0)), (12.0, 50.0));

        at(Rect::new(960.0, 560.0, 40.0, 40.0));
        at(Rect::new(0.0, 300.0, 1000.0, 100.0));
    }

    #[test]
    fn the_glass_is_beside_the_pointer_and_turns_to_the_other_side_at_the_edges() {
        let at = |x, y| of_the_loupe((x, y), SCREEN, (138.0, 168.0), &measure());

        assert_eq!(at(100.0, 100.0), (16.0, 16.0));
        assert_eq!(at(990.0, 100.0), (-154.0, 16.0));
        assert_eq!(at(100.0, 590.0), (16.0, -184.0));
        assert_eq!(at(999.0, 599.0), (-154.0, -184.0));
    }
}
