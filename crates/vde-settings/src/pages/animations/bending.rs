use std::rc::Rc;

use vde_config::{Bend, Easing, Settings};
use vde_toolkit::{
    Drawn, Element, Pad, Room, Stroke, in_a_card,
    sheet::field,
    widgets::{Rect, Sketch, mixed},
};

use crate::{
    Message,
    sheet::{Change, Row},
    words,
};

const BESIDE: f32 = 0.05;
const ABOVE: f32 = 0.08;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Handle {
    #[default]
    First,
    Second,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Drag(Stroke),
    Write(String),
}

#[derive(Clone, Debug, Default)]
pub struct Bending {
    handle: Handle,
    typed: Option<String>,
}

impl Handle {
    const fn of(self, bend: &Bend) -> (f64, f64) {
        match self {
            Self::First => bend.first,
            Self::Second => bend.second,
        }
    }

    const fn nearest_to((across, up): (f64, f64), bend: &Bend) -> Self {
        const fn away((across, up): (f64, f64), (handle, high): (f64, f64)) -> f64 {
            (across - handle) * (across - handle) + (up - high) * (up - high)
        }

        if away((across, up), bend.second) < away((across, up), bend.first) {
            Self::Second
        } else {
            Self::First
        }
    }
}

impl Bending {
    pub fn take(&mut self, asked: Asked, now: &Bend) -> Option<Change> {
        let bend = match asked {
            Asked::Drag(Stroke::Begins { across, down }) => {
                let at = place_at(across, down);

                self.handle = Handle::nearest_to(at, now);
                self.typed = None;
                self.carried(at, now)
            }

            Asked::Drag(Stroke::Goes { across, down }) => self.carried(place_at(across, down), now),

            Asked::Drag(Stroke::Over { .. } | Stroke::Ends) => return None,

            Asked::Write(text) => {
                let bend = Bend::read(&text);

                self.typed = Some(text);
                bend?
            }
        };

        (bend != *now)
            .then(|| Change::to(|settings: &mut Settings| &mut settings.motion.curve, bend))
    }

    fn carried(&self, to: (f64, f64), now: &Bend) -> Bend {
        let hundredth = |length: f64| (length * 100.0).round() / 100.0;
        let to = (hundredth(to.0), hundredth(to.1));

        match self.handle {
            Handle::First => Bend { first: to, ..*now },
            Handle::Second => Bend { second: to, ..*now },
        }
        .within_bounds()
    }

    pub fn rows(&self, bend: Bend) -> Vec<Row> {
        vec![self.graph(bend), self.numbers(&bend)]
    }

    fn graph(&self, bend: Bend) -> Row {
        const TALL: f32 = 216.0;
        const RADIUS: f32 = 8.0;
        const TRACK: f32 = 22.0;
        const ABOVE_THE_GRAPH: f32 = 12.0;

        let (across, up) = self.handle.of(&bend);
        let handle = self.handle;

        let pad = Element::Pad(Pad {
            name: words::curve_of_ones_own().to_owned(),
            told: bend.to_string(),
            at: share_of((across, up)),
            is_a_line: false,
            tall: TALL,
            radius: RADIUS,
            draw: Rc::new(move |within, on| draw_the_graph(&bend, handle, within, on)),
            said: Rc::new(|stroke| Message::Bends(Asked::Drag(stroke))),
        });
        let track = Element::Drawn(Drawn {
            wide: None,
            tall: TRACK,
            draw: Rc::new(move |within, on| draw_the_steps(&bend, within, on)),
        });

        Row::of(
            words::curve_of_ones_own(),
            words::curve_of_ones_own_about(),
            Element::with_room(
                Room {
                    above: ABOVE_THE_GRAPH,
                    ..Room::default()
                },
                Element::column(vec![pad, track]),
            ),
        )
    }

    fn numbers(&self, bend: &Bend) -> Row {
        const WIDE: f32 = 190.0;
        const BETWEEN: u16 = 12;

        let written = self.typed.clone().unwrap_or_else(|| bend.to_string());
        let typed = field(
            "numbers of the curve",
            &written,
            &Bend::default().to_string(),
            |text| Message::Bends(Asked::Write(text)),
        );

        Row::of(
            words::curve_numbers(),
            words::curve_numbers_about(),
            Element::apart(
                BETWEEN,
                vec![
                    in_a_card::words(words::curve_numbers(), words::curve_numbers_about()),
                    Element::at_most(WIDE, Element::Typing(typed)),
                ],
            ),
        )
    }
}

fn share_of((across, up): (f64, f64)) -> (f32, f32) {
    let tall = Bend::HIGHEST - Bend::LOWEST;
    let along = |share: f64, beside: f32| beside + share as f32 * (1.0 - 2.0 * beside);

    (
        along(across, BESIDE),
        along((Bend::HIGHEST - up) / tall, ABOVE),
    )
}

fn place_at(across: f32, down: f32) -> (f64, f64) {
    let tall = Bend::HIGHEST - Bend::LOWEST;
    let along = |share: f32, beside: f32| f64::from((share - beside) / (1.0 - 2.0 * beside));

    (
        along(across, BESIDE),
        Bend::HIGHEST - along(down, ABOVE) * tall,
    )
}

fn draw_the_graph(bend: &Bend, held: Handle, within: Rect, on: &mut Sketch<'_>) {
    const RADIUS: f32 = 8.0;
    const THICK: f32 = 2.0;
    const HANDLE: f32 = 13.0;
    const END: f32 = 7.0;
    const DOT: f32 = 2.0;
    const BETWEEN_DOTS: f32 = 6.0;

    let wear = *on.wear;
    let thin = on.thin();
    let radius = on.of(RADIUS);
    let point = |at: (f64, f64)| {
        let (across, down) = share_of(at);

        (
            within.x + within.width * across,
            within.y + within.height * down,
        )
    };
    let (begins, ends) = (point((0.0, 0.0)), point((1.0, 1.0)));

    on.fill(within, wear.ground, radius);
    on.border(within, wear.line, radius, thin);

    for level in [begins.1, ends.1] {
        on.fill(
            Rect::new(begins.0, level.round(), ends.0 - begins.0, thin),
            wear.line,
            0.0,
        );
    }

    let round = |on: &mut Sketch<'_>, (x, y): (f32, f32), side: f32, ink| {
        let at = Rect::new(x - side / 2.0, y - side / 2.0, side, side);

        on.fill(at, ink, side / 2.0);
        at
    };
    let faint = mixed(wear.ground, wear.accent, 0.5);

    for (from, to) in [(begins, point(bend.first)), (ends, point(bend.second))] {
        let (wide, tall) = (to.0 - from.0, to.1 - from.1);

        let dots = (wide.hypot(tall) / on.of(BETWEEN_DOTS)) as usize;
        let side = on.of(DOT);

        for dot in 1..dots {
            let share = dot as f32 / dots as f32;

            round(
                on,
                (from.0 + wide * share, from.1 + tall * share),
                side,
                faint,
            );
        }
    }

    let graph = Rect {
        x: begins.0,
        width: ends.0 - begins.0,
        ..within
    };
    let thick = on.of(THICK);

    on.curve(graph, thick, wear.accent, 0.0, |column| {
        let gone = f64::from(column / graph.width).clamp(0.0, 1.0);

        Some(point((gone, bend.of(gone))).1)
    });

    for end in [begins, ends] {
        let side = on.of(END);

        round(on, end, side, wear.accent);
    }

    for handle in [Handle::First, Handle::Second] {
        let side = on.of(HANDLE);
        let inner = if handle == held {
            wear.accent
        } else {
            wear.ground
        };

        let at = round(on, point(handle.of(bend)), side, inner);

        on.border(at, wear.accent, side / 2.0, on.of(2.0));
    }
}

fn draw_the_steps(bend: &Bend, within: Rect, on: &mut Sketch<'_>) {
    const STEPS: u32 = 16;
    const SIDE: f32 = 8.0;
    const FAINTEST: f32 = 0.25;

    let (wear, side) = (*on.wear, on.of(SIDE));
    let from = within.x + within.width * BESIDE;
    let wide = within.width * (1.0 - 2.0 * BESIDE);

    for step in 0..=STEPS {
        let gone = f64::from(step) / f64::from(STEPS);
        let seen_by = FAINTEST + (1.0 - FAINTEST) * gone as f32;

        let at = Rect::new(
            from + wide * bend.of(gone) as f32 - side / 2.0,
            within.y + (within.height - side) / 2.0,
            side,
            side,
        );

        on.faded(at, wear.accent, seen_by, side / 2.0);
    }
}

pub fn is_used(settings: &Settings) -> bool {
    let motion = &settings.motion;

    [
        motion.windows_curve,
        motion.sizes_curve,
        motion.desktops_curve,
        motion.menus_curve,
        motion.notices_curve,
    ]
    .contains(&Easing::Custom)
}

#[cfg(test)]
mod tests {
    use vde_config::{Bend, Settings};
    use vde_toolkit::Stroke;

    use super::{Asked, Bending, place_at, share_of};

    fn after(bending: &mut Bending, settings: &mut Settings, asked: Asked) -> Bend {
        if let Some(change) = bending.take(asked, &settings.motion.curve) {
            change.make(settings);
        }

        settings.motion.curve
    }

    fn at(place: (f64, f64)) -> (f32, f32) {
        share_of(place)
    }

    #[test]
    fn a_place_on_the_graph_is_found_again() {
        for place in [(0.0, 0.0), (1.0, 1.0), (0.3, -0.5), (0.7, 1.5)] {
            let (across, down) = share_of(place);

            let found = place_at(across, down);

            assert!((found.0 - place.0).abs() < 1e-5 && (found.1 - place.1).abs() < 1e-5);
        }
    }

    #[test]
    fn the_handle_nearest_to_the_press_is_carried_until_it_is_let_go() {
        let mut bending = Bending::default();
        let mut settings = Settings::default();

        let (across, down) = at((0.3, 0.9));

        let begun = after(
            &mut bending,
            &mut settings,
            Asked::Drag(Stroke::Begins { across, down }),
        );

        assert_eq!(begun.first, Bend::default().first);
        assert_eq!(begun.second, (0.3, 0.9));

        let (across, down) = at((0.1, 0.1));

        let gone = after(
            &mut bending,
            &mut settings,
            Asked::Drag(Stroke::Goes { across, down }),
        );

        assert_eq!(gone.first, Bend::default().first);
        assert_eq!(gone.second, (0.1, 0.1));
    }

    #[test]
    fn a_handle_never_leaves_the_graph() {
        let mut bending = Bending::default();
        let mut settings = Settings::default();

        after(
            &mut bending,
            &mut settings,
            Asked::Drag(Stroke::Begins {
                across: 1.0,
                down: 0.0,
            }),
        );

        let bend = after(
            &mut bending,
            &mut settings,
            Asked::Drag(Stroke::Goes {
                across: 7.0,
                down: -9.0,
            }),
        );

        assert_eq!(bend.second, (1.0, Bend::HIGHEST));
    }

    #[test]
    fn what_is_typed_stays_as_it_is_typed_and_counts_once_it_is_whole() {
        let mut bending = Bending::default();
        let mut settings = Settings::default();

        let half = after(
            &mut bending,
            &mut settings,
            Asked::Write("0.5, 0".to_owned()),
        );

        assert_eq!(half, Bend::default());
        assert_eq!(bending.typed.as_deref(), Some("0.5, 0"));

        let whole = after(
            &mut bending,
            &mut settings,
            Asked::Write("0.5, 0, 0.5, 1".to_owned()),
        );

        assert_eq!(whole, Bend::from([0.5, 0.0, 0.5, 1.0]));
    }
}
