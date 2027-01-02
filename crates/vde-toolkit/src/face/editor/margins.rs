use std::{rc::Rc, sync::Arc, time::Instant};

use vde_config::Settings;
use vde_document::{Action, Document, Ending, Needle, Rope, Snapshot};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Measure, Rect, Shape};

use super::Face;
use crate::{
    app::App,
    desk::Desk,
    editor::{Between, Board, Hung, Margin, Noted, Notes, Noting, Tint},
    element::{Area, Element},
    page::Deed,
};

const CELL: f32 = 8.0;

struct Marked {
    document: Document,
    sought: Option<Needle>,
    margin: Rc<Margin<Message>>,
    pressed: Option<usize>,
    was_undone: bool,
}

#[derive(Clone)]
enum Message {
    Edit(Action),
    Noted(usize),
    Undo,
}

impl App for Marked {
    type Message = Message;

    fn title(&self) -> String {
        "Marked".to_owned()
    }

    fn view(&self) -> Element<Message> {
        let mut element = Element::editor("text", self.document.snapshot(), Message::Edit);

        if let Element::Editor(editor) = &mut element {
            editor.is_numbered = true;
            editor.takes_the_keys = self.margin.becomes.is_none();
            editor.marked = self.sought.clone();
            editor.margin = Rc::clone(&self.margin);
        }

        Element::stacked(vec![element])
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Edit(action) => self.document.apply(action),
            Message::Noted(line) => self.pressed = Some(line),
            Message::Undo => self.was_undone = true,
        }
    }
}

fn lines(count: usize) -> String {
    (0..count).map(|line| format!("line {line}\n")).collect()
}

fn snapshot(text: &str) -> Snapshot {
    Document::of(Rope::from(text), Ending::Lf).snapshot()
}

fn shown(text: &str, sought: Option<&str>, margin: Margin<Message>) -> Face<Marked> {
    let app = Marked {
        document: Document::of(Rope::from(text), Ending::Lf),
        sought: sought.and_then(|sought| Needle::of(sought, true)),
        margin: Rc::new(Margin {
            has_room_for_notes: true,
            noted: Some(Rc::new(Message::Noted)),
            ..margin
        }),
        pressed: None,
        was_undone: false,
    };
    let mut face = Face::new(
        app,
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, CELL, 17.0),
    );

    face.is_still = true;
    face.settle(Instant::now());
    face
}

fn board(face: &Face<Marked>) -> Board {
    face.page
        .targets
        .iter()
        .find_map(|target| match &target.deed {
            Deed::Edit { board, .. } => Some(board.clone()),
            _ => None,
        })
        .unwrap()
}

fn press(face: &mut Face<Marked>, (x, y): (f32, f32)) {
    let margins = face.extent.margins();
    let button = PointerButton::Left;
    let now = Instant::now();

    face.clicked = None;
    face.point(
        Pointed::Moved {
            x: f64::from(x) + f64::from(margins.left),
            y: f64::from(y) + f64::from(margins.top),
        },
        now,
    );
    face.point(Pointed::Pressed { button, at: 0 }, now);
    face.point(Pointed::Released { button }, now);
    face.settle(now);
}

fn middle_of_the_row(board: &Board, row: usize) -> f32 {
    board.text.y + (row as f32 + 0.5) * board.row
}

fn line_of_the_cursor(face: &Face<Marked>) -> usize {
    let document = &face.app.document;

    document.text().line_of(document.selection().head)
}

fn words(face: &Face<Marked>) -> Vec<(String, bool)> {
    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Specimen { words, .. } => Some(words),
            _ => None,
        })
        .flatten()
        .map(|word| (word.text.clone(), word.is_bold))
        .collect()
}

fn area_of(face: &Face<Marked>, key: &str) -> Option<Rect> {
    face.page
        .areas
        .iter()
        .find(|placed| placed.key == key)
        .map(|placed| placed.rect)
}

fn hanging_by(line: usize) -> Margin<Message> {
    let head = Area {
        least: 36.0,
        means: Some(Message::Undo),
        ..Area::of("undo", Element::text("Undo"))
    };
    let mut body = Element::editor("what was there", snapshot("before\nafter"), Message::Edit);

    if let Element::Editor(editor) = &mut body {
        editor.takes_the_keys = false;
        editor.margin = Rc::new(Margin {
            shows_at_most: Some(4),
            tints: [(0..1, Tint::Removed), (1..2, Tint::Added)].into(),
            ..Margin::default()
        });
    }

    Margin {
        hung: Some(Hung {
            line,
            wide: 300.0,
            head: Box::new(head.into()),
            body: Box::new(body),
        }),
        ..Margin::default()
    }
}

#[test]
fn a_mark_beside_a_line_is_pressed_and_the_numbers_and_the_text_stay_as_they_were() {
    let notes = Notes {
        all: [
            Noted {
                lines: 2..4,
                noting: Noting::Changed,
            },
            Noted {
                lines: 6..6,
                noting: Noting::Gone,
            },
        ]
        .into(),
        moved: None,
    };
    let mut face = shown(
        &lines(10),
        None,
        Margin {
            notes,
            ..Margin::default()
        },
    );

    let board = board(&face);
    let beside = board.area.x + board.gutter + 11.0;

    press(&mut face, (beside, middle_of_the_row(&board, 3)));

    assert_eq!(face.app.pressed.take(), Some(3));
    assert_eq!(line_of_the_cursor(&face), 0);

    press(&mut face, (beside, middle_of_the_row(&board, 6) - 6.0));

    assert_eq!(face.app.pressed.take(), Some(6));

    press(&mut face, (beside, middle_of_the_row(&board, 1)));

    assert_eq!(face.app.pressed, None);
    assert_eq!(line_of_the_cursor(&face), 1);

    press(
        &mut face,
        (board.area.x + 10.0, middle_of_the_row(&board, 3)),
    );

    assert_eq!(face.app.pressed, None);
    assert_eq!(face.app.document.snapshot().selected(), "line 3\n");
}

#[test]
fn lines_of_another_version_stand_between_and_what_follows_moves_down() {
    let between = Between {
        after: vec![(1, 0..2)],
        shown: snapshot("theirs\nas well"),
        colouring: None,
        named: "On disk".to_owned(),
    };
    let mut face = shown(
        &lines(200),
        None,
        Margin {
            between: Some(Arc::new(between)),
            ..Margin::default()
        },
    );

    let board = board(&face);
    let x = board.text.x + board.cell;

    assert!(words(&face).contains(&("theirs".to_owned(), false)));

    for (row, line) in [(1, 1), (2, 1), (3, 1), (4, 2), (6, 4)] {
        press(&mut face, (x, middle_of_the_row(&board, row)));

        assert_eq!(line_of_the_cursor(&face), line, "{row}");
    }

    let text = face.app.document.text().clone();
    let view = face.editors.get_mut("text").unwrap();

    view.scroll_down(&board, &text, 3.0 * board.row);

    assert_eq!(
        (view.top, view.below),
        (text.line_start(1), 2.0 * board.row)
    );

    view.scroll_down(&board, &text, board.row);

    assert_eq!((view.top, view.below), (text.line_start(2), 0.0));

    view.scroll_down(&board, &text, -4.0 * board.row);

    assert_eq!((view.top, view.below), (0, 0.0));
}

#[test]
fn what_a_word_is_replaced_with_is_shown_after_it_until_the_text_takes_the_keys() {
    let mut face = shown(
        "one two one\nthree",
        Some("one"),
        Margin {
            becomes: Some("seven".to_owned()),
            ..Margin::default()
        },
    );

    let coming = |face: &Face<Marked>| {
        words(face)
            .iter()
            .filter(|(word, is_bold)| word == "seven" && *is_bold)
            .count()
    };

    assert_eq!(coming(&face), 2);

    let board = board(&face);
    let rows = board.rows(face.app.document.text());
    let first = rows.of(0);

    assert_eq!(board.x_of(&rows, first, 5, false), 10.0 * board.cell);
    assert_eq!(board.place_in(&rows, first, 10.0 * board.cell).0, 5);
    assert_eq!(board.place_in(&rows, first, 6.0 * board.cell).0, 3);

    press(
        &mut face,
        (
            board.text.x + 10.0 * board.cell,
            middle_of_the_row(&board, 0),
        ),
    );

    assert_eq!(face.app.document.selection().head, 5);
    assert_eq!(coming(&face), 0);
}

#[test]
fn a_card_hangs_below_its_line_or_above_it_where_there_is_no_room() {
    let mut face = shown(&lines(200), None, hanging_by(2));

    let board = board(&face);
    let below = area_of(&face, "undo").unwrap();

    assert_eq!(below.y, board.text.y + 3.0 * board.row + 2.0);
    assert!(words(&face).contains(&("before".to_owned(), false)));

    press(&mut face, (below.x + 20.0, below.y + 10.0));

    assert!(face.app.was_undone);

    let last = board.rows_in_sight() - 1;
    let face = shown(&lines(200), None, hanging_by(last));
    let above = area_of(&face, "undo").unwrap();

    assert!(above.bottom() < board.text.y + last as f32 * board.row);
    assert!(above.y > board.area.y);

    let face = shown(&lines(200), None, hanging_by(150));

    assert_eq!(area_of(&face, "undo"), None);
}
