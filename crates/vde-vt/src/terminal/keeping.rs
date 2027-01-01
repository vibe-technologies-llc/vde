use std::{fmt::Write, ops::Range};

use super::Terminal;
use crate::{
    Row,
    cell::{Attributes, Cell, Colour, ColourKind, Span, Underline},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub lines: Range<u64>,
    era: u64,
}

impl Terminal {
    pub fn written(&self, most: u64, is_at_a_prompt: bool) -> Option<Written> {
        if self.is_alternate {
            return None;
        }

        let on_screen = self.first_line_on_screen();
        let rows = self.settings.size.rows.get();
        let is_used = |row: &u16| !self.grid().whole_row(*row).is_blank();

        let used = (0..rows).rev().find(is_used).map_or(0, |row| row + 1);
        let prompt = (0..used)
            .rev()
            .find(|row| self.grid().whole_row(*row).is_a_prompt())
            .filter(|_| is_at_a_prompt);

        let end = on_screen + u64::from(prompt.unwrap_or(used));
        let start = self.history.first_line().max(end.saturating_sub(most));

        Some(Written {
            lines: start..end,
            era: self.lines_era,
        })
    }

    pub fn written_with_its_colours(&self, written: &Written, lines: Range<u64>) -> Option<String> {
        if self.is_alternate || self.lines_era != written.era {
            return None;
        }

        let on_screen = self.first_line_on_screen();
        let columns = usize::from(self.settings.size.columns.get());
        let mut unpacked = Row::default();
        let mut text = String::new();

        for line in lines {
            let row = if line < on_screen {
                let Some(packed) = self.history.row(line) else {
                    continue;
                };

                packed.unpack_into(&mut unpacked, columns);
                &unpacked
            } else {
                match u16::try_from(line - on_screen) {
                    Ok(row) if row < self.settings.size.rows.get() => self.grid().whole_row(row),
                    _ => continue,
                }
            };

            write_row(row, &mut text);

            if !row.goes_on() {
                text.push_str("\r\n");
            }
        }

        Some(text)
    }
}

fn write_row(row: &Row, into: &mut String) {
    let cells = if row.goes_on() {
        row.cells()
    } else {
        row.written()
    };
    let mut worn = Cell::BLANK;

    for (column, cell) in (0_u16..).zip(cells) {
        if matches!(cell.span, Span::SecondHalf | Span::LeftForTheNextRow) {
            continue;
        }

        if !worn.wears_the_same_as(cell) {
            worn = *cell;
            write_style(cell, into);
        }

        if cell.attributes.has(Attributes::HIDDEN) {
            into.push(' ');
            continue;
        }

        into.push(cell.letter);

        if let Some(more) = row.more(column) {
            into.push_str(&more.joined);
        }
    }

    if !worn.wears_the_same_as(&Cell::BLANK) {
        into.push_str("\x1b[0m");
    }
}

fn write_style(cell: &Cell, into: &mut String) {
    const WORN: [(Attributes, &str); 6] = [
        (Attributes::BOLD, ";1"),
        (Attributes::DIM, ";2"),
        (Attributes::ITALIC, ";3"),
        (Attributes::INVERSE, ";7"),
        (Attributes::STRUCK, ";9"),
        (Attributes::OVERLINED, ";53"),
    ];

    into.push_str("\x1b[0");

    for (attribute, code) in WORN {
        if cell.attributes.has(attribute) {
            into.push_str(code);
        }
    }

    into.push_str(match cell.attributes.underline() {
        Underline::None => "",
        Underline::Single => ";4",
        Underline::Double => ";4:2",
        Underline::Curly => ";4:3",
        Underline::Dotted => ";4:4",
        Underline::Dashed => ";4:5",
    });
    write_colour(38, cell.foreground, into);
    write_colour(48, cell.background, into);
    into.push('m');
}

fn write_colour(of: u8, colour: Colour, into: &mut String) {
    let written = match colour.kind() {
        ColourKind::Default => Ok(()),
        ColourKind::Indexed(index) => write!(into, ";{of};5;{index}"),
        ColourKind::Direct(rgb) => write!(into, ";{of};2;{};{};{}", rgb.red, rgb.green, rgb.blue),
    };

    debug_assert!(written.is_ok());
}

#[cfg(test)]
mod tests {
    use std::num::{NonZeroU16, NonZeroU32};

    use crate::{CellSize, Colours, CursorShape, GridSize, Settings, Terminal};

    fn terminal(columns: u16, rows: u16) -> Terminal {
        Terminal::new(
            Settings {
                size: GridSize {
                    columns: NonZeroU16::new(columns).unwrap(),
                    rows: NonZeroU16::new(rows).unwrap(),
                },
                cell: CellSize {
                    width: NonZeroU32::new(10).unwrap(),
                    height: NonZeroU32::new(20).unwrap(),
                },
                scrollback_lines: 100,
                cursor: CursorShape::Block,
                cursor_blinks: false,
            },
            Colours::default(),
        )
    }

    fn feed(terminal: &mut Terminal, text: &str) {
        let mut rest = text.as_bytes();

        while !rest.is_empty() {
            let read = terminal.read(rest);

            rest = &rest[read.length..];
        }
    }

    fn kept(terminal: &Terminal, most: u64, is_at_a_prompt: bool) -> String {
        let written = terminal.written(most, is_at_a_prompt).unwrap();

        terminal
            .written_with_its_colours(&written, written.lines.clone())
            .unwrap()
    }

    #[test]
    fn what_was_written_looks_the_same_in_another_terminal() {
        let mut first = terminal(12, 3);

        feed(
            &mut first,
            "\x1b[1;31mred\x1b[0m and \x1b[48;2;1;2;3mdeep\x1b[0m\r\n漢字 a line that goes on\r\nthree\r\nfour",
        );

        let mut second = terminal(12, 3);

        feed(&mut second, &kept(&first, 100, false));

        assert_eq!(kept(&first, 100, false), kept(&second, 100, false));
        assert!(
            kept(&second, 100, false).contains("\x1b[0;1;38;5;1mred\x1b[0m"),
            "{:?}",
            kept(&second, 100, false)
        );
        assert!(kept(&second, 100, false).contains("a line that goes on"));
        assert_eq!(kept(&first, 1, false), "four\r\n");
    }

    #[test]
    fn hidden_letters_and_the_prompt_that_waits_are_left_out() {
        let mut terminal = terminal(20, 5);

        feed(&mut terminal, "a \x1b[8mword\x1b[0m.\r\n\x1b]133;A\x07$ ls");

        assert!(!kept(&terminal, 100, true).contains("word"));
        assert!(!kept(&terminal, 100, true).contains("ls"));
        assert!(kept(&terminal, 100, false).contains("$ ls"));
    }

    #[test]
    fn a_program_that_fills_the_screen_is_not_kept() {
        let mut terminal = terminal(20, 5);

        feed(&mut terminal, "one\r\n");

        let written = terminal.written(100, false).unwrap();

        feed(&mut terminal, "\x1b[?1049h");

        assert_eq!(terminal.written(100, false), None);
        assert_eq!(
            terminal.written_with_its_colours(&written, written.lines.clone()),
            None
        );
    }
}
