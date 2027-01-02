use std::ops::Range;

use vde_config::Switcher;
use vde_core::{Edge, Point, Rect, Size};

const SIDE_OF_A_CROSS: i32 = 22;

#[derive(Clone, Copy, Debug)]
pub struct Wished<'a> {
    pub kind: Switcher,
    pub room: Rect,
    pub line: i32,
    pub windows: &'a [Option<Size>],
    pub chosen: usize,
    pub first_row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub at: usize,
    pub row: usize,
    pub area: Rect,
    pub icon: Rect,
    pub shows: Option<Shows>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shows {
    pub title: Rect,
    pub close: Rect,
    pub picture: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub card: Rect,
    pub title: Option<Rect>,
    pub first_row: usize,
    tiles: Vec<Tile>,
    seen: Range<usize>,
}

struct Rows {
    tiles: Vec<Vec<Size>>,
    between: Size,
}

struct Pictured {
    head: i32,
    tall: i32,
    rows: Rows,
}

impl Rows {
    fn packed(sizes: impl Iterator<Item = Size>, most: i32, between: Size) -> Self {
        let mut tiles: Vec<Vec<Size>> = Vec::new();
        let mut taken = 0;

        for size in sizes {
            match tiles.last_mut() {
                Some(row) if taken + between.width + size.width <= most => {
                    taken += between.width + size.width;
                    row.push(size);
                }

                _ => {
                    taken = size.width;
                    tiles.push(vec![size]);
                }
            }
        }

        Self { tiles, between }
    }

    fn width_of(&self, row: &[Size]) -> i32 {
        row.iter().map(|size| size.width).sum::<i32>()
            + self.between.width * (row.len() as i32 - 1).max(0)
    }

    fn width(&self) -> i32 {
        self.tiles
            .iter()
            .map(|row| self.width_of(row))
            .max()
            .unwrap_or(0)
    }

    fn step(&self) -> i32 {
        self.tiles
            .first()
            .and_then(|row| row.first())
            .map_or(1, |size| size.height + self.between.height)
    }

    fn height_of(&self, count: usize) -> i32 {
        (count as i32 * self.step() - self.between.height).max(0)
    }

    fn that_fit(&self, height: i32) -> usize {
        ((height + self.between.height) / self.step()).max(1) as usize
    }

    fn row_of(&self, at: usize) -> usize {
        let mut before = 0;

        self.tiles
            .iter()
            .position(|row| {
                before += row.len();
                at < before
            })
            .unwrap_or(0)
    }
}

impl Pictured {
    const AROUND: i32 = 8;

    fn at(tall: i32, wished: &Wished<'_>, most: i32) -> Self {
        const HEAD: i32 = 32;
        const AROUND_THE_LINE: i32 = 12;
        const USUAL_LINE: i32 = 17;
        const WIDEST: i32 = 13;
        const OF_ITS_HEIGHT: i32 = 5;
        const BETWEEN: Size = Size {
            width: 2,
            height: 6,
        };

        let head = HEAD.max(wished.line + AROUND_THE_LINE);
        let least = match tall {
            ..100 => 118,
            100..140 => 130,
            _ => tall.max(150),
        } * (wished.line.max(USUAL_LINE) + USUAL_LINE)
            / (2 * USUAL_LINE);

        let widest = (tall * WIDEST / OF_ITS_HEIGHT)
            .max(least)
            .min(most - 2 * Self::AROUND);
        let width = |window: &Option<Size>| {
            window
                .filter(|size| size.height > 0)
                .map_or(least, |size| {
                    (f64::from(tall) * f64::from(size.width) / f64::from(size.height)).round()
                        as i32
                })
                .max(least)
                .min(widest)
        };
        let tiles = wished.windows.iter().map(|window| Size {
            width: width(window) + 2 * Self::AROUND,
            height: head + tall + Self::AROUND,
        });

        Self {
            head,
            tall,
            rows: Rows::packed(tiles, most, BETWEEN),
        }
    }

    fn that_fits(wished: &Wished<'_>) -> Self {
        const SMALLER_AND_SMALLER: [i32; 7] = [150, 128, 108, 86, 72, 60, 48];
        const LARGEST: i32 = 220;

        let room = wished.room.size;
        let usual = of_a_hundred(room.height, 15).clamp(SMALLER_AND_SMALLER[0], LARGEST);
        let talls = || {
            SMALLER_AND_SMALLER
                .into_iter()
                .map(|tall| tall * usual / SMALLER_AND_SMALLER[0])
        };
        let at = |tall: i32| {
            let share = if tall >= 128 { 74 } else { 89 };

            Self::at(tall, wished, of_a_hundred(room.width, share))
        };

        let within = |share: i32| {
            talls().map(at).find(|pictured| {
                pictured.rows.height_of(pictured.rows.tiles.len())
                    <= of_a_hundred(room.height, share) - 2 * Board::AROUND_PICTURES
            })
        };

        within(Board::CALM_SHARE)
            .or_else(|| within(Board::MOST_OF_A_HUNDRED))
            .unwrap_or_else(|| at(SMALLER_AND_SMALLER[SMALLER_AND_SMALLER.len() - 1]))
    }

    fn laid_in(&self, at: usize, row: usize, area: Rect) -> Tile {
        const SIDE_OF_A_SIGN: i32 = 16;
        const BESIDE: i32 = 8;
        const OUTWARD: i32 = 4;

        let (left, right) = (area.origin.x + Self::AROUND, area.right() - Self::AROUND);
        let icon = Rect::new(
            left,
            area.origin.y + (self.head - SIDE_OF_A_SIGN) / 2,
            SIDE_OF_A_SIGN,
            SIDE_OF_A_SIGN,
        );
        let title = icon.right() + BESIDE;

        Tile {
            at,
            row,
            area,
            icon,
            shows: Some(Shows {
                title: Rect::new(title, area.origin.y, right - title, self.head),
                close: Rect::new(
                    right + OUTWARD - SIDE_OF_A_CROSS,
                    area.origin.y + (self.head - SIDE_OF_A_CROSS) / 2,
                    SIDE_OF_A_CROSS,
                    SIDE_OF_A_CROSS,
                ),
                picture: Rect::new(left, area.origin.y + self.head, right - left, self.tall),
            }),
        }
    }
}

impl Board {
    const AROUND_PICTURES: i32 = 10;
    const CALM_SHARE: i32 = 60;
    const MOST_OF_A_HUNDRED: i32 = 92;

    pub fn of(wished: &Wished<'_>) -> Self {
        match wished.kind {
            Switcher::Pictures => Self::of_pictures(wished),
            Switcher::Icons => Self::of_icons(wished),
        }
    }

    fn of_pictures(wished: &Wished<'_>) -> Self {
        let pictured = Pictured::that_fits(wished);

        Self::around(
            wished,
            &pictured.rows,
            (pictured.rows.width(), Self::AROUND_PICTURES, 0),
            |rows, row| rows.width_of(row),
            |at, row, area| pictured.laid_in(at, row, area),
        )
    }

    fn of_icons(wished: &Wished<'_>) -> Self {
        const AROUND: i32 = 12;
        const SIDE: i32 = 76;
        const BETWEEN: i32 = 4;
        const MOST_IN_A_ROW: i32 = 11;
        const LEAST_IN_A_ROW: i32 = 4;
        const SIDE_OF_AN_ICON: i32 = 48;
        const ABOVE_THE_TITLE: i32 = 10;

        let wide = |count: i32| count * (SIDE + BETWEEN) - BETWEEN;
        let most = (of_a_hundred(wished.room.size.width, Self::MOST_OF_A_HUNDRED) - 2 * AROUND)
            .clamp(SIDE, wide(MOST_IN_A_ROW));

        let rows = Rows::packed(
            wished.windows.iter().map(|_| Size {
                width: SIDE,
                height: SIDE,
            }),
            most,
            Size {
                width: BETWEEN,
                height: BETWEEN,
            },
        );
        let widest = rows.width();

        Self::around(
            wished,
            &rows,
            (
                widest.max(wide(LEAST_IN_A_ROW)).min(most.max(widest)),
                AROUND,
                ABOVE_THE_TITLE + wished.line,
            ),
            |_, _| widest,
            |at, row, area| Tile {
                at,
                row,
                area,
                icon: area.inset((SIDE - SIDE_OF_AN_ICON) / 2),
                shows: None,
            },
        )
    }

    fn around(
        wished: &Wished<'_>,
        rows: &Rows,
        (width, around, title): (i32, i32, i32),
        width_of: impl Fn(&Rows, &[Size]) -> i32,
        laid: impl Fn(usize, usize, Rect) -> Tile,
    ) -> Self {
        let room = wished.room;
        let most = of_a_hundred(room.size.height, Self::MOST_OF_A_HUNDRED) - 2 * around - title;
        let count = rows.tiles.len();

        let seen = rows.that_fit(most).min(count);
        let chosen = rows.row_of(wished.chosen);

        let first = wished
            .first_row
            .clamp((chosen + 1).saturating_sub(seen), chosen)
            .min(count - seen);

        let size = Size {
            width: width + 2 * around,
            height: rows.height_of(seen) + 2 * around + title,
        };
        let card = Rect {
            origin: Point {
                x: room.origin.x + (room.size.width - size.width) / 2,
                y: room.origin.y + (room.size.height - size.height) / 2,
            },
            size,
        };

        let mut tiles = Vec::with_capacity(wished.windows.len());

        for (at, row) in rows.tiles.iter().enumerate() {
            let top = card.origin.y + around + (at as i32 - first as i32) * rows.step();
            let mut left = card.origin.x + (size.width - width_of(rows, row)) / 2;

            for size in row {
                let area = Rect::new(left, top, size.width, size.height);

                tiles.push(laid(tiles.len(), at, area));
                left += size.width + rows.between.width;
            }
        }

        Self {
            card,
            title: (title > 0).then(|| {
                Rect::new(
                    card.origin.x + around,
                    card.bottom() - around - wished.line,
                    width,
                    wished.line,
                )
            }),
            first_row: first,
            tiles,
            seen: first..first + seen,
        }
    }

    pub fn seen(&self) -> impl Iterator<Item = &Tile> {
        self.tiles
            .iter()
            .filter(|tile| self.seen.contains(&tile.row))
    }

    pub fn below(&self, at: Point) -> Option<&Tile> {
        self.seen().find(|tile| tile.area.holds(at))
    }

    pub fn toward(&self, from: usize, edge: Edge) -> Option<usize> {
        let from = self.tiles.get(from)?;
        let row = match edge {
            Edge::Top => from.row.checked_sub(1)?,
            Edge::Bottom => from.row + 1,
            Edge::Left | Edge::Right => return None,
        };
        let middle = |tile: &Tile| tile.area.origin.x + tile.area.size.width / 2;

        self.tiles
            .iter()
            .filter(|tile| tile.row == row)
            .min_by_key(|tile| (middle(tile) - middle(from)).abs())
            .map(|tile| tile.at)
    }
}

fn of_a_hundred(length: i32, share: i32) -> i32 {
    (i64::from(length) * i64::from(share) / 100) as i32
}

#[cfg(test)]
mod tests {
    use vde_config::Switcher;
    use vde_core::{Edge, Rect, Size};

    use super::{Board, Wished};

    const ROOM: Rect = Rect::new(0, 0, 1600, 952);
    const SHAPES: [(i32, i32); 8] = [
        (940, 640),
        (1100, 720),
        (700, 440),
        (760, 500),
        (680, 560),
        (0, 0),
        (560, 600),
        (780, 600),
    ];

    fn windows(count: usize) -> Vec<Option<Size>> {
        SHAPES
            .into_iter()
            .cycle()
            .take(count)
            .map(|(width, height)| (width > 0).then_some(Size { width, height }))
            .collect()
    }

    fn board(kind: Switcher, room: Rect, count: usize, chosen: usize) -> Board {
        Board::of(&Wished {
            kind,
            room,
            line: 17,
            windows: &windows(count),
            chosen,
            first_row: 0,
        })
    }

    #[test]
    fn eight_windows_lie_as_they_were_drawn() {
        let board = board(Switcher::Pictures, ROOM, 8, 1);
        let tiles: Vec<_> = board.seen().collect();
        let widths: Vec<i32> = tiles
            .iter()
            .map(|tile| tile.shows.unwrap().picture.size.width)
            .collect();

        assert_eq!(widths, [220, 229, 239, 228, 182, 150, 150, 195]);
        assert!(
            tiles
                .iter()
                .all(|tile| tile.shows.unwrap().picture.size.height == 150)
        );
        assert_eq!(tiles.last().unwrap().row, 1);
        assert_eq!(tiles[4].row, 1);
        assert_eq!(board.card.size.height, 2 * 190 + 6 + 20);
    }

    #[test]
    fn pictures_get_smaller_as_windows_get_more_and_never_leave_the_screen() {
        for room in [
            ROOM,
            Rect::new(30, 40, 1280, 680),
            Rect::new(0, 0, 3840, 2112),
        ] {
            let mut before = i32::MAX;

            for count in [1, 8, 30, 60] {
                let board = board(Switcher::Pictures, room, count, 0);
                let tall = board
                    .seen()
                    .next()
                    .unwrap()
                    .shows
                    .unwrap()
                    .picture
                    .size
                    .height;

                assert!(room.contains(&board.card), "{count} {:?}", board.card);
                assert!(tall <= before, "{count}");
                assert!(board.seen().all(|tile| board.card.contains(&tile.area)));

                before = tall;
            }
        }
    }

    #[test]
    fn what_does_not_fit_is_left_out_and_comes_as_it_is_chosen() {
        for kind in [Switcher::Pictures, Switcher::Icons] {
            let room = Rect::new(0, 0, 800, 480);

            for chosen in [0, 150, 299] {
                let board = board(kind, room, 300, chosen);

                assert!(board.seen().count() < 300);
                assert!(board.seen().any(|tile| tile.at == chosen), "{chosen}");
                assert!(board.seen().all(|tile| board.card.contains(&tile.area)));
            }
        }
    }

    #[test]
    fn icons_lie_eleven_in_a_row_over_the_title_of_the_chosen_one() {
        let board = board(Switcher::Icons, ROOM, 28, 8);
        let title = board.title.unwrap();

        assert_eq!(board.card.size.width, 11 * 80 - 4 + 24);
        assert_eq!(board.seen().filter(|tile| tile.row == 0).count(), 11);
        assert_eq!(board.seen().last().unwrap().row, 2);
        assert!(
            board
                .seen()
                .all(|tile| tile.area.bottom() <= title.origin.y)
        );
    }

    #[test]
    fn up_and_down_go_to_the_nearest_window_of_the_next_row() {
        let board = board(Switcher::Icons, ROOM, 28, 0);

        assert_eq!(board.toward(1, Edge::Bottom), Some(12));
        assert_eq!(board.toward(12, Edge::Top), Some(1));
        assert_eq!(board.toward(20, Edge::Bottom), Some(27));
        assert_eq!(board.toward(1, Edge::Top), None);
        assert_eq!(board.toward(27, Edge::Bottom), None);
    }
}
