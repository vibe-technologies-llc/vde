use std::{rc::Rc, sync::Arc, time::Instant};

use vde_color::Display;
use vde_core::{Picture, Pixels, Rgb, Seen, Size};
use vde_vk::Onto;
use vde_widgets::{Lettered, POINTS_OF_A_CELL, Rect, Shape};

use crate::{
    Canvas, CellCursor, CellCursorShape, CellGround, CellLetter, CellLine, CellPicture, CellPlace,
    CellRow, CellText, Cells, PlacedCells, Renderer, Scene, Sketched, Underlined,
};

const BLACK: Rgb = Rgb::new(0, 0, 0);
const WHITE: Rgb = Rgb::new(255, 255, 255);
const RED: Rgb = Rgb::new(255, 0, 0);
const BLUE: Rgb = Rgb::new(0, 0, 255);

struct Board {
    renderer: Renderer,
    canvas: Canvas,
    place: CellPlace,
    cell: (usize, usize),
    size: Size,
}

struct Shown {
    pixels: Vec<[u8; 4]>,
    width: usize,
    cell: (usize, usize),
}

fn lettered() -> Lettered {
    Lettered {
        family: Arc::from(""),
        points: POINTS_OF_A_CELL,
        weight: 400,
        bold_weight: 700,
        bold: None,
        features: Arc::default(),
        letter_spacing: 0.0,
        line_spacing: 0.0,
        joins: false,
    }
}

fn letter(column: u16, text: char) -> CellLetter {
    CellLetter {
        columns: column..column + 1,
        text: CellText::Letter(text),
        colour: WHITE,
        behind: BLACK,
        is_bold: false,
        is_slanted: false,
        has_room_beside: false,
    }
}

fn row_of(text: &str) -> Arc<CellRow> {
    Arc::new(CellRow {
        letters: (0..)
            .zip(text.chars())
            .filter(|(_, letter)| *letter != ' ')
            .map(|(column, text)| letter(column, text))
            .collect(),
        ..CellRow::default()
    })
}

fn cells_of(rows: Vec<Arc<CellRow>>, columns: u16) -> Cells {
    Cells {
        rows,
        columns,
        lettered: lettered(),
        shift: 0.0,
        cursor: None,
        pictures: Vec::new(),
    }
}

impl Board {
    fn of(columns: usize, rows: usize) -> Self {
        let renderer = Renderer::open_to_draw().unwrap();
        let measure = renderer.letters().measure(1.0);
        let letters = measure.cells_of(&lettered());
        let cell = (letters.width as usize, letters.height as usize);
        let size = Size {
            width: (columns * cell.0) as i32,
            height: (rows * cell.1) as i32,
        };

        let canvas = renderer
            .canvas_to_read(Onto::plain(size), &Display::SRGB)
            .unwrap();

        Self {
            renderer,
            canvas,
            place: CellPlace::new(),
            cell,
            size,
        }
    }

    fn scene(&self, cells: &Rc<Cells>) -> Scene {
        let mut scene = Scene::default();

        scene.cells(PlacedCells {
            place: self.place.clone(),
            cells: Rc::clone(cells),
        });
        scene.sketched(Sketched {
            shapes: vec![Shape::Picture {
                rect: Rect::new(0.0, 0.0, self.size.width as f32, self.size.height as f32),
                picture: self.place.picture().clone(),
                opacity: 1.0,
            }],
            from: (0.0, 0.0),
            scale: 1.0,
            stretched: (1.0, 1.0),
        });
        scene
    }

    fn drawn(&mut self, cells: Cells) -> Shown {
        let scene = self.scene(&Rc::new(cells));

        self.canvas.draw_to_read(&scene).unwrap();

        let bytes = self.canvas.read().unwrap().unwrap();

        Shown {
            pixels: bytes.as_chunks::<4>().0.to_vec(),
            width: self.size.width as usize,
            cell: self.cell,
        }
    }
}

impl Shown {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let [blue, green, red, _] = self.pixels[y * self.width + x];

        [red, green, blue]
    }

    fn cell(&self, column: usize, row: usize) -> Vec<[u8; 3]> {
        let (wide, tall) = self.cell;

        (0..tall)
            .flat_map(|y| (0..wide).map(move |x| (x, y)))
            .map(|(x, y)| self.at(column * wide + x, row * tall + y))
            .collect()
    }

    fn ink_in(&self, column: usize, row: usize) -> u32 {
        self.cell(column, row)
            .iter()
            .map(|[red, ..]| u32::from(*red))
            .sum()
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn letters_stand_in_their_cells_and_only_there() {
    let mut board = Board::of(4, 2);

    let seen = board.drawn(cells_of(vec![row_of("H  H"), row_of(" H")], 4));

    assert!(seen.ink_in(0, 0) > 2000);
    assert_eq!(seen.cell(0, 0), seen.cell(3, 0));
    assert_eq!(seen.cell(0, 0), seen.cell(1, 1));
    assert_eq!(seen.ink_in(1, 0), 0);
    assert_eq!(seen.ink_in(2, 1), 0);
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn drawn_signs_meet_without_a_gap_across_and_down() {
    let mut board = Board::of(3, 3);

    let seen = board.drawn(cells_of(
        vec![row_of("─┬─"), row_of("█│█"), row_of("─┴─")],
        3,
    ));
    let (wide, tall) = seen.cell;
    let lit = |x: usize, y: usize| seen.at(x, y) == [255; 3];

    let across = (0..tall).find(|y| lit(0, *y)).unwrap();
    let upright = (wide..2 * wide).find(|x| lit(*x, tall)).unwrap();

    assert!((0..3 * wide).all(|x| lit(x, across)));
    assert!((across..2 * tall + across).all(|y| lit(upright, y)));
    assert!(seen.cell(0, 1).iter().all(|pixel| *pixel == [255; 3]));
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_bold_letter_is_heavier_and_a_slanted_one_leans() {
    let mut board = Board::of(3, 1);
    let row = CellRow {
        letters: vec![
            letter(0, 'l'),
            CellLetter {
                is_bold: true,
                ..letter(1, 'l')
            },
            CellLetter {
                is_slanted: true,
                ..letter(2, 'l')
            },
        ],
        ..CellRow::default()
    };

    let seen = board.drawn(cells_of(vec![Arc::new(row)], 3));

    assert!(seen.ink_in(1, 0) > seen.ink_in(0, 0) * 11 / 10);
    assert_ne!(seen.cell(2, 0), seen.cell(0, 0));
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn grounds_reach_the_edges_of_their_cells_and_lines_go_below_the_letters() {
    let mut board = Board::of(7, 1);
    let kinds = [
        Underlined::Once,
        Underlined::Twice,
        Underlined::Wavy,
        Underlined::Dotted,
        Underlined::Dashed,
    ];
    let line = |column: u16, underlined: Underlined| CellLine {
        columns: column..column + 1,
        colour: RED,
        underlined,
        is_struck: false,
        is_overlined: false,
    };

    let mut lines: Vec<CellLine> = (1..).zip(kinds).map(|(at, kind)| line(at, kind)).collect();

    lines.push(CellLine {
        is_struck: true,
        ..line(6, Underlined::Not)
    });

    let row = CellRow {
        grounds: vec![CellGround {
            columns: 0..1,
            colour: BLUE,
        }],
        lines,
        ..CellRow::default()
    };
    let seen = board.drawn(cells_of(vec![Arc::new(row)], 7));
    let (wide, tall) = seen.cell;

    let rows_of = |column: usize| -> Vec<usize> {
        (0..tall)
            .filter(|y| (0..wide).any(|x| seen.at(column * wide + x, *y)[0] > 100))
            .collect()
    };

    assert!(seen.cell(0, 0).iter().all(|pixel| *pixel == [0, 0, 255]));
    assert!(rows_of(0).is_empty());

    for column in 1..=5 {
        let rows = rows_of(column);

        assert!(!rows.is_empty(), "{column}");
        assert!(rows[0] > tall / 2, "{column}: {rows:?}");
    }

    assert_eq!(rows_of(2).len(), 2 * rows_of(1).len());
    assert!(
        rows_of(6)
            .iter()
            .all(|y| (tall / 4..tall * 3 / 4).contains(y))
    );
    assert_eq!(
        (1..=5)
            .map(|column| seen.cell(column, 0))
            .collect::<std::collections::HashSet<_>>()
            .len(),
        5
    );
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_cursor_takes_each_of_its_shapes_and_the_letter_below_a_block_changes_its_colour() {
    let mut board = Board::of(2, 1);

    let mut drawn = |shape| {
        board.drawn(Cells {
            cursor: Some(CellCursor {
                row: 0,
                columns: 0..1,
                shape,
                colour: WHITE,
                letter: BLACK,
            }),
            ..cells_of(vec![row_of("HH")], 2)
        })
    };

    let block = drawn(CellCursorShape::Block);
    let hollow = drawn(CellCursorShape::Hollow);
    let beam = drawn(CellCursorShape::Beam);
    let underline = drawn(CellCursorShape::Underline);
    let (wide, tall) = block.cell;

    assert_eq!(block.at(0, 0), [255; 3]);
    assert!(block.cell(0, 0).contains(&[0; 3]));
    assert_eq!(hollow.at(wide - 1, tall - 1), [255; 3]);
    assert!((0..tall).all(|y| beam.at(0, y) == [255; 3]));
    assert_eq!(beam.at(wide - 1, 0), [0; 3]);
    assert!((0..wide).all(|x| underline.at(x, tall - 1) == [255; 3]));

    for seen in [&hollow, &beam, &underline] {
        assert_eq!(seen.cell(1, 0), block.cell(1, 0));
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_wide_letter_and_a_picture_of_one_keep_to_their_two_cells() {
    let mut board = Board::of(5, 1);
    let wide = |column: u16, text: &str| CellLetter {
        columns: column..column + 2,
        text: CellText::Joined(Box::from(text)),
        ..letter(column, ' ')
    };
    let row = CellRow {
        letters: vec![wide(0, "漢"), wide(3, "👍🏽")],
        ..CellRow::default()
    };

    let seen = board.drawn(cells_of(vec![Arc::new(row)], 5));

    assert!(seen.ink_in(0, 0) > 0 && seen.ink_in(1, 0) > 0);
    assert!(seen.ink_in(2, 0) < 300, "{}", seen.ink_in(2, 0));
    assert!(seen.ink_in(3, 0) > 0 && seen.ink_in(4, 0) > 0);
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_sign_in_one_cell_is_drawn_as_text_and_in_two_as_an_emoji() {
    let mut board = Board::of(5, 1);
    let wide = CellLetter {
        columns: 3..5,
        text: CellText::Joined(Box::from("❤\u{fe0f}")),
        ..letter(3, ' ')
    };
    let row = CellRow {
        letters: vec![letter(0, '❤'), wide],
        ..CellRow::default()
    };

    let seen = board.drawn(cells_of(vec![Arc::new(row)], 5));
    let has_colours = |column: usize| {
        (seen.cell(column, 0).iter()).any(|[red, _, blue]| red.abs_diff(*blue) > 60)
    };

    assert!(seen.ink_in(0, 0) > 0);
    assert!(!has_colours(0));
    assert!(has_colours(3));
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_picture_lies_below_or_above_the_letters_and_shows_the_part_asked_for() {
    let mut board = Board::of(2, 1);
    let size = Size {
        width: 2,
        height: 1,
    };
    let picture = Picture::from(Pixels {
        size,
        bytes: vec![255, 0, 0, 255, 0, 0, 255, 255],
    });
    let (wide, tall) = (board.cell.0 as f32, board.cell.1 as f32);

    let mut drawn = |is_below_the_letters| {
        board.drawn(Cells {
            pictures: vec![CellPicture {
                picture: picture.clone(),
                seen: Seen::WHOLE.cut([0.5, 1.0], [0.0, 1.0]),
                at: Rect::new(0.0, 0.0, wide, tall),
                is_below_the_letters,
            }],
            ..cells_of(vec![row_of("HH")], 2)
        })
    };

    let below = drawn(true);
    let above = drawn(false);

    assert_eq!(below.at(0, 0), [255, 0, 0]);
    assert!(below.cell(0, 0).contains(&[255; 3]));
    assert!(above.cell(0, 0).iter().all(|pixel| *pixel == [255, 0, 0]));
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_row_that_changed_alone_is_all_that_is_drawn_again() {
    let mut board = Board::of(20, 30);
    let rows: Vec<Arc<CellRow>> = (0..30).map(|row| row_of(&format!("row {row}"))).collect();
    let mut anew = rows.clone();

    anew[7] = row_of("another text here");
    board.drawn(cells_of(rows, 20));
    board.drawn(cells_of(anew.clone(), 20));

    let tall = board.cell.1 as i32;
    let lies = board
        .canvas
        .changed()
        .iter()
        .all(|area| area.origin.y >= 7 * tall - 2 && area.bottom() <= 8 * tall + 2);

    assert!(lies, "{:?}", board.canvas.changed());

    board.drawn(cells_of(anew, 20));

    assert_eq!(board.canvas.changed(), []);
}

#[test]
#[ignore = "measures a full screen of 200 by 60"]
fn what_a_full_screen_costs() {
    const COLUMNS: usize = 200;
    const ROWS: usize = 60;
    const TIMES: u32 = 200;

    let mut board = Board::of(COLUMNS, ROWS);
    let line = |seed: usize| -> Arc<CellRow> {
        let text: String = (0..COLUMNS)
            .map(|at| char::from(b'!' + ((at * 7 + seed * 13) % 94) as u8))
            .collect();

        row_of(&text)
    };
    let rows: Vec<Arc<CellRow>> = (0..ROWS).map(line).collect();

    board.drawn(cells_of(rows.clone(), COLUMNS as u16));

    let mut measure = |name: &str, made: &dyn Fn(usize) -> Vec<Arc<CellRow>>| {
        let screens: Vec<Scene> = (0..TIMES as usize)
            .map(|time| board.scene(&Rc::new(cells_of(made(time), COLUMNS as u16))))
            .collect();
        let mut spent = Vec::new();

        for scene in &screens {
            let began = Instant::now();

            board.canvas.draw_to_read(scene).unwrap();
            spent.push(began.elapsed());
            board.canvas.read().unwrap();
        }

        spent.sort();
        eprintln!(
            "{name}: median {:?}, best {:?}",
            spent[spent.len() / 2],
            spent[0]
        );
    };

    measure("nothing changed", &|_| rows.clone());
    measure("one row changed", &|time| {
        let mut rows = rows.clone();

        rows[30] = line(1000 + time);
        rows
    });
    measure("every row changed", &|time| {
        (0..ROWS).map(|row| line(row + time * 61)).collect()
    });
    drop(board.renderer);
}
