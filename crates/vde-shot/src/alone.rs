use std::{
    collections::{HashMap, HashSet},
    ops::Deref,
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Point, Rect, scaled};
use vde_toolkit::wayland::{
    self, SeenDesk, SeenPanel, SeenWindow, ToCast, picture_of, picture_of_a_panel,
};

use crate::{marks::At, pointer::laid_over};

#[derive(Clone, Debug, PartialEq)]
pub struct Alone {
    pub at: Rect,
    bare: Picture,
    pointed: Option<Picture>,
}

pub struct Awaited(Receiver<(String, Pixels)>);

impl Alone {
    pub fn of(pixels: Pixels, origin: Point, pointer: Option<(&Pixels, Point)>) -> Self {
        let at = Rect {
            origin,
            size: pixels.size,
        };
        let pointed = pointer
            .filter(|(pointer, origin)| {
                at.meets(&Rect {
                    origin: *origin,
                    size: pointer.size,
                })
            })
            .map(|(pointer, tip)| {
                let within = Point {
                    x: tip.x - origin.x,
                    y: tip.y - origin.y,
                };

                laid_over(&pixels, pointer, within).into()
            });

        Self {
            at,
            bare: pixels.into(),
            pointed,
        }
    }

    #[must_use]
    pub fn moved_to(self, at: Rect) -> Self {
        Self { at, ..self }
    }

    pub fn seen(&self, has_the_pointer: bool) -> &Picture {
        self.pointed
            .as_ref()
            .filter(|_| has_the_pointer)
            .unwrap_or(&self.bare)
    }

    pub fn pixel_at(&self, at: At) -> (i32, i32) {
        let along = |at: f32, start: i32, length: i32, pixels: i32| {
            let share = (at - start as f32) / length.max(1) as f32;

            ((share * pixels as f32).floor() as i32).clamp(0, (pixels - 1).max(0))
        };
        let Rect { origin, size } = self.at;
        let pixels = self.bare.size;

        (
            along(at.x, origin.x, size.width, pixels.width),
            along(at.y, origin.y, size.height, pixels.height),
        )
    }

    pub fn is_seen_at(&self, at: At) -> bool {
        const LEAST: u8 = 128;

        let (x, y) = self.pixel_at(at);
        let row = self.bare.size.width as usize;

        let dot = (y as usize * row + x as usize) * Pixels::BYTES_OF_ONE;

        self.bare
            .bytes
            .get(dot..dot + Pixels::BYTES_OF_ONE)
            .is_some_and(|dot| dot[3] >= LEAST)
    }

    pub fn taken(&self, has_the_pointer: bool, marked: Option<(Rect, &Pixels)>) -> Pixels {
        let mut taken = self.seen(has_the_pointer).copied();

        if let Some((area, drawn)) = marked {
            let along = |at: i32, length: i32, pixels: i32| {
                (f64::from(at) * f64::from(pixels) / f64::from(length.max(1))).round() as i32
            };
            let across =
                |at: i32| along(at - self.at.origin.x, self.at.size.width, taken.size.width);
            let down = |at: i32| {
                along(
                    at - self.at.origin.y,
                    self.at.size.height,
                    taken.size.height,
                )
            };

            let (left, top) = (across(area.origin.x), down(area.origin.y));

            let to = Rect::new(
                left,
                top,
                across(area.right()) - left,
                down(area.bottom()) - top,
            );

            put_into(&mut taken, drawn, to);
        }

        taken
    }

    pub fn put_into(&self, desk: &mut Pixels, has_the_pointer: bool) {
        put_into(desk, self.seen(has_the_pointer), self.at);
    }
}

impl Awaited {
    pub fn taken(self) -> HashMap<String, Pixels> {
        const LONGEST: Duration = Duration::from_millis(500);

        let until = Instant::now() + LONGEST;

        std::iter::from_fn(|| {
            self.0
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .ok()
        })
        .collect()
    }
}

pub fn taken_of(desk: &SeenDesk) -> Awaited {
    let (says, said) = channel();
    let take = |identifier: &str, picture: fn(&str) -> wayland::Result<Option<Pixels>>| {
        let identifier = identifier.to_owned();
        let says = says.clone();

        thread::spawn(move || {
            let taken = picture(&identifier)
                .inspect_err(|error| eprintln!("vde-shot: a window is not seen alone: {error}"))
                .ok()
                .flatten();

            if let Some(pixels) = taken {
                let _ = says.send((identifier, pixels));
            }
        });
    };

    for window in not_covered(&desk.sight.windows) {
        take(&window.identifier, |window| {
            picture_of(&ToCast::Window(window.to_owned()))
        });
    }

    for panel in panels_to_be_taken(desk) {
        take(panel, picture_of_a_panel);
    }

    Awaited(said)
}

fn panels_to_be_taken(desk: &SeenDesk) -> HashSet<&str> {
    let seen_of = |panel: &SeenPanel| {
        panel
            .pieces
            .iter()
            .map(|piece| piece.area)
            .reduce(|one, other| one.joined_with(&other))
            .unwrap_or(panel.area)
    };
    let is_covered = |place: usize, panel: &SeenPanel| {
        let windows = desk.sight.windows[..panel.windows_above.min(desk.sight.windows.len())]
            .iter()
            .map(|window| (&window.screen, window.area));
        let panels = desk.panels[..place]
            .iter()
            .filter(|above| above.identifier != panel.identifier)
            .map(|above| (&above.screen, seen_of(above)));
        let seen = seen_of(panel);

        windows
            .chain(panels)
            .any(|(screen, area)| *screen == panel.screen && area.meets(&seen))
    };

    desk.panels
        .iter()
        .enumerate()
        .filter(|(place, panel)| {
            !panel.is_exact || panel.pieces.is_empty() || is_covered(*place, panel)
        })
        .map(|(_, panel)| panel.identifier.as_str())
        .collect()
}

fn not_covered(seen: &[SeenWindow]) -> impl Iterator<Item = &SeenWindow> {
    seen.iter()
        .enumerate()
        .filter(|(_, window)| !window.identifier.is_empty())
        .filter(|(place, window)| {
            let above: Vec<_> = seen[..*place]
                .iter()
                .filter(|other| other.screen == window.screen)
                .map(|other| other.area)
                .collect();

            !is_covered(window.area, &above)
        })
        .map(|(_, window)| window)
}

fn is_covered(area: Rect, above: &[Rect]) -> bool {
    let Some((first, rest)) = above.split_first() else {
        return area.is_empty();
    };
    let shared = area.shared_with(first).filter(|shared| !shared.is_empty());
    let Some(shared) = shared else {
        return is_covered(area, rest);
    };
    let Rect { origin, size } = area;

    [
        Rect::new(origin.x, origin.y, size.width, shared.origin.y - origin.y),
        Rect::new(
            origin.x,
            shared.bottom(),
            size.width,
            area.bottom() - shared.bottom(),
        ),
        Rect::new(
            origin.x,
            shared.origin.y,
            shared.origin.x - origin.x,
            shared.size.height,
        ),
        Rect::new(
            shared.right(),
            shared.origin.y,
            area.right() - shared.right(),
            shared.size.height,
        ),
    ]
    .into_iter()
    .filter(|left| !left.is_empty())
    .all(|left| is_covered(left, rest))
}

fn put_into<Held: Deref<Target = [u8]>>(onto: &mut Pixels, what: &Pixels<Held>, at: Rect) {
    let whole = Rect::new(0, 0, onto.size.width, onto.size.height);
    let Some(shared) = at.shared_with(&whole).filter(|shared| !shared.is_empty()) else {
        return;
    };
    let within = Rect {
        origin: Point {
            x: shared.origin.x - at.origin.x,
            y: shared.origin.y - at.origin.y,
        },
        ..shared
    };
    let part = if what.size == at.size {
        what.cut(within)
    } else {
        scaled(what, at.size).cut(within)
    };

    let row = shared.size.width as usize * Pixels::BYTES_OF_ONE;
    let whole_row = whole.size.width as usize * Pixels::BYTES_OF_ONE;
    let first =
        shared.origin.y as usize * whole_row + shared.origin.x as usize * Pixels::BYTES_OF_ONE;

    for (line, from) in part.bytes.chunks_exact(row).enumerate() {
        let start = first + line * whole_row;

        onto.bytes[start..start + row].copy_from_slice(from);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use vde_core::{Pixels, Point, Rect, Size};
    use vde_toolkit::wayland::{SeenDesk, SeenPanel, SeenPiece, SeenWindow, Sight};

    use super::{Alone, not_covered, panels_to_be_taken};
    use crate::marks::At;

    fn filled(width: i32, height: i32, dot: [u8; 4]) -> Pixels {
        Pixels {
            size: Size { width, height },
            bytes: dot.repeat((width * height) as usize),
        }
    }

    fn dot(pixels: &Pixels, x: i32, y: i32) -> &[u8] {
        &pixels.bytes[((y * pixels.size.width + x) * 4) as usize..][..4]
    }

    #[test]
    fn only_windows_of_which_a_part_is_seen_are_taken_alone() {
        let window = |identifier: &str, screen: &str, area: Rect| SeenWindow {
            screen: screen.to_owned(),
            area,
            is_active: false,
            program: String::new(),
            identifier: identifier.to_owned(),
        };
        let seen = [
            window("left", "DP-1", Rect::new(0, 0, 50, 100)),
            window("right", "DP-1", Rect::new(50, 0, 50, 90)),
            window("hidden", "DP-1", Rect::new(10, 10, 80, 80)),
            window("peeps", "DP-1", Rect::new(10, 10, 80, 81)),
            window("elsewhere", "DP-2", Rect::new(10, 10, 80, 80)),
            window("", "DP-3", Rect::new(0, 0, 9, 9)),
        ];

        let taken: Vec<_> = not_covered(&seen)
            .map(|window| window.identifier.as_str())
            .collect();

        assert_eq!(taken, ["left", "right", "peeps", "elsewhere"]);
    }

    #[test]
    fn a_panel_is_taken_alone_only_where_its_shape_is_unknown_or_something_lies_over_it() {
        let panel = |identifier: &str, area: Rect, is_told: bool, windows_above: usize| SeenPanel {
            screen: "DP-1".to_owned(),
            area,
            pieces: is_told
                .then_some(SeenPiece { area, corner: 12 })
                .into_iter()
                .collect(),
            is_one: false,
            is_exact: true,
            program: String::new(),
            window: None,
            identifier: identifier.to_owned(),
            windows_above,
        };
        let card = Rect::new(500, 0, 200, 50);

        let desk = SeenDesk {
            sight: Sight {
                windows: vec![SeenWindow {
                    screen: "DP-1".to_owned(),
                    area: Rect::new(0, 600, 100, 100),
                    is_active: true,
                    program: String::new(),
                    identifier: "window".to_owned(),
                }],
                screen_in_use: None,
            },
            panels: vec![
                panel("notices", card, true, 0),
                panel("notices", Rect::new(500, 60, 200, 50), true, 0),
                panel("below the notices", Rect::new(600, 0, 300, 300), true, 0),
                panel("untold", Rect::new(0, 0, 50, 50), false, 0),
                panel("free", Rect::new(200, 300, 50, 50), true, 0),
                panel(
                    "bar below the free one",
                    Rect::new(200, 356, 500, 48),
                    true,
                    0,
                ),
                panel("below the window", Rect::new(50, 650, 90, 90), true, 1),
            ],
        };

        assert_eq!(
            panels_to_be_taken(&desk),
            HashSet::from(["below the notices", "untold", "below the window"])
        );
    }

    #[test]
    fn the_pointer_is_on_the_window_it_was_over_and_only_where_it_is_wanted() {
        let pointer = filled(2, 2, [9, 9, 9, 255]);
        let window = |at: Point| {
            Alone::of(
                filled(10, 10, [1, 2, 3, 255]),
                Point { x: 20, y: 30 },
                Some((&pointer, at)),
            )
        };
        let over = window(Point { x: 24, y: 35 });
        let beside = window(Point { x: 50, y: 35 });

        assert_eq!(dot(&over.taken(true, None), 4, 5), [9, 9, 9, 255]);
        assert_eq!(dot(&over.taken(false, None), 4, 5), [1, 2, 3, 255]);
        assert_eq!(beside.taken(true, None), beside.taken(false, None));
    }

    #[test]
    fn what_was_drawn_lies_on_the_whole_window_even_where_it_reaches_past_the_screen() {
        let window = Alone::of(filled(10, 10, [1, 2, 3, 255]), Point { x: -4, y: 0 }, None);
        let drawn = filled(6, 10, [7, 7, 7, 255]);

        let taken = window.taken(false, Some((Rect::new(0, 0, 6, 10), &drawn)));

        assert_eq!(taken.size, window.at.size);
        assert_eq!(dot(&taken, 3, 5), [1, 2, 3, 255]);
        assert_eq!(dot(&taken, 4, 5), [7, 7, 7, 255]);
        assert_eq!(window.pixel_at(At::new(0.0, 3.0)), (4, 3));
    }

    #[test]
    fn a_window_laid_into_the_desk_replaces_what_lay_over_it() {
        let window = Alone::of(filled(4, 4, [1, 2, 3, 255]), Point { x: 8, y: 8 }, None);
        let mut desk = filled(10, 10, [5, 5, 5, 255]);

        window.put_into(&mut desk, false);

        assert_eq!(dot(&desk, 7, 9), [5, 5, 5, 255]);
        assert_eq!(dot(&desk, 9, 9), [1, 2, 3, 255]);
    }
}
