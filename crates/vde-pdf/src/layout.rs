use std::ops::Range;

use vde_toolkit::config::PageLayout;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub left: f64,
    pub top: f64,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Anchor {
    pub page: u32,
    pub across: f64,
    pub down: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub between: f64,
    pub around: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    top: f64,
    height: f64,
    pages: Range<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    rows: Vec<Row>,
    places: Vec<Place>,
    rows_of: PageLayout,
    pub width: f64,
    pub height: f64,
}

impl Spacing {
    pub fn by(scale: f64) -> Self {
        const BETWEEN: f64 = 12.0;
        const AROUND: f64 = 16.0;

        Self {
            between: (BETWEEN * scale).round(),
            around: (AROUND * scale).round(),
        }
    }
}

impl Place {
    pub const fn right(&self) -> f64 {
        self.left + self.width as f64
    }
}

pub fn row_of(page: u32, rows_of: PageLayout) -> u32 {
    match rows_of {
        PageLayout::One => page,
        PageLayout::Two => page / 2,
        PageLayout::TwoAfterTheCover => page.div_ceil(2),
    }
}

fn pages_of(row: u32, rows_of: PageLayout, count: u32) -> Range<u32> {
    let pages = match rows_of {
        PageLayout::One => row..row + 1,
        PageLayout::Two => 2 * row..2 * row + 2,
        PageLayout::TwoAfterTheCover if row == 0 => 0..1,
        PageLayout::TwoAfterTheCover => 2 * row - 1..2 * row + 1,
    };

    pages.start.min(count)..pages.end.min(count)
}

fn is_on_the_right(page: u32, rows_of: PageLayout) -> bool {
    match rows_of {
        PageLayout::One => false,
        PageLayout::Two => page % 2 == 1,
        PageLayout::TwoAfterTheCover => page.is_multiple_of(2),
    }
}

pub fn widest_and_tallest(sizes: &[(f32, f32)], rows_of: PageLayout) -> (f64, f64) {
    let widest = |is_on_the_right: bool| {
        (0_u32..)
            .zip(sizes)
            .filter(|(page, _)| self::is_on_the_right(*page, rows_of) == is_on_the_right)
            .map(|(_, (width, _))| *width)
            .fold(0.0, f32::max)
    };
    let tallest = sizes.iter().map(|(_, height)| *height).fold(0.0, f32::max);

    let wide = match rows_of {
        PageLayout::One => widest(false),
        _ => 2.0 * widest(false).max(widest(true)),
    };

    (wide.into(), tallest.into())
}

impl Layout {
    pub fn of(
        sizes: &[(f32, f32)],
        rows_of: PageLayout,
        scale: f64,
        Spacing { between, around }: Spacing,
    ) -> Self {
        let count = sizes.len() as u32;
        let pixels = |length: f32| ((f64::from(length) * scale).round() as u32).max(1);

        let mut places = vec![Place::default(); sizes.len()];
        let mut rows = Vec::new();
        let mut top = around;
        let mut farthest = 0.0_f64;

        for row in 0..=row_of(count.saturating_sub(1), rows_of) {
            let pages = pages_of(row, rows_of, count);

            if pages.is_empty() {
                break;
            }

            let height = pages
                .clone()
                .map(|page| pixels(sizes[page as usize].1))
                .max()
                .unwrap_or_default();

            for page in pages.clone() {
                let (width, tall) = sizes[page as usize];

                let (width, tall) = (pixels(width), pixels(tall));

                let left = if rows_of == PageLayout::One {
                    -(f64::from(width) / 2.0).floor()
                } else if is_on_the_right(page, rows_of) {
                    (between / 2.0).ceil()
                } else {
                    -(between / 2.0).floor() - f64::from(width)
                };
                let place = Place {
                    left,
                    top: top + f64::from((height - tall) / 2),
                    width,
                    height: tall,
                };

                farthest = farthest.max(-place.left).max(place.right());
                places[page as usize] = place;
            }

            rows.push(Row {
                top,
                height: f64::from(height),
                pages,
            });
            top += f64::from(height) + between;
        }

        Self {
            rows,
            places,
            rows_of,
            width: 2.0 * (farthest + around),
            height: top - between + around,
        }
    }

    pub fn place(&self, page: u32) -> Option<&Place> {
        self.places.get(page as usize)
    }

    pub fn pages_within(&self, top: f64, bottom: f64) -> Range<u32> {
        let first = self.rows.partition_point(|row| row.top + row.height <= top);
        let last = self.rows.partition_point(|row| row.top < bottom);
        let (Some(first), Some(last)) = (
            self.rows.get(first),
            last.checked_sub(1).and_then(|last| self.rows.get(last)),
        ) else {
            return 0..0;
        };

        first.pages.start..last.pages.end.max(first.pages.start)
    }

    pub fn page_at(&self, across: f64, down: f64) -> u32 {
        let row = self
            .rows
            .partition_point(|row| row.top + row.height <= down)
            .min(self.rows.len().saturating_sub(1));
        let Some(row) = self.rows.get(row) else {
            return 0;
        };
        let away = |page: &u32| {
            let place = &self.places[*page as usize];

            (place.left - across).max(across - place.right()).max(0.0)
        };

        row.pages
            .clone()
            .min_by(|one, other| away(one).total_cmp(&away(other)))
            .unwrap_or_default()
    }

    pub fn anchor(&self, across: f64, down: f64) -> Anchor {
        let page = self.page_at(across, down);
        let Some(place) = self.place(page) else {
            return Anchor::default();
        };

        Anchor {
            page,
            across: (across - place.left) / f64::from(place.width),
            down: (down - place.top) / f64::from(place.height),
        }
    }

    pub fn point_of(&self, anchor: &Anchor) -> (f64, f64) {
        let last = (self.places.len() as u32).saturating_sub(1);

        self.place(anchor.page.min(last))
            .map_or((0.0, 0.0), |place| {
                (
                    place.left + anchor.across * f64::from(place.width),
                    place.top + anchor.down * f64::from(place.height),
                )
            })
    }

    pub fn beside(&self, page: u32, by: i32) -> u32 {
        let row = row_of(page, self.rows_of)
            .saturating_add_signed(by)
            .min((self.rows.len() as u32).saturating_sub(1));

        self.rows.get(row as usize).map_or(0, |row| row.pages.start)
    }

    pub fn row_pages(&self, page: u32) -> Range<u32> {
        let row = row_of(page, self.rows_of) as usize;

        self.rows
            .get(row)
            .map_or(page..page, |row| row.pages.clone())
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config::PageLayout;

    use super::{Layout, Spacing, widest_and_tallest};

    const SPACING: Spacing = Spacing {
        between: 10.0,
        around: 20.0,
    };
    const SIZES: [(f32, f32); 5] = [
        (100.0, 200.0),
        (100.0, 200.0),
        (300.0, 100.0),
        (100.0, 200.0),
        (100.0, 200.0),
    ];

    #[test]
    fn pages_lie_below_one_another_in_the_middle() {
        let layout = Layout::of(&SIZES, PageLayout::One, 2.0, SPACING);
        let tops: Vec<f64> = (0..5).map(|page| layout.place(page).unwrap().top).collect();

        assert_eq!(tops, [20.0, 430.0, 840.0, 1050.0, 1460.0]);
        assert_eq!(layout.place(2).unwrap().left, -300.0);
        assert_eq!((layout.width, layout.height), (640.0, 1880.0));
        assert_eq!(layout.pages_within(0.0, 430.0), 0..1);
        assert_eq!(layout.pages_within(419.0, 841.0), 0..3);
        assert_eq!(layout.pages_within(5000.0, 6000.0), 0..0);
    }

    #[test]
    fn two_pages_lie_beside_each_other_and_a_cover_lies_alone_on_the_right() {
        let sizes = [(100.0, 200.0); 4];
        let pairs = Layout::of(&sizes, PageLayout::Two, 1.0, SPACING);
        let book = Layout::of(&sizes, PageLayout::TwoAfterTheCover, 1.0, SPACING);
        let at = |layout: &Layout, page| {
            let place = layout.place(page).unwrap();

            (place.left, place.top)
        };

        assert_eq!(at(&pairs, 0), (-105.0, 20.0));
        assert_eq!(at(&pairs, 1), (5.0, 20.0));
        assert_eq!(at(&pairs, 2), (-105.0, 230.0));
        assert_eq!(at(&book, 0), (5.0, 20.0));
        assert_eq!(at(&book, 1), (-105.0, 230.0));
        assert_eq!(at(&book, 2), (5.0, 230.0));
        assert_eq!(at(&book, 3), (-105.0, 440.0));
        assert_eq!(book.beside(2, 1), 3);
        assert_eq!(pairs.beside(3, -1), 0);
        assert_eq!(widest_and_tallest(&sizes, PageLayout::Two), (200.0, 200.0));
    }

    #[test]
    fn what_was_under_the_pointer_is_found_again_at_another_size() {
        let small = Layout::of(&SIZES, PageLayout::One, 1.0, SPACING);
        let large = Layout::of(&SIZES, PageLayout::One, 4.0, SPACING);
        let anchor = small.anchor(25.0, 330.0);

        let (across, down) = large.point_of(&anchor);

        assert_eq!(anchor.page, 1);
        assert_eq!(anchor.across, 0.75);
        assert_eq!(large.anchor(across, down), anchor);
    }

    #[test]
    fn a_hundred_thousand_pages_are_laid_out_without_end() {
        let layout = Layout::of(
            &vec![(600.0, 800.0); 100_000],
            PageLayout::One,
            2.0,
            SPACING,
        );

        assert_eq!(
            layout.pages_within(1610.0 * 99_998.0, f64::MAX).end,
            100_000
        );
    }
}
