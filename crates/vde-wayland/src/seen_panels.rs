use std::{
    fmt,
    io::{self, BufRead, Write},
    str::{FromStr, SplitN},
};

use vde_core::Rect;

use crate::seen_windows::{SeenWindow, Sight};

const NO_WINDOW: &str = "-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeenPiece {
    pub area: Rect,
    pub corner: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenPanel {
    pub screen: String,
    pub area: Rect,
    pub pieces: Vec<SeenPiece>,
    pub is_one: bool,
    pub is_exact: bool,
    pub program: String,
    pub window: Option<String>,
    pub identifier: String,
    pub windows_above: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeenDesk {
    pub sight: Sight,
    pub panels: Vec<SeenPanel>,
}

impl fmt::Display for SeenPanel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Rect { origin, size } = self.area;
        let without_spaces = |name: &str| name.replace([' ', '\n'], "");

        write!(
            formatter,
            "{} {} {} {} {} {} {} {} {} {}",
            origin.x,
            origin.y,
            size.width,
            size.height,
            self.windows_above,
            self.is_one,
            self.is_exact,
            without_spaces(&self.identifier),
            self.window
                .as_deref()
                .map_or_else(|| NO_WINDOW.to_owned(), without_spaces),
            self.pieces.len()
        )?;

        for SeenPiece { area, corner } in &self.pieces {
            let Rect { origin, size } = area;

            write!(
                formatter,
                " {} {} {} {} {corner}",
                origin.x, origin.y, size.width, size.height
            )?;
        }

        write!(
            formatter,
            " {}\t{}",
            self.screen.replace(char::is_control, " "),
            self.program.replace(char::is_control, " ")
        )
    }
}

impl FromStr for SeenPanel {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        const PARTS_BEFORE_THE_PIECES: usize = 10;
        const PARTS_OF_A_PIECE: usize = 5;

        let mut parts = text.splitn(PARTS_BEFORE_THE_PIECES + 1, ' ');

        let area = area_in(&mut parts)?;
        let windows_above = number_in(&mut parts)?;
        let is_one = parts.next() == Some("true");
        let is_exact = parts.next() == Some("true");
        let identifier = parts.next().ok_or(())?.to_owned();
        let window = parts.next().filter(|window| *window != NO_WINDOW);
        let count: usize = number_in(&mut parts)?;
        let rest = parts.next().ok_or(())?;

        let numbers = count.checked_mul(PARTS_OF_A_PIECE).ok_or(())?;
        let mut parts = rest.splitn(numbers.saturating_add(1), ' ');

        let pieces = (0..count)
            .map(|_| {
                Ok(SeenPiece {
                    area: area_in(&mut parts)?,
                    corner: number_in(&mut parts)?,
                })
            })
            .collect::<Result<_, ()>>()?;
        let (screen, program) = parts
            .next()
            .and_then(|said| said.split_once('\t'))
            .ok_or(())?;

        Ok(Self {
            screen: screen.to_owned(),
            area,
            pieces,
            is_one,
            is_exact,
            program: program.to_owned(),
            window: window.map(str::to_owned),
            identifier,
            windows_above,
        })
    }
}

impl SeenDesk {
    pub const SEES: &str = "--sees";
    pub const SHOWS: &str = "--shows";
    const PANEL: &str = "panel ";

    pub fn arguments(&self) -> impl Iterator<Item = String> {
        let windows = self
            .sight
            .windows
            .iter()
            .flat_map(|window| [Self::SEES.to_owned(), window.to_string()]);
        let panels = self
            .panels
            .iter()
            .flat_map(|panel| [Self::SHOWS.to_owned(), panel.to_string()]);

        windows.chain(panels)
    }

    pub fn told(&self, to: &mut impl Write) -> io::Result<()> {
        for panel in &self.panels {
            writeln!(to, "{}{panel}", Self::PANEL)?;
        }

        SeenWindow::told(&self.sight.windows, to)
    }

    pub fn heard(from: impl BufRead) -> Self {
        let mut desk = Self::default();

        let lines = from
            .lines()
            .map_while(io::Result::ok)
            .take_while(|line| !line.is_empty());

        for line in lines {
            match line.strip_prefix(Self::PANEL) {
                Some(panel) => desk.panels.extend(panel.parse()),
                None => desk.sight.windows.extend(line.parse()),
            }
        }

        desk
    }
}

fn number_in<T: FromStr>(parts: &mut SplitN<'_, char>) -> Result<T, ()> {
    parts.next().and_then(|part| part.parse().ok()).ok_or(())
}

fn area_in(parts: &mut SplitN<'_, char>) -> Result<Rect, ()> {
    Ok(Rect::new(
        number_in(parts)?,
        number_in(parts)?,
        number_in(parts)?,
        number_in(parts)?,
    ))
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;

    use super::{SeenDesk, SeenPanel, SeenPiece};
    use crate::seen_windows::{SeenWindow, Sight};

    fn panel(pieces: Vec<SeenPiece>, window: Option<&str>) -> SeenPanel {
        SeenPanel {
            screen: "A screen".to_owned(),
            area: Rect::new(-10, 20, 300, 200),
            pieces,
            is_one: true,
            is_exact: false,
            program: "org.example.Paint".to_owned(),
            window: window.map(str::to_owned),
            identifier: "panel-7".to_owned(),
            windows_above: 2,
        }
    }

    fn rounded(x: i32) -> SeenPiece {
        SeenPiece {
            area: Rect::new(x, 20, 30, 40),
            corner: 12,
        }
    }

    #[test]
    fn a_panel_that_is_seen_can_be_told_in_a_line_with_all_its_pieces() {
        for told in [
            panel(Vec::new(), None),
            panel(vec![rounded(1), rounded(50)], Some("vde-3-7")),
        ] {
            assert_eq!(told.to_string().parse(), Ok(told));
        }

        assert!("1 2 3".parse::<SeenPanel>().is_err());
        assert!(
            "1 2 3 4 0 true true a - 9 1 2 3 4 5 DP-1\t"
                .parse::<SeenPanel>()
                .is_err()
        );
    }

    #[test]
    fn who_knows_of_windows_alone_reads_them_beside_the_panels() {
        let window = SeenWindow {
            screen: "DP-1".to_owned(),
            area: Rect::new(1, 2, 3, 4),
            is_active: true,
            program: "one".to_owned(),
            identifier: "vde-3-7".to_owned(),
        };
        let desk = SeenDesk {
            sight: Sight {
                windows: vec![window.clone()],
                screen_in_use: None,
            },
            panels: vec![panel(vec![rounded(1)], None)],
        };
        let mut told = Vec::new();

        desk.told(&mut told).unwrap();
        told.extend_from_slice(b"1 2 3 4 true vde-3-7 DP-1\tlater\n");

        assert_eq!(SeenDesk::heard(told.as_slice()), desk);
        assert_eq!(SeenWindow::heard(told.as_slice()), [window]);
        assert_eq!(
            desk.arguments()
                .filter(|said| said.starts_with("--"))
                .collect::<Vec<_>>(),
            [SeenDesk::SEES, SeenDesk::SHOWS]
        );
    }
}
