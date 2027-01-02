use std::collections::HashMap;

use vde_core::Rect;
use vde_toolkit::wayland::{OpenWindow, SeenWindow, open_windows_now, windows_seen};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub program: String,
    area: Rect,
    is_hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden(HashMap<String, Vec<Window>>);

impl Hidden {
    pub fn now() -> Self {
        let open = open_windows_now().unwrap_or_default();

        if !open.iter().any(|window| window.is_kept_from_captures) {
            return Self::default();
        }

        Self::among(&said_of(&open), windows_seen().unwrap_or_default())
    }

    fn among(open: &[(String, String, bool)], seen: Vec<SeenWindow>) -> Self {
        let mut all = HashMap::<String, Vec<Window>>::new();

        for window in seen {
            let known = open
                .iter()
                .find(|(identifier, ..)| *identifier == window.identifier);
            let is_hidden = known.map_or_else(
                || {
                    open.iter()
                        .any(|(_, program, is_hidden)| *is_hidden && *program == window.program)
                },
                |(.., is_hidden)| *is_hidden,
            );

            all.entry(window.screen).or_default().push(Window {
                program: window.program,
                area: window.area,
                is_hidden,
            });
        }

        Self(all)
    }

    pub fn programs(&self) -> Vec<String> {
        let mut programs: Vec<String> = self
            .0
            .values()
            .flatten()
            .filter(|window| window.is_hidden)
            .map(|window| window.program.clone())
            .collect();

        programs.sort_unstable();
        programs.dedup();
        programs
    }

    pub fn at(&self, screen: &str, pixel: (i32, i32), colour: [u8; 3]) -> Option<&str> {
        const WHAT_IS_DRAWN_INSTEAD: [u8; 3] = [0; 3];

        if colour != WHAT_IS_DRAWN_INSTEAD {
            return None;
        }

        let (x, y) = pixel;

        self.0
            .get(screen)?
            .iter()
            .find(|Window { area, .. }| {
                (area.origin.x..area.right()).contains(&x)
                    && (area.origin.y..area.bottom()).contains(&y)
            })
            .filter(|window| window.is_hidden)
            .map(|window| window.program.as_str())
    }

    #[cfg(test)]
    pub fn one(screen: &str, program: &str, area: Rect) -> Self {
        Self(HashMap::from([(
            screen.to_owned(),
            vec![Window {
                program: program.to_owned(),
                area,
                is_hidden: true,
            }],
        )]))
    }
}

fn said_of(open: &[OpenWindow]) -> Vec<(String, String, bool)> {
    open.iter()
        .map(|window| {
            (
                window.identifier.clone(),
                window.app_id.clone(),
                window.is_kept_from_captures,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;
    use vde_toolkit::wayland::SeenWindow;

    use super::Hidden;

    const BLACK: [u8; 3] = [0; 3];

    fn seen(identifier: &str, program: &str, area: Rect) -> SeenWindow {
        SeenWindow {
            screen: "DP-1".to_owned(),
            area,
            is_active: false,
            program: program.to_owned(),
            identifier: identifier.to_owned(),
        }
    }

    fn here() -> Hidden {
        let open = [
            ("notes", "org.example.Notes", false),
            ("bank", "org.example.Bank", true),
        ]
        .map(|(identifier, program, is_hidden)| {
            (identifier.to_owned(), program.to_owned(), is_hidden)
        });

        Hidden::among(
            &open,
            vec![
                seen("notes", "org.example.Notes", Rect::new(0, 0, 50, 50)),
                seen("dialog", "org.example.Bank", Rect::new(60, 0, 20, 20)),
                seen("bank", "org.example.Bank", Rect::new(20, 20, 100, 100)),
            ],
        )
    }

    #[test]
    fn the_uppermost_window_says_whether_what_is_black_is_hidden() {
        let here = here();
        let at = |x, y| here.at("DP-1", (x, y), BLACK);

        assert_eq!(at(70, 70), Some("org.example.Bank"));
        assert_eq!(at(30, 30), None, "another window lies over it");
        assert_eq!(at(65, 5), Some("org.example.Bank"), "a dialog of it");
        assert_eq!(at(130, 130), None);
        assert_eq!(here.at("DP-2", (70, 70), BLACK), None);
    }

    #[test]
    fn what_lies_over_a_hidden_window_and_is_no_window_has_its_colour() {
        assert_eq!(here().at("DP-1", (70, 70), [12, 12, 12]), None);
        assert_eq!(here().programs(), ["org.example.Bank"]);
    }
}
