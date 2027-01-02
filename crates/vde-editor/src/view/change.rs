use std::{ops::Range, rc::Rc, sync::Arc};

use vde_toolkit::{
    Area, Element, HungByALine, LineTint, Margin, Room, Text, Tone,
    document::{Document, Ending, Rope},
    page_head::Quiet,
    widgets::{Icon, Size},
};

use crate::{
    app::{Editor, Message, Sheet},
    marks::bytes_of,
    words,
};

const MOST_LINES: usize = 400;

pub(super) fn hung(editor: &Editor, sheet: &Sheet) -> Option<HungByALine<Message>> {
    const WIDE: f32 = 520.0;

    let (_, line) = editor
        .change_at
        .filter(|(tab, _)| *tab == editor.focused())?;
    let now = sheet.document.text();

    let (change, former) = sheet.watched.change_at(line, now)?;

    let (was, is) = (lines_in(former, &change.was), lines_in(now, &change.is));
    let count = |text: &str| text.split_inclusive('\n').count();

    let (gone, come) = (count(&was), count(&is));
    let whole = format!("{was}{is}");
    let text = Rope::from(whole.trim_end_matches(['\n', '\r'])).with_tab_stop(now.tab_stop());

    let tints: Arc<[(Range<usize>, LineTint)]> = [
        (0..gone, LineTint::Removed),
        (gone..gone + come, LineTint::Added),
    ]
    .into_iter()
    .filter(|(lines, _)| !lines.is_empty())
    .collect();

    Some(HungByALine {
        line: line.min(now.lines() - 1),
        wide: WIDE,
        head: Box::new(head()),
        body: Box::new(body(editor, sheet, text, tints)),
    })
}

fn lines_in(text: &Rope, lines: &Range<usize>) -> String {
    let shown = lines.start..lines.end.min(lines.start + MOST_LINES);
    let mut held = text.slice(bytes_of(text, &shown));

    if !held.is_empty() && !held.ends_with('\n') {
        held.push('\n');
    }

    held
}

fn head() -> Element<Message> {
    const TALL: f32 = 36.0;

    let name = Element::Text(Text {
        text: words::since_last_saved().to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: true,
    });
    let undo = Quiet::of(
        "undo the change",
        Icon::Undo,
        words::undo_this_change(),
        Some(Message::UndoTheChange),
    );

    Area {
        least: TALL,
        ..Area::of(
            "head of the change",
            Element::with_room(
                Room {
                    before: 14.0,
                    after: 6.0,
                    ..Room::default()
                },
                Element::apart(8, vec![name, Element::Spread, undo.element()]),
            ),
        )
    }
    .into()
}

fn body(
    editor: &Editor,
    sheet: &Sheet,
    text: Rope,
    tints: Arc<[(Range<usize>, LineTint)]>,
) -> Element<Message> {
    const MOST_ROWS: usize = 12;

    let document = Document::of(text, Ending::Lf);
    let mut shown = Element::editor("since last saved", document.snapshot(), |_| {
        Message::Coloured
    });

    if let Element::Editor(shown) = &mut shown {
        shown.wraps = editor.choice.wraps;
        shown.share = editor.choice.zoomed() as f32 / 100.0;
        shown.colouring = sheet.colouring.clone();
        shown.takes_the_keys = false;
        shown.margin = Rc::new(Margin {
            shows_at_most: Some(MOST_ROWS),
            tints,
            ..Margin::default()
        });
    }

    shown
}
