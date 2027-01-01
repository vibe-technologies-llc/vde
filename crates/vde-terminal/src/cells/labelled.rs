use vde_toolkit::{
    render::{CellGround, CellLetter, CellLine, CellRow, CellText},
    theme::{Wear, mixed},
};

use crate::labels::Label;

pub fn labelled(
    mut row: CellRow,
    line: u64,
    columns: u16,
    labels: &[Label],
    wear: &Wear,
) -> CellRow {
    for label in labels.iter().filter(|label| label.line == line) {
        let wide = label.text.len() as u16;
        let first = label.column.min(columns.saturating_sub(wide));

        let past = first + wide;

        row.letters
            .retain(|letter| letter.columns.end <= first || letter.columns.start >= past);
        row.lines = row
            .lines
            .into_iter()
            .flat_map(|line| {
                [
                    line.columns.start..line.columns.end.min(first),
                    line.columns.start.max(past)..line.columns.end,
                ]
                .map(|columns| CellLine {
                    columns,
                    ..line.clone()
                })
            })
            .filter(|line| !line.columns.is_empty())
            .collect();
        row.grounds.push(CellGround {
            columns: first..past,
            colour: wear.accent,
        });
        row.letters
            .extend(label.text.chars().zip(first..).enumerate().map(
                |(place, (letter, column))| CellLetter {
                    columns: column..column + 1,
                    text: CellText::Letter(letter),
                    colour: if place < label.typed {
                        mixed(wear.on_accent, wear.accent, 0.6)
                    } else {
                        wear.on_accent
                    },
                    behind: wear.accent,
                    is_bold: true,
                    is_slanted: false,
                    has_room_beside: false,
                },
            ));
    }

    row
}
