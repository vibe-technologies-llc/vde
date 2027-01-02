use vde_core::{Point, Rect, Size};

struct Row {
    windows: Vec<usize>,
    tall: f64,
}

pub fn spread(windows: &[Rect], within: Rect, gap: Size) -> Vec<Rect> {
    let Some((rows, tall)) = (1..=windows.len())
        .map(|count| {
            let rows = rows_of(windows, count);
            let tall = as_tall_as_fits(windows, &rows, within, gap);

            (rows, tall)
        })
        .reduce(|best, next| if next.1 > best.1 { next } else { best })
    else {
        return Vec::new();
    };

    let sizes = |row: &[usize]| -> Vec<Size> {
        row.iter()
            .map(|place| sized(windows[*place].size, tall * share_of(windows, *place)))
            .collect()
    };
    let rows: Vec<Row> = rows
        .into_iter()
        .map(|windows| Row {
            tall: f64::from(
                sizes(&windows)
                    .iter()
                    .map(|size| size.height)
                    .max()
                    .unwrap_or(0),
            ),
            windows,
        })
        .collect();

    let whole =
        rows.iter().map(|row| row.tall as i32).sum::<i32>() + gap.height * (rows.len() as i32 - 1);
    let mut put = vec![Rect::default(); windows.len()];
    let mut foot = within.origin.y + (within.size.height - whole) / 2;

    for row in rows {
        let sizes = sizes(&row.windows);
        let wide =
            sizes.iter().map(|size| size.width).sum::<i32>() + gap.width * (sizes.len() as i32 - 1);
        let mut left = within.origin.x + (within.size.width - wide) / 2;

        foot += row.tall as i32;

        for (place, size) in row.windows.iter().zip(sizes) {
            put[*place] = Rect {
                origin: Point {
                    x: left,
                    y: foot - size.height,
                },
                size,
            };
            left += size.width + gap.width;
        }

        foot += gap.height;
    }

    put
}

fn rows_of(windows: &[Rect], count: usize) -> Vec<Vec<usize>> {
    let middle = |place: usize| {
        let Rect { origin, size } = windows[place];

        (origin.x + size.width / 2, origin.y + size.height / 2)
    };
    let mut order: Vec<usize> = (0..windows.len()).collect();

    order.sort_by_key(|place| middle(*place).1);

    let (least, longer) = (windows.len() / count, windows.len() % count);

    (0..count)
        .map(|row| {
            let length = least + usize::from(row >= count - longer);
            let mut row: Vec<usize> = order.drain(..length).collect();

            row.sort_by_key(|place| middle(*place).0);
            row
        })
        .collect()
}

fn share_of(windows: &[Rect], place: usize) -> f64 {
    const HOW_MUCH_SMALLER_ONES_ARE: f64 = 0.2;

    let tallest = windows
        .iter()
        .map(|window| window.size.height)
        .max()
        .unwrap_or(1)
        .max(1);

    (f64::from(windows[place].size.height.max(1)) / f64::from(tallest))
        .powf(HOW_MUCH_SMALLER_ONES_ARE)
}

fn as_tall_as_fits(windows: &[Rect], rows: &[Vec<usize>], within: Rect, gap: Size) -> f64 {
    const CALM: f64 = 0.9;

    let room =
        |length: i32, parts: usize, gap: i32| f64::from((length - gap * (parts as i32 - 1)).max(1));
    let high = room(within.size.height, rows.len(), gap.height) / rows.len() as f64;

    let wide = rows.iter().map(|row| {
        let shape: f64 = row
            .iter()
            .map(|place| {
                let Size { width, height } = windows[*place].size;

                f64::from(width.max(1)) / f64::from(height.max(1)) * share_of(windows, *place)
            })
            .sum();

        room(within.size.width, row.len(), gap.width) / shape
    });

    wide.fold(high, f64::min) * CALM
}

fn sized(size: Size, tall: f64) -> Size {
    let share = (tall / f64::from(size.height.max(1))).min(1.0);
    let length = |length: i32| ((f64::from(length) * share) as i32).max(1);

    Size {
        width: length(size.width),
        height: length(size.height),
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::spread;

    const SCREEN: Rect = Rect::new(100, 50, 1600, 900);
    const GAP: Size = Size {
        width: 20,
        height: 60,
    };

    #[test]
    fn windows_never_lie_over_each_other_or_leave_the_screen() {
        for count in 0..24 {
            let windows: Vec<Rect> = (0..count)
                .map(|at| Rect::new(at * 40, at * 25, 300 + at * 90, 1000 - at * 30))
                .collect();
            let put = spread(&windows, SCREEN, GAP);

            assert_eq!(put.len(), windows.len());

            for (at, area) in put.iter().enumerate() {
                assert!(area.origin.x >= SCREEN.origin.x && area.right() <= SCREEN.right());
                assert!(area.origin.y >= SCREEN.origin.y && area.bottom() <= SCREEN.bottom());
                assert!(put[..at].iter().all(|other| !other.meets(area)), "{put:?}");
            }
        }
    }

    #[test]
    fn a_window_keeps_its_shape_and_is_never_made_larger() {
        let small = Rect::new(0, 0, 200, 100);
        let wide = Rect::new(0, 0, 3000, 1000);

        assert_eq!(spread(&[small], SCREEN, GAP)[0].size, small.size);
        assert_eq!(
            spread(&[wide], SCREEN, GAP),
            [Rect::new(100 + 80, 50 + (900 - 480) / 2, 1440, 480)]
        );
    }

    #[test]
    fn windows_of_a_row_stand_on_one_line_and_are_nearly_as_tall_as_each_other() {
        let sizes = [
            (940, 640),
            (1100, 720),
            (700, 440),
            (760, 500),
            (680, 560),
            (560, 600),
            (860, 560),
        ];
        let windows: Vec<Rect> = sizes
            .iter()
            .enumerate()
            .map(|(at, (width, height))| {
                Rect::new(at as i32 * 90, at as i32 / 3 * 900, *width, *height)
            })
            .collect();
        let put = spread(&windows, SCREEN, GAP);
        let (above, below) = put.split_at(3);

        for row in [above, below] {
            let (least, most) = (
                row.iter().map(|area| area.size.height).min().unwrap(),
                row.iter().map(|area| area.size.height).max().unwrap(),
            );

            assert!(row.iter().all(|area| area.bottom() == row[0].bottom()));
            assert!(least * 10 >= most * 9, "{put:?}");
        }
    }

    #[test]
    fn what_was_on_the_left_stays_on_the_left() {
        let right = Rect::new(900, 100, 600, 600);
        let left = Rect::new(0, 100, 600, 600);

        let put = spread(&[right, left], SCREEN, GAP);

        assert!(put[1].right() < put[0].origin.x);
        assert_eq!(put[0].origin.y, put[1].origin.y);
    }
}
