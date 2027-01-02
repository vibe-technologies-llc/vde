use std::{sync::Arc, time::Instant};

use vde_aloud::{Bounds, Role, Unit, Written, slice};
use vde_config::Settings;
use vde_core::{Columns, Key, KeyEvent, LetterSpan, Modifiers, Secret, columns};
use vde_document::{Action, Document, Ending, Needle, Rope, Selection};
use vde_syntax::{Colouring, Language};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Letters, Measure, Rect, RowFont, Ruler, Shape, Size};

use super::Face;
use crate::{app::App, desk::Desk, editor::Board, element::Element, page::Deed};

const CELL: f32 = 8.0;
const FAMILY: &str = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";

#[derive(Debug)]
struct Typesetter;

struct Reader {
    document: Document,
    colouring: Option<Colouring>,
    marked: Option<Needle>,
    wraps: bool,
    is_written_as_the_interface: bool,
}

impl Ruler for Typesetter {
    fn cells_at(&self, _: f32) -> Option<Letters> {
        Some(Letters {
            width: CELL,
            height: 17.0,
            baseline: 13.0,
            capital: 9.0,
        })
    }

    fn width_of(&self, text: &str, _: Size, _: bool) -> f32 {
        text.chars().map(columns).sum::<usize>() as f32 * CELL
    }

    fn spans_in_columns(
        &self,
        text: &str,
        _: RowFont,
        set_in: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        let rope = Rope::from(text);
        let letters: Vec<(usize, &str)> =
            std::iter::successors(Some(0), |at| Some(rope.next_letter(*at)))
                .take_while(|at| *at < text.len())
                .map(|at| (at, &text[at..rope.next_letter(at)]))
                .collect();
        let strong: Vec<Option<bool>> = letters
            .iter()
            .map(|(_, letter)| {
                let first = letter.chars().next()?;

                if ('\u{590}'..='\u{5ff}').contains(&first) {
                    Some(true)
                } else {
                    first.is_alphanumeric().then_some(false)
                }
            })
            .collect();
        let base = set_in.is_leftward;

        let ways: Vec<bool> = (0..letters.len())
            .map(|at| {
                strong[at].unwrap_or_else(|| {
                    let before = strong[..at].iter().rev().flatten().next();
                    let after = strong[at..].iter().flatten().next();

                    match (before, after) {
                        (Some(before), Some(after)) if before == after => *before,
                        _ => base,
                    }
                })
            })
            .collect();

        let mut runs: Vec<Vec<usize>> = Vec::new();

        for at in 0..letters.len() {
            match runs.last_mut() {
                Some(run) if ways[run[0]] == ways[at] => run.push(at),
                _ => runs.push(vec![at]),
            }
        }

        if base {
            runs.reverse();
        }

        let mut spans: Vec<LetterSpan> = letters
            .iter()
            .map(|(start, letter)| LetterSpan {
                start: *start,
                end: start + letter.len(),
                left: 0.0,
                right: 0.0,
                is_leftward: false,
            })
            .collect();
        let mut left = 0.0;

        for mut run in runs {
            if ways[run[0]] {
                run.reverse();
            }

            for at in run {
                let letter = letters[at].1;
                let wide = match letter {
                    "\t" => {
                        let stop = set_in.tab as f32 * set_in.width;

                        ((left / stop).floor() + 1.0) * stop - left
                    }

                    "m" if !set_in.are_kept => 12.0,
                    "i" if !set_in.are_kept => 4.0,
                    _ if letter.contains('\u{200d}') => 2.0 * set_in.width,
                    _ => letter.chars().next().map_or(0, columns) as f32 * set_in.width,
                };

                spans[at].left = left;
                left += wide;
                spans[at].right = left;
                spans[at].is_leftward = ways[at];
            }
        }

        Some(spans.into())
    }

    fn bold_spans_in_columns(
        &self,
        text: &str,
        font: RowFont,
        set_in: Columns,
    ) -> Option<Arc<[LetterSpan]>> {
        const WIDER: f32 = 1.5;

        let plain = self.spans_in_columns(text, font, set_in)?;
        let widened = plain.iter().map(|span| LetterSpan {
            left: span.left * WIDER,
            right: span.right * WIDER,
            ..*span
        });

        Some(widened.collect())
    }
}

impl App for Reader {
    type Message = Action;

    fn title(&self) -> String {
        "Reader".to_owned()
    }

    fn view(&self) -> Element<Action> {
        let mut element = Element::editor("text", self.document.snapshot(), |action| action);

        if let Element::Editor(editor) = &mut element {
            editor.wraps = self.wraps;
            editor.colouring = self.colouring.clone();
            editor.marked = self.marked.clone();
            editor.is_written_as_the_interface = self.is_written_as_the_interface;
        }

        element
    }

    fn update(&mut self, action: Action, _: &mut Desk<Action>) {
        self.document.apply(action);
    }
}

fn read(text: &str, change: impl FnOnce(&mut Reader)) -> Face<Reader> {
    let mut app = Reader {
        document: Document::of(Rope::from(text), Ending::Lf),
        colouring: None,
        marked: None,
        wraps: true,
        is_written_as_the_interface: false,
    };

    change(&mut app);

    let measure = Measure {
        ruler: Some(Arc::new(Typesetter)),
        ..Measure::like(1.0, CELL, 17.0)
    };
    let mut face = Face::new(app, &Settings::default(), Desk::default(), measure);

    face.is_still = true;
    face.settle(Instant::now());
    face
}

fn walk(face: &mut Face<Reader>, key: Key) {
    face.typed(&KeyEvent::pressed(key, Modifiers::NONE), Instant::now());
    face.settle(Instant::now());
}

fn board(face: &mut Face<Reader>) -> Board {
    face.settle(Instant::now());

    face.page
        .targets
        .iter()
        .find_map(|target| match &target.deed {
            Deed::Edit { board, .. } => Some(board.clone()),
            _ => None,
        })
        .unwrap()
}

fn head(face: &Face<Reader>) -> usize {
    face.app.document.selection().head
}

fn caret(face: &mut Face<Reader>) -> (f32, f32) {
    let board = board(face);
    let view = face.editors["text"];
    let shown = face.app.document.snapshot();

    let caret = board
        .caret_of(&view, &shown.text, shown.selection.head)
        .unwrap();

    (
        caret.x - board.text.x,
        ((caret.y - board.text.y) / board.row).round(),
    )
}

fn point_at(face: &mut Face<Reader>, x: f32, row: usize) {
    let board = board(face);
    let margins = face.extent.margins();

    let moved = Pointed::Moved {
        x: f64::from(board.text.x + x) + f64::from(margins.left),
        y: f64::from(board.text.y + (row as f32 + 0.5) * board.row) + f64::from(margins.top),
    };
    let button = PointerButton::Left;
    let now = Instant::now();

    face.clicked = None;
    face.point(moved, now);
    face.point(Pointed::Pressed { button, at: 0 }, now);
    face.point(Pointed::Released { button }, now);
    face.settle(now);
}

fn lit(face: &mut Face<Reader>, row: usize) -> Vec<(f32, f32)> {
    let board = board(face);
    let top = (board.text.y + row as f32 * board.row).round();

    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Fill { rect, .. } => Some(*rect),
            _ => None,
        })
        .filter(|rect| {
            rect.y >= top
                && rect.bottom() <= top + board.row
                && rect.height > board.row / 2.0
                && rect.width >= CELL
                && rect.width < board.area.width
        })
        .map(|rect: Rect| (rect.x - board.text.x, rect.x + rect.width - board.text.x))
        .collect()
}

fn lines_set(face: &Face<Reader>) -> Vec<&str> {
    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Line { line, .. } => Some(&*line.text),
            _ => None,
        })
        .collect()
}

#[test]
fn only_what_needs_it_is_set_as_a_line_and_the_rest_stays_in_cells() {
    let face = read(
        "plain\n\tcode();\nza\u{17c}\u{f3}\u{142}\u{107} \u{6f22}\u{5b57}\nab \u{5d0}",
        |_| {},
    );

    assert_eq!(lines_set(&face), ["ab \u{5d0}"]);
}

#[test]
fn the_arrows_go_to_the_side_that_is_pressed_and_on_to_the_next_line_at_the_edge() {
    let mut face = read("ab \u{5d0}\u{5d1}\u{5d2} cd\nx", |_| {});

    let onward: Vec<f32> = (0..9)
        .map(|_| {
            walk(&mut face, Key::Right);
            caret(&mut face).0 / CELL
        })
        .collect();

    assert_eq!(onward, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]);
    assert_eq!(head(&face), 12);

    walk(&mut face, Key::Right);

    assert_eq!(caret(&mut face), (0.0, 1.0));

    walk(&mut face, Key::Left);

    assert_eq!(caret(&mut face), (9.0 * CELL, 0.0));

    let back: Vec<f32> = (0..9)
        .map(|_| {
            walk(&mut face, Key::Left);
            caret(&mut face).0 / CELL
        })
        .collect();

    assert_eq!(back, [8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0, 0.0]);
    assert_eq!(head(&face), 0);
}

#[test]
fn a_press_lands_by_what_is_seen() {
    let mut face = read("ab \u{5d0}\u{5d1}\u{5d2} cd", |_| {});

    point_at(&mut face, 3.2 * CELL, 0);

    assert_eq!(head(&face), 9);
    assert_eq!(caret(&mut face).0, 3.0 * CELL);

    point_at(&mut face, 5.8 * CELL, 0);

    assert_eq!(head(&face), 3);
    assert_eq!(caret(&mut face).0, 6.0 * CELL);
}

#[test]
fn what_is_chosen_and_what_is_found_are_lit_where_they_stand() {
    let mut face = read("ab \u{5d0}\u{5d1}\u{5d2} cd", |_| {});

    face.say(
        Action::Select {
            selection: Selection { anchor: 1, head: 5 },
            follows: true,
        },
        Instant::now(),
    );

    assert_eq!(
        lit(&mut face, 0),
        [(CELL, 3.0 * CELL), (5.0 * CELL, 6.0 * CELL)]
    );

    let mut face = read("ab \u{5d0}\u{5d1}\u{5d2} cd \u{5d1}", |reader| {
        reader.marked = Needle::of("\u{5d1}", false);
    });

    assert_eq!(
        lit(&mut face, 0),
        [(4.0 * CELL, 5.0 * CELL), (10.0 * CELL, 11.0 * CELL)]
    );
}

#[test]
fn up_and_down_keep_the_place_that_is_seen() {
    let mut face = read("abcdef\nx \u{5d0}\u{5d1}\u{5d2} y\nabcdef", |_| {});

    point_at(&mut face, 4.0 * CELL, 0);
    walk(&mut face, Key::Down);

    assert_eq!(caret(&mut face), (4.0 * CELL, 1.0));

    walk(&mut face, Key::Down);

    assert_eq!(caret(&mut face), (4.0 * CELL, 2.0));
    assert_eq!(head(&face), face.app.document.text().line_start(2) + 4);
}

#[test]
fn a_line_begun_from_the_right_stands_at_the_right_unless_it_is_of_a_program() {
    let hebrew = "\u{5d0}\u{5d1}\u{5d2}";
    let mut face = read(hebrew, |_| {});

    let room = board(&mut face).text.width - board(&mut face).spacing;

    walk(&mut face, Key::Home);

    assert_eq!(caret(&mut face).0, room);

    walk(&mut face, Key::End);

    assert_eq!(caret(&mut face).0, room - 3.0 * CELL);

    let mut face = read(hebrew, |reader| {
        reader.colouring = Some(Colouring::new(Language::Rust, |_| {}));
    });

    walk(&mut face, Key::Home);

    assert_eq!(caret(&mut face).0, 3.0 * CELL);

    walk(&mut face, Key::End);

    assert_eq!(caret(&mut face).0, 0.0);
}

#[test]
fn an_emoji_of_several_people_takes_the_room_of_one() {
    let mut face = read(&format!("{FAMILY}x"), |_| {});

    walk(&mut face, Key::End);

    assert_eq!(caret(&mut face).0, 3.0 * CELL);

    point_at(&mut face, 1.9 * CELL, 0);

    assert_eq!(head(&face), FAMILY.len());

    walk(&mut face, Key::Left);

    assert_eq!(head(&face), 0);
}

#[test]
fn rows_are_broken_by_the_room_the_letters_take_as_they_are_set() {
    let mut face = read(&FAMILY.repeat(200), |_| {});

    let board = board(&mut face);
    let shown = face.app.document.snapshot();

    let first = board.rows(&shown.text).of(0);
    let in_a_row = board.columns.unwrap() / 2;

    assert_eq!(first.end, in_a_row * FAMILY.len());
}

#[test]
fn what_is_composed_stands_among_the_letters_and_the_cursor_after_it() {
    let mut face = read("\u{5d0} ab", |reader| {
        reader.colouring = Some(Colouring::new(Language::Rust, |_| {}));
    });

    walk(&mut face, Key::End);

    face.extent.states.is_full_screen = true;
    face.focused = Some(face.page.targets[0].who);
    face.composing = Secret::of("cd");
    face.is_stale = true;
    face.settle(Instant::now());

    assert_eq!(lines_set(&face), ["\u{5d0} abcd"]);
    assert_eq!(
        face.typed_at.map(|rect| rect.x - board(&mut face).text.x),
        Some(4.0 * CELL)
    );
}

#[test]
fn an_editor_in_the_letters_of_the_interface_gives_each_letter_its_width() {
    let mut face = read("mmii", |reader| reader.is_written_as_the_interface = true);

    walk(&mut face, Key::End);

    assert_eq!(caret(&mut face).0, 32.0);

    point_at(&mut face, 25.0, 0);

    assert_eq!(head(&face), 2);

    let mut face = read(&"m".repeat(300), |reader| {
        reader.is_written_as_the_interface = true;
    });

    let board = board(&mut face);
    let shown = face.app.document.snapshot();

    let first = board.rows(&shown.text).of(0);

    assert_eq!(first.end, (board.text.width / 12.0) as usize);
}

#[test]
fn a_long_line_that_is_not_wrapped_is_scrolled_to_where_its_letters_end() {
    let text = format!("{}x", FAMILY.repeat(100));
    let mut face = read(&text, |reader| reader.wraps = false);

    walk(&mut face, Key::End);

    let board = board(&mut face);
    let across = face.editors["text"].across;

    assert!(across > 0.0);
    assert!(201.0 * CELL - across <= board.text.width);
}

fn in_markdown(reader: &mut Reader) {
    reader.colouring = Some(Colouring::new(Language::Markdown, |_| {}));
}

#[test]
fn a_heading_in_letters_of_their_own_widths_is_bold_and_the_cursor_goes_by_the_bold_letters() {
    let hebrew = "\u{5d0}\u{5d1}\u{5d2}";
    let mut face = read(
        &format!("# ab {hebrew}\n\nab {hebrew}\n```\n# {hebrew}\n"),
        in_markdown,
    );

    let bold: Vec<(&str, bool)> = face
        .shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Line { line, .. } => Some((&*line.text, line.is_bold)),
            _ => None,
        })
        .collect();

    assert_eq!(
        bold,
        [
            (&*format!("# ab {hebrew}"), true),
            (&*format!("ab {hebrew}"), false),
            (&*format!("# {hebrew}"), false),
        ]
    );

    for _ in 0..4 {
        walk(&mut face, Key::Right);
    }

    assert_eq!(caret(&mut face).0, 4.0 * CELL * 1.5);
}

#[test]
fn a_heading_is_wrapped_by_the_room_its_bold_letters_take() {
    let words = "\u{5d0}\u{5d1}\u{5d2} ".repeat(100);
    let first_row_of = |text: &str| {
        let mut face = read(text, in_markdown);

        let board = board(&mut face);
        let shown = face.app.document.snapshot();

        let row = board.rows(&shown.text).of(0);

        shown.text.slice(row.start..row.end).chars().count()
    };

    let plain = first_row_of(&format!("x {words}"));
    let bold = first_row_of(&format!("# {words}"));

    assert!(bold * 3 <= plain * 2 + 8, "{bold} {plain}");
}

fn lines_placed(face: &Face<Reader>) -> Vec<(String, i32)> {
    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Line { line, rect, .. } => Some((line.text.to_string(), rect.x as i32)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_very_long_line_that_is_not_wrapped_is_set_as_its_letters_join_where_it_is_looked_at() {
    let hebrew = "\u{5d0}\u{5d1}\u{5d2}";
    let text = format!("ab {hebrew} {FAMILY} cd, ").repeat(600);
    let in_a_piece = text.floor_char_boundary(text.len() / 2);

    let at = in_a_piece + text[in_a_piece..].find("cd").unwrap();
    let mut face = read(&text, |reader| reader.wraps = false);

    face.say(
        Action::Select {
            selection: Selection::at(at),
            follows: true,
        },
        Instant::now(),
    );
    face.settle(Instant::now());

    let repeated = text[..at].matches(FAMILY).count() as f32;
    let letters_before = (repeated - 1.0) * 14.0 + 10.0;
    let board = board(&mut face);
    let across = face.editors["text"].across;
    let (x, _) = caret(&mut face);

    assert!(!lines_set(&face).is_empty());
    assert!(lines_set(&face).iter().all(|line| line.len() < 4096));
    assert_eq!(x + across, letters_before * CELL);
    assert!((0.0..board.text.width).contains(&x));

    point_at(&mut face, x - 9.0 * CELL, 0);

    assert_eq!(caret(&mut face).0, x - 9.0 * CELL);

    let onward: Vec<f32> = (0..60)
        .map(|_| {
            walk(&mut face, Key::Right);
            caret(&mut face).0 + face.editors["text"].across
        })
        .collect();

    assert!(onward.is_sorted(), "{onward:?}");
}

#[test]
fn a_very_long_line_typed_into_lies_as_one_that_is_read_anew() {
    let hebrew = "\u{5d0}\u{5d1}\u{5d2}";

    for begins in ["ab", hebrew] {
        let text = format!(
            "x\n{begins} {}\ny",
            format!("{hebrew} cd {FAMILY}, ").repeat(700)
        );
        let middle = text.floor_char_boundary(text.len() / 2);

        let at = middle + text[middle..].find("cd").unwrap();
        let mut face = read(&text, |reader| reader.wraps = false);

        face.say(
            Action::Select {
                selection: Selection::at(at),
                follows: true,
            },
            Instant::now(),
        );
        face.settle(Instant::now());

        for nth in 0..30 {
            let typed = ["e", "\u{5d4}", " ", "\u{301}"][nth % 4];

            face.say(Action::Type(typed.to_owned()), Instant::now());
            face.settle(Instant::now());
        }

        face.say(Action::Erase { by_word: true }, Instant::now());
        face.settle(Instant::now());

        let shown = face.app.document.snapshot();
        let whole = shown.text.slice(0..shown.text.len());

        let mut anew = read(&whole, |reader| reader.wraps = false);

        anew.say(
            Action::Select {
                selection: shown.selection,
                follows: true,
            },
            Instant::now(),
        );
        anew.settle(Instant::now());
        anew.editors.insert("text".to_owned(), face.editors["text"]);
        anew.is_stale = true;
        anew.settle(Instant::now());

        let (typed, read_anew) = (caret(&mut face), caret(&mut anew));

        assert_eq!(typed, read_anew);

        let widest = |face: &mut Face<Reader>| {
            let view = face.editors["text"];
            let text = face.app.document.snapshot().text;

            board(face).furthest_across(&view, &text)
        };

        assert_eq!(widest(&mut face), widest(&mut anew));
        assert!(!lines_placed(&face).is_empty());
    }
}

#[test]
fn what_is_composed_in_a_very_long_line_moves_what_follows_it() {
    let text = "\u{5d0} cd, ".repeat(2000);
    let mut face = read(&text, |reader| reader.wraps = false);

    let wide = |face: &Face<Reader>| {
        lines_placed(face)
            .into_iter()
            .map(|(_, left)| left)
            .max()
            .unwrap()
    };
    let before = wide(&face);

    face.extent.states.is_full_screen = true;
    face.focused = Some(face.page.targets[0].who);
    face.composing = Secret::of("xyz");
    face.is_stale = true;
    face.settle(Instant::now());

    assert!(lines_set(&face)[0].starts_with("xyz"));
    assert!(wide(&face) >= before);
}

#[test]
fn a_step_by_words_goes_the_way_that_is_pressed_among_letters_read_from_the_right() {
    let text = "ab \u{5d0}\u{5d1}\u{5d2} \u{5d3}\u{5d4}\u{5d5} cd";
    let mut face = read(text, |_| {});

    face.say(
        Action::Select {
            selection: Selection::at(9),
            follows: true,
        },
        Instant::now(),
    );
    face.settle(Instant::now());

    let mut by_a_word = |key| {
        let before = caret(&mut face).0;

        face.typed(&KeyEvent::pressed(key, Modifiers::CONTROL), Instant::now());
        face.settle(Instant::now());
        caret(&mut face).0 - before
    };

    assert!(by_a_word(Key::Left) < 0.0);
    assert!(by_a_word(Key::Right) > 0.0);
}

#[test]
fn a_drag_chooses_from_the_letter_pressed_to_the_letter_reached() {
    let mut face = read("ab \u{5d0}\u{5d1}\u{5d2} cd", |_| {});

    let board = board(&mut face);
    let margins = face.extent.margins();

    let at = |column: f32| Pointed::Moved {
        x: f64::from(board.text.x + column * CELL) + f64::from(margins.left),
        y: f64::from(board.text.y + board.row / 2.0) + f64::from(margins.top),
    };
    let button = PointerButton::Left;
    let now = Instant::now();

    face.point(at(1.0), now);
    face.point(Pointed::Pressed { button, at: 0 }, now);
    face.point(at(5.2), now);
    face.point(Pointed::Released { button }, now);
    face.settle(now);

    assert_eq!(
        face.app.document.selection(),
        Selection { anchor: 1, head: 5 }
    );
    assert_eq!(caret(&mut face).0, 5.0 * CELL);
}

fn written(face: &mut Face<Reader>) -> (Written, Bounds) {
    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let editor = heard
        .window
        .found(&|node| node.role == Role::Editor)
        .unwrap();

    (editor.written.clone().unwrap(), editor.bounds)
}

fn rows_from(written: &Written, mut at: usize, rows: usize) -> Vec<String> {
    (0..rows)
        .map(|_| {
            let row = written.unit_around(at, Unit::Line);

            at = row.end;
            slice(&*written.pages, row)
        })
        .collect()
}

#[test]
fn a_screen_reader_is_told_the_text_by_the_rows_it_is_wrapped_into() {
    let long = "one two three four five six seven eight nine ten ".repeat(8);
    let text = format!("{long}\nshort\n");
    let mut face = read(&text, |_| {});

    let (written, _) = written(&mut face);
    let told = rows_from(&written, 0, written.seen.len());

    assert!(told.len() > 3, "{told:?}");
    assert!(
        told[0].len() < long.len() && told[0].ends_with(' '),
        "{told:?}"
    );
    assert_eq!(told.concat(), text);
    assert_eq!(
        told[told.len() - 2..],
        ["short\n".to_owned(), String::new()]
    );
}

#[test]
fn each_letter_seen_lies_where_it_is_drawn_and_a_place_on_the_screen_names_its_letter() {
    let mut face = read("ab \u{5d0}\u{5d1}\u{5d2}\nxy", |_| {});

    let board = board(&mut face);

    let (written, bounds) = written(&mut face);

    let column = |at: usize| {
        let found = written.extents_of(at..at + 1).unwrap();
        let from_the_text = (bounds.x + found.x) as f32 - board.text.x;

        (
            (from_the_text / CELL).round(),
            ((bounds.y + found.y) as f32 - board.text.y) / board.row,
        )
    };

    assert_eq!(column(0), (0.0, 0.0));
    assert_eq!(column(1), (1.0, 0.0));
    assert_eq!(
        column(3).0,
        5.0,
        "the first letter from the right is rightmost"
    );
    assert_eq!(column(7).0, 3.0);
    assert_eq!(column(10).1.round(), 1.0);

    let second = written.extents_of(11..12).unwrap();

    assert_eq!(
        written.place_at(second.x as f32 + 1.0, second.y as f32 + 1.0),
        Some(11)
    );
    assert_eq!(written.place_at(1e6, second.y as f32 + 1.0), Some(12));
    assert_eq!(written.place_at(0.0, 1e6), None);
}

#[test]
fn only_the_rows_in_sight_of_a_long_text_are_told_with_their_letters_and_the_others_on_asking() {
    let text = "row of the text\n".repeat(20_000);
    let mut face = read(&text, |_| {});

    let (written, _) = written(&mut face);

    assert!(
        (1..200).contains(&written.seen.len()),
        "{}",
        written.seen.len()
    );
    assert_eq!(
        slice(
            &*written.pages,
            written.unit_around(320_000 - 5, Unit::Line)
        ),
        "row of the text\n"
    );
    assert_eq!(written.extents_of(320_000 - 5..320_000 - 4), None);
    assert_eq!(written.pages.letters_before(320_000), 320_000);
}

#[test]
fn nothing_of_the_rows_is_noted_while_no_screen_reader_listens() {
    let mut face = read("one\ntwo", |_| {});

    face.settle(Instant::now());

    assert!(face.page.heard.is_none());
}
