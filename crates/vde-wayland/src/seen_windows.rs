use std::{
    fmt,
    io::{self, BufRead, Write},
    str::FromStr,
};

use vde_core::Rect;
use vde_protocol::client::{
    vde_lookout_v1::VdeLookoutV1,
    vde_shell_v1::VdeShellV1,
    vde_windows_seen_v1::{self, VdeWindowsSeenV1},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::Offers,
    lookout::Looking,
    seen_panels::{SeenDesk, SeenPanel, SeenPiece},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenWindow {
    pub screen: String,
    pub area: Rect,
    pub is_active: bool,
    pub program: String,
    pub identifier: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sight {
    pub windows: Vec<SeenWindow>,
    pub screen_in_use: Option<String>,
}

#[derive(Debug, Default)]
struct Told {
    desk: SeenDesk,
    is_all: bool,
}

impl fmt::Display for SeenWindow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Rect { origin, size } = self.area;

        write!(
            formatter,
            "{} {} {} {} {} {} {}\t{}",
            origin.x,
            origin.y,
            size.width,
            size.height,
            self.is_active,
            self.identifier.replace([' ', '\n'], ""),
            self.screen.replace(char::is_control, " "),
            self.program.replace(char::is_control, " ")
        )
    }
}

impl FromStr for SeenWindow {
    type Err = ();

    fn from_str(text: &str) -> std::result::Result<Self, ()> {
        let mut parts = text.splitn(7, ' ');

        let mut length = || parts.next()?.parse::<i32>().ok();

        let area = [length(), length(), length(), length()];
        let [Some(x), Some(y), Some(width), Some(height)] = area else {
            return Err(());
        };

        let is_active = parts.next() == Some("true");
        let identifier = parts.next().ok_or(())?;
        let (screen, program) = parts
            .next()
            .and_then(|said| said.split_once('\t'))
            .ok_or(())?;

        Ok(Self {
            area: Rect::new(x, y, width, height),
            is_active,
            screen: screen.to_owned(),
            program: program.to_owned(),
            identifier: identifier.to_owned(),
        })
    }
}

impl SeenWindow {
    pub const ARE_ASKED_FOR: &str = "windows";
    pub const CAN_BE_ASKED_FOR: &str = "--asks-for-windows";

    pub fn told(all: &[Self], to: &mut impl Write) -> io::Result<()> {
        for window in all {
            writeln!(to, "{window}")?;
        }

        writeln!(to)?;
        to.flush()
    }

    pub fn heard(from: impl BufRead) -> Vec<Self> {
        from.lines()
            .map_while(io::Result::ok)
            .take_while(|line| !line.is_empty())
            .filter_map(|line| line.parse().ok())
            .collect()
    }
}

pub fn windows_seen() -> Result<Vec<SeenWindow>> {
    what_is_seen().map(|sight| sight.windows)
}

pub fn what_is_seen() -> Result<Sight> {
    told_over(Looking::out()?).map(|desk| desk.sight)
}

pub fn what_is_seen_with_panels() -> Result<SeenDesk> {
    told_over(Looking::out_for_panels()?)
}

fn told_over(looking: Looking<Told>) -> Result<SeenDesk> {
    let Looking {
        mut queue, lookout, ..
    } = looking;
    let mut told = Told::default();

    let seen = lookout.get_windows_seen(&queue.handle());

    while !told.is_all {
        queue
            .hear(&mut told)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;
    }

    seen.destroy();
    lookout.destroy();
    Ok(told.desk)
}

impl Dispatch<WlRegistry, Offers> for Told {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Told: VdeShellV1);
delegate_noop!(Told: VdeLookoutV1);

impl Dispatch<VdeWindowsSeenV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &VdeWindowsSeenV1,
        event: vde_windows_seen_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_windows_seen_v1::Event::Window {
                screen,
                x,
                y,
                width,
                height,
                is_active,
                program,
                identifier,
            } => told.desk.sight.windows.push(SeenWindow {
                screen,
                area: Rect::new(x, y, width, height),
                is_active: is_active != 0,
                program,
                identifier,
            }),

            vde_windows_seen_v1::Event::InUse { screen } => {
                told.desk.sight.screen_in_use = Some(screen);
            }

            vde_windows_seen_v1::Event::Panel {
                screen,
                x,
                y,
                width,
                height,
                is_one,
                is_exact,
                program,
                window,
                identifier,
            } => {
                let panel = SeenPanel {
                    screen,
                    area: Rect::new(x, y, width, height),
                    pieces: Vec::new(),
                    is_one: is_one != 0,
                    is_exact: is_exact != 0,
                    program,
                    window: Some(window).filter(|window| !window.is_empty()),
                    identifier,
                    windows_above: told.desk.sight.windows.len(),
                };

                told.desk.panels.push(panel);
            }

            vde_windows_seen_v1::Event::Piece {
                x,
                y,
                width,
                height,
                corner,
            } => {
                if let Some(panel) = told.desk.panels.last_mut() {
                    panel.pieces.push(SeenPiece {
                        area: Rect::new(x, y, width, height),
                        corner,
                    });
                }
            }

            vde_windows_seen_v1::Event::Done => told.is_all = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;

    use super::SeenWindow;

    #[test]
    fn a_window_that_is_seen_can_be_told_in_a_line() {
        let window = SeenWindow {
            screen: "A screen".to_owned(),
            area: Rect::new(-10, 20, 300, 200),
            is_active: true,
            program: "org.example.Paint".to_owned(),
            identifier: "vde-3-7".to_owned(),
        };

        assert_eq!(window.to_string().parse(), Ok(window));
        assert!("1 2 3".parse::<SeenWindow>().is_err());
    }

    #[test]
    fn windows_that_are_seen_are_told_to_another_program_whatever_they_are_named() {
        let window = |program: &str| SeenWindow {
            screen: "DP-1".to_owned(),
            area: Rect::new(1, 2, 3, 4),
            is_active: false,
            program: program.to_owned(),
            identifier: String::new(),
        };
        let mut told = Vec::new();

        SeenWindow::told(&[window("one"), window("two\n\nlines\0")], &mut told).unwrap();
        told.extend_from_slice(b"1 2 3 4 true vde-3-7 DP-1\tlater\n");

        assert_eq!(
            SeenWindow::heard(told.as_slice()),
            [window("one"), window("two  lines ")]
        );
    }
}
