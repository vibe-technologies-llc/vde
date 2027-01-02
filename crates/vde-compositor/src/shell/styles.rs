use std::time::Duration;

use vde_config::{Motion, Movement};
use vde_core::{Edge, Point, Rect, Size};

use super::springs::{By, Curve, Cut, Look, Moves};

const HARDLY_PAST: f64 = 0.92;
const VANISHES: By = By::spring(52.0).led(0.7);
const VANISHES_ONCE_THERE: By = By::spring(52.0).led(0.8).after(0.07);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hinge {
    pub edge: Edge,
    pub line: i32,
    pub button: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Window { icon: Option<Point> },
    PutAway { into: Rect, toward: Edge },
    PutAwayInPlace,
    AnotherDesk { is_backwards: bool },
    Leaf(Hinge),
    Preview(Hinge),
    Menu { about: Point },
    Notice(Edge),
    Level,
    Panel(Edge),
    Ground,
    Question,
    Lock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passage {
    Comes,
    Goes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    There,
    Elsewhere,
}

#[derive(Clone, Copy, Debug)]
pub struct Stand {
    pub goes: Rect,
    pub card: Rect,
    pub screen: Rect,
}

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub away: Look,
    pub moves: Moves,
    pub within: Option<Rect>,
    pub rests_cut: Cut,
}

#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub moves: Moves,
    pub fades: By,
    pub is_uncovered: bool,
}

impl Hinge {
    fn beyond_the_panel(self, screen: Rect) -> Rect {
        let Rect { origin, size } = screen;
        let line = self.line;

        match self.edge {
            Edge::Left => Rect::new(line, origin.y, screen.right() - line, size.height),
            Edge::Right => Rect::new(origin.x, origin.y, line - origin.x, size.height),
            Edge::Top => Rect::new(origin.x, line, size.width, screen.bottom() - line),
            Edge::Bottom => Rect::new(origin.x, origin.y, size.width, line - origin.y),
        }
    }

    fn is_touched_by(self, leaf: Rect) -> bool {
        self.line
            == match self.edge {
                Edge::Left => leaf.origin.x,
                Edge::Right => leaf.right(),
                Edge::Top => leaf.origin.y,
                Edge::Bottom => leaf.bottom(),
            }
    }

    fn point_of(self, leaf: Rect) -> Point {
        let middle = middle_of(self.button);
        let along = |at: i32, first: i32, last: i32| at.clamp(first, last.max(first));

        match self.edge {
            Edge::Left | Edge::Right => Point {
                x: self.line,
                y: along(middle.y, leaf.origin.y, leaf.bottom()),
            },
            Edge::Top | Edge::Bottom => Point {
                x: along(middle.x, leaf.origin.x, leaf.right()),
                y: self.line,
            },
        }
    }
}

impl Plan {
    pub const fn of(away: Look, moves: Moves) -> Self {
        Self {
            away,
            moves,
            within: None,
            rests_cut: Cut::NONE,
        }
    }

    fn uncovering(self, card: Rect, goes: Rect) -> Self {
        Self {
            rests_cut: Cut::showing(with_its_shadow(card), goes),
            ..self
        }
    }

    pub const fn within(self, within: Rect) -> Self {
        Self {
            within: Some(within),
            ..self
        }
    }
}

pub fn plan(style: Movement, case: Case, stand: Stand, passage: Passage) -> Plan {
    const OF_THE_GROUND: Duration = Duration::from_millis(400);

    if case == Case::Ground {
        let fades = By::Curve {
            lasts: OF_THE_GROUND,
            curve: Curve::Settles,
        };

        return Plan::of(Look::whole(stand.goes).unseen(), Moves::by(fades));
    }

    if case == Case::Level {
        return level(style, stand, passage);
    }

    if case == Case::Question && style != Movement::Calm {
        return question(stand, passage);
    }

    if case == Case::PutAwayInPlace && style != Movement::Calm {
        return in_place(stand, passage);
    }

    let planned = match style {
        Movement::Hinge => hinge(case, stand, passage),
        Movement::Depth => depth(case, stand, passage),
        Movement::Calm => calm(stand, passage),
        Movement::Flow | Movement::Custom => flow(case, stand, passage),
    };

    match case {
        Case::Leaf(hinge) if hinge.is_touched_by(stand.card) => {
            planned.within(hinge.beyond_the_panel(stand.screen))
        }

        _ => planned,
    }
}

pub fn sizes(motion: &Motion) -> Option<Sizes> {
    let (by, fades, is_uncovered) = match motion.style {
        Movement::Flow => (
            By::spring(24.0).damped(0.84).led(0.45),
            By::spring(55.0),
            false,
        ),
        Movement::Hinge => (
            By::spring(28.0).damped(HARDLY_PAST).led(0.3),
            By::spring(60.0),
            true,
        ),
        Movement::Depth => (
            By::spring(24.0).damped(HARDLY_PAST).led(0.5),
            By::spring(60.0),
            true,
        ),
        Movement::Calm => return None,

        Movement::Custom => {
            let lasts = motion.lasts(motion.sizes_last);

            if !motion.sizes_move || lasts.is_zero() {
                return None;
            }

            let by = By::Curve {
                lasts,
                curve: Curve::Chosen(motion.sizes_curve, motion.curve),
            };

            (by, settles(lasts), false)
        }
    };

    Some(Sizes {
        moves: Moves::by(by),
        fades,
        is_uncovered,
    })
}

impl Sizes {
    pub const fn shrinking(self) -> Self {
        if !self.is_uncovered {
            return self;
        }

        Self {
            fades: By::spring(26.0),
            is_uncovered: false,
            ..self
        }
    }
}

pub const fn pulled_loose() -> Sizes {
    Sizes {
        moves: Moves::by(By::spring(38.0).led(0.5)),
        fades: By::spring(60.0),
        is_uncovered: false,
    }
}

pub fn spreads(motion: &Motion) -> By {
    const LASTS: u32 = 220;

    match motion.style {
        _ if motion.is_reduced() => settles(Duration::ZERO),
        Movement::Flow => By::spring(24.0).damped(0.84).led(0.45),
        Movement::Hinge => By::spring(28.0).damped(HARDLY_PAST).led(0.3),
        Movement::Depth => By::spring(24.0).damped(HARDLY_PAST).led(0.5),
        Movement::Calm | Movement::Custom => settles(motion.lasts(LASTS)),
    }
}

pub fn indicates(motion: &Motion) -> Moves {
    const LASTS: u32 = 220;

    match motion.style {
        _ if !motion.is_on => Moves::by(settles(Duration::ZERO)),

        Movement::Flow => {
            Moves::by(By::spring(24.0).damped(0.84).led(0.45)).fading(By::spring(40.0))
        }

        Movement::Hinge => Moves::by(By::spring(34.0).led(0.45)).fading(By::spring(70.0).led(0.8)),
        Movement::Depth => Moves::by(By::spring(30.0).led(0.6)),
        Movement::Calm => only_fading(By::spring(30.0)),
        Movement::Custom => Moves::by(settles(motion.lasts(LASTS))),
    }
}

pub fn stops_indicating(motion: &Motion, landed: Landed) -> Moves {
    const LASTS: u32 = 200;

    match (motion.style, landed) {
        _ if !motion.is_on => Moves::by(settles(Duration::ZERO)),
        (Movement::Flow, Landed::There) => Moves::by(By::spring(26.0).after(0.1)),
        (Movement::Flow, Landed::Elsewhere) => Moves::by(By::spring(34.0).led(0.35)),
        (Movement::Hinge, Landed::There) => Moves::by(By::spring(30.0).after(0.07)),
        (Movement::Hinge, Landed::Elsewhere) => Moves::by(By::spring(42.0).led(0.7)),
        (Movement::Depth, Landed::There) => Moves::by(By::spring(30.0).after(0.1)),
        (Movement::Depth, Landed::Elsewhere) => Moves::by(By::spring(30.0).led(0.6)),
        (Movement::Calm, _) => only_fading(By::spring(30.0)),
        (Movement::Custom, _) => Moves::by(settles(motion.lasts(LASTS))),
    }
}

pub fn before_it_is_indicated(style: Movement, window: Rect, landing: Rect, screen: Rect) -> Look {
    const SMALLER: f64 = 0.93;

    match style {
        Movement::Flow | Movement::Custom => Look::whole(window).unseen(),
        Movement::Calm => Look::whole(landing).unseen(),
        Movement::Hinge => Look::whole(rolled_into_its_edge(landing, screen)),
        Movement::Depth => Look::whole(scaled(landing, SMALLER, middle_of(landing))).unseen(),
    }
}

fn question(Stand { goes, .. }: Stand, passage: Passage) -> Plan {
    const COMES: Duration = Duration::from_millis(170);
    const GOES: Duration = Duration::from_millis(120);

    let (smaller, lasts, moves, fades) = match passage {
        Passage::Comes => (0.965, COMES, Curve::Settles, Curve::ShowsEarly),
        Passage::Goes => (0.97, GOES, Curve::Leaves, Curve::Leaves),
    };
    let by = |curve| By::Curve { lasts, curve };

    Plan::of(
        Look::whole(scaled(goes, smaller, middle_of(goes))).unseen(),
        Moves::by(by(moves)).fading(by(fades)),
    )
}

fn level(style: Movement, Stand { goes, .. }: Stand, passage: Passage) -> Plan {
    const COMES: Duration = Duration::from_millis(160);
    const GOES: Duration = Duration::from_millis(280);

    let (smaller, lasts, moves, fades) = match passage {
        Passage::Comes => (0.92, COMES, Curve::Settles, Curve::ShowsEarly),
        Passage::Goes => (0.97, GOES, Curve::Evenly, Curve::Evenly),
    };
    let smaller = if style == Movement::Calm {
        1.0
    } else {
        smaller
    };
    let by = |curve| By::Curve { lasts, curve };

    Plan::of(
        Look::whole(scaled(goes, smaller, middle_of(goes))).unseen(),
        Moves::by(by(moves)).fading(by(fades)),
    )
}

fn in_place(Stand { goes, .. }: Stand, passage: Passage) -> Plan {
    const SMALLER: f64 = 0.9;

    let (shrinks, fades) = match passage {
        Passage::Comes => (By::spring(30.0).led(0.5), By::spring(50.0).led(0.8)),
        Passage::Goes => (By::spring(34.0).led(0.35), VANISHES.after(0.03)),
    };

    Plan::of(
        Look::whole(scaled(goes, SMALLER, middle_of(goes))).unseen(),
        Moves::by(shrinks).fading(fades),
    )
}

fn calm(Stand { goes, .. }: Stand, passage: Passage) -> Plan {
    Plan::of(
        Look::whole(goes).unseen(),
        only_fading(match passage {
            Passage::Comes => By::spring(40.0).led(0.4),
            Passage::Goes => VANISHES,
        }),
    )
}

fn flow(case: Case, Stand { goes, card, screen }: Stand, passage: Passage) -> Plan {
    const INK: By = By::spring(70.0).led(1.0);
    const POP: By = By::spring(30.0).damped(0.74).led(0.35);
    const FLOW: By = By::spring(24.0).damped(0.84).led(0.45);
    const BACK: By = By::spring(34.0).led(0.35);

    match (case, passage) {
        (Case::Window { icon }, Passage::Comes) => {
            const SMALLER: f64 = 0.84;
            const TOWARD_ITS_ICON: f64 = 0.35;

            let middle = middle_of(goes);
            let by = icon.map_or_else(Point::default, |icon| Point {
                x: part_of(icon.x - middle.x, TOWARD_ITS_ICON),
                y: part_of(icon.y - middle.y, TOWARD_ITS_ICON),
            });

            let away = Look::whole(moved(scaled(goes, SMALLER, middle), by)).unseen();

            Plan::of(away, Moves::by(FLOW).fading(INK))
        }

        (Case::Window { .. }, Passage::Goes) => {
            const SMALLER: f64 = 0.9;
            const LOWER: i32 = 12;

            let area = moved(scaled(goes, SMALLER, middle_of(goes)), down(LOWER));

            Plan::of(
                Look::whole(area).unseen(),
                Moves::by(BACK).fading(VANISHES.after(0.02)),
            )
        }

        (Case::PutAway { into, toward }, Passage::Comes) => {
            let spreads = |quickness: f64| By::spring(quickness).damped(0.86).led(0.4);
            let moves = narrowing(toward, spreads(21.0), (spreads(25.0), spreads(29.0)));

            Plan::of(Look::whole(into).unseen(), moves.fading(INK))
        }

        (Case::PutAway { into, toward }, Passage::Goes) => {
            let dives = |quickness: f64| By::spring(quickness).led(0.35);
            let moves = narrowing(toward, dives(28.0), (dives(26.0), dives(22.0)));

            Plan::of(
                Look::whole(into).unseen(),
                moves.fading(VANISHES_ONCE_THERE),
            )
        }

        (Case::AnotherDesk { is_backwards }, _) => {
            const BETWEEN: i32 = 48;

            Plan::of(
                Look::whole(moved(goes, beside(screen, BETWEEN, is_backwards))),
                Moves::by(FLOW),
            )
            .within(screen)
        }

        (Case::Leaf(hinge), _) => {
            const NEARER: i32 = 18;

            let area = moved(goes, toward(hinge.edge, NEARER));
            let away = Look {
                area,
                opacity: 0.0,
                cut: Cut::showing(hinge.button, area),
            };

            Plan::of(
                away,
                match passage {
                    Passage::Comes => Moves::by(FLOW).fading(By::spring(60.0).led(1.0)),
                    Passage::Goes => Moves::by(BACK).fading(VANISHES.after(0.05)),
                },
            )
            .uncovering(card, goes)
        }

        (Case::Preview(hinge), _) => {
            let (smaller, nearer, moves) = match passage {
                Passage::Comes => (0.8, 16, Moves::by(POP).fading(INK)),
                Passage::Goes => (0.9, 10, Moves::by(BACK).fading(VANISHES)),
            };
            let area = scaled(goes, smaller, hinge.point_of(card));

            Plan::of(
                Look::whole(moved(area, toward(hinge.edge, nearer))).unseen(),
                moves,
            )
        }

        (Case::Menu { about }, _) => {
            let (smaller, moves) = match passage {
                Passage::Comes => (0.86, Moves::by(POP).fading(INK)),
                Passage::Goes => (0.92, Moves::by(BACK).fading(VANISHES)),
            };

            Plan::of(Look::whole(scaled(goes, smaller, about)).unseen(), moves)
        }

        (Case::Notice(edge), Passage::Comes) => {
            const FROM: i32 = 110;

            Plan::of(
                Look::whole(moved(goes, toward(edge, FROM))).unseen(),
                Moves::by(POP).fading(INK),
            )
            .within(screen)
        }

        (Case::Notice(edge), Passage::Goes) => {
            const TO: i32 = 170;

            Plan::of(
                Look::whole(moved(goes, toward(edge, TO))).unseen(),
                Moves::by(By::spring(30.0).led(0.3)).fading(VANISHES.after(0.02)),
            )
            .within(screen)
        }

        (Case::Panel(edge), _) => Plan::of(
            Look::whole(moved(goes, out_of_sight(edge, goes.size))),
            Moves::by(match passage {
                Passage::Comes => FLOW,
                Passage::Goes => BACK,
            }),
        )
        .within(screen),

        (Case::PutAwayInPlace | Case::Ground | Case::Question | Case::Level | Case::Lock, _) => {
            Plan::of(Look::whole(goes).unseen(), Moves::by(By::spring(30.0)))
        }
    }
}

fn hinge(case: Case, Stand { goes, card, screen }: Stand, passage: Passage) -> Plan {
    const INK: By = By::spring(70.0).led(0.8);
    const SNAP: By = By::spring(42.0).led(0.7);
    const DRAWER: By = By::spring(34.0).damped(HARDLY_PAST).led(0.45);
    const MOVE: By = By::spring(28.0).damped(HARDLY_PAST).led(0.3);

    match (case, passage) {
        (Case::Window { .. }, _) => {
            const TITLE_BAR: i32 = 36;
            const HIGHER: i32 = 10;

            let title = Rect::new(goes.origin.x, goes.origin.y, goes.size.width, TITLE_BAR);
            let (higher, moves) = match passage {
                Passage::Comes => (HIGHER, Moves::by(MOVE).fading(INK).unrolling(DRAWER)),
                Passage::Goes => (0, Moves::by(SNAP).fading(VANISHES.after(0.05))),
            };

            Plan::of(
                Look {
                    area: moved(goes, down(-higher)),
                    opacity: 0.0,
                    cut: cut_below(title, goes),
                },
                moves,
            )
        }

        (Case::PutAway { into, .. }, _) => {
            const SIDE: i32 = 24;

            let Point { x, y } = middle_of(into);

            let square = Rect::new(x - SIDE / 2, y - SIDE / 2, SIDE, SIDE);

            Plan::of(
                Look::whole(square).unseen(),
                Moves::by(MOVE).fading(match passage {
                    Passage::Comes => INK,
                    Passage::Goes => VANISHES_ONCE_THERE,
                }),
            )
        }

        (Case::AnotherDesk { is_backwards }, _) => {
            const BETWEEN: i32 = 24;

            Plan::of(
                Look::whole(moved(goes, beside(screen, BETWEEN, is_backwards))),
                Moves::by(MOVE),
            )
            .within(screen)
        }

        (Case::Leaf(hinge) | Case::Preview(hinge), _) => {
            const FURTHER: i32 = 8;

            let by = match hinge.edge {
                Edge::Left | Edge::Right => card.size.width,
                Edge::Top | Edge::Bottom => card.size.height,
            };

            Plan::of(
                Look::whole(moved(goes, toward(hinge.edge, by + FURTHER))),
                Moves::by(match passage {
                    Passage::Comes => DRAWER,
                    Passage::Goes => By::spring(40.0).led(0.25),
                }),
            )
            .within(hinge.beyond_the_panel(screen))
        }

        (Case::Menu { about }, _) => {
            const NEARER: i32 = 4;

            let (rolled, nearer) = rolled_toward(about, card);
            let moves = match passage {
                Passage::Comes => Moves::by(DRAWER).fading(INK),

                Passage::Goes => Moves::by(By::spring(48.0).led(0.6)).fading(VANISHES.after(0.04)),
            };

            Plan::of(
                Look {
                    area: moved(goes, down(nearer * NEARER)),
                    opacity: 0.0,
                    cut: Cut::showing(rolled, goes),
                },
                moves,
            )
            .uncovering(card, goes)
        }

        (Case::Notice(edge) | Case::Panel(edge), _) => Plan::of(
            Look::whole(moved(goes, out_of_sight(edge, goes.size))),
            Moves::by(match passage {
                Passage::Comes => DRAWER,
                Passage::Goes => By::spring(40.0).led(0.4),
            }),
        )
        .within(screen),

        (Case::PutAwayInPlace | Case::Ground | Case::Question | Case::Level | Case::Lock, _) => {
            Plan::of(
                Look::whole(moved(goes, out_of_sight(Edge::Top, goes.size))),
                Moves::by(MOVE),
            )
            .within(screen)
        }
    }
}

fn depth(case: Case, Stand { goes, card, screen }: Stand, passage: Passage) -> Plan {
    const FADE: By = By::spring(50.0).led(0.8);
    const NEAR: By = By::spring(30.0).damped(HARDLY_PAST).led(0.5);
    const FAR: By = By::spring(24.0).damped(HARDLY_PAST).led(0.5);
    const LEAVES: By = settles(Duration::from_millis(120));

    match (case, passage) {
        (Case::Window { .. }, _) => {
            let (smaller, lower, moves) = match passage {
                Passage::Comes => (0.9, 10, Moves::by(FAR).fading(FADE)),
                Passage::Goes => (
                    0.88,
                    12,
                    Moves::by(By::spring(20.0)).fading(VANISHES.after(0.02)),
                ),
            };
            let area = scaled(goes, smaller, middle_of(goes));

            Plan::of(Look::whole(moved(area, down(lower))).unseen(), moves)
        }

        (Case::PutAway { into, .. }, _) => Plan::of(
            Look::whole(into).unseen(),
            Moves::by(FAR).fading(match passage {
                Passage::Comes => FADE,
                Passage::Goes => VANISHES_ONCE_THERE,
            }),
        ),

        (Case::AnotherDesk { is_backwards }, _) => {
            const SMALLER: f64 = 0.9;
            const ASIDE: i32 = 180;

            let by = Point {
                x: if is_backwards { -ASIDE } else { ASIDE },
                y: 0,
            };

            Plan::of(
                Look::whole(moved(scaled(goes, SMALLER, middle_of(screen)), by)).unseen(),
                Moves::by(FAR).fading(match passage {
                    Passage::Comes => FADE.after(0.08),
                    Passage::Goes => By::spring(46.0).led(0.8),
                }),
            )
            .within(screen)
        }

        (Case::Leaf(hinge), _) => {
            const NEARER: i32 = 24;

            let moves = match passage {
                Passage::Comes => Moves::by(NEAR).fading(FADE),
                Passage::Goes => Moves::by(LEAVES),
            };

            Plan::of(
                Look::whole(moved(goes, toward(hinge.edge, NEARER))).unseen(),
                moves,
            )
        }

        (Case::Preview(hinge), _) => {
            let (smaller, nearer, moves) = match passage {
                Passage::Comes => (0.92, 8, Moves::by(NEAR).fading(FADE)),
                Passage::Goes => (0.95, 12, Moves::by(By::spring(36.0)).fading(VANISHES)),
            };
            let area = scaled(goes, smaller, hinge.point_of(card));

            Plan::of(
                Look::whole(moved(area, toward(hinge.edge, nearer))).unseen(),
                moves,
            )
        }

        (Case::Menu { about }, _) => {
            let (smaller, moves) = match passage {
                Passage::Comes => (0.93, Moves::by(NEAR).fading(FADE)),
                Passage::Goes => (0.96, Moves::by(NEAR).fading(FADE)),
            };

            Plan::of(Look::whole(scaled(goes, smaller, about)).unseen(), moves)
        }

        (Case::Notice(edge), _) => {
            const BY: i32 = 48;
            const LEAVES: By = settles(Duration::from_millis(260));

            let moves = match passage {
                Passage::Comes => Moves::by(NEAR).fading(FADE),
                Passage::Goes => Moves::by(LEAVES),
            };

            Plan::of(Look::whole(moved(goes, toward(edge, BY))).unseen(), moves).within(screen)
        }

        (Case::Panel(edge), _) => Plan::of(
            Look::whole(moved(goes, out_of_sight(edge, goes.size))),
            Moves::by(NEAR),
        )
        .within(screen),

        (Case::PutAwayInPlace | Case::Ground | Case::Question | Case::Level | Case::Lock, _) => {
            const BIGGER: f64 = 1.05;

            Plan::of(
                Look::whole(scaled(goes, BIGGER, middle_of(goes))).unseen(),
                Moves::by(FAR).fading(By::spring(30.0)),
            )
            .within(screen)
        }
    }
}

const fn only_fading(fades: By) -> Moves {
    Moves::by(settles(Duration::ZERO)).fading(fades)
}

const fn settles(lasts: Duration) -> By {
    By::Curve {
        lasts,
        curve: Curve::Settles,
    }
}

const fn narrowing(toward: Edge, across: By, (near, far): (By, By)) -> Moves {
    let all = Moves::by(across);

    match toward {
        Edge::Left => Moves {
            left: near,
            right: far,
            ..all
        },
        Edge::Right => Moves {
            left: far,
            right: near,
            ..all
        },
        Edge::Top => Moves {
            top: near,
            bottom: far,
            ..all
        },
        Edge::Bottom => Moves {
            top: far,
            bottom: near,
            ..all
        },
    }
}

const fn with_its_shadow(card: Rect) -> Rect {
    card.inset(-(Cut::AROUND as i32))
}

fn cut_below(title: Rect, goes: Rect) -> Cut {
    let shown = with_its_shadow(title);

    Cut {
        bottom: Cut::showing(title, goes).bottom,
        ..Cut::showing(shown, goes)
    }
}

fn rolled_toward(about: Point, card: Rect) -> (Rect, i32) {
    const OF_THE_HEIGHT: i32 = 4;

    let near = card.size.height / OF_THE_HEIGHT;
    let whole = with_its_shadow(card);
    let strip = |y: i32, height: i32| Rect::new(whole.origin.x, y, whole.size.width, height);

    if about.y <= card.origin.y + near {
        (strip(whole.origin.y, card.origin.y - whole.origin.y), -1)
    } else if about.y >= card.bottom() - near {
        (strip(card.bottom(), whole.bottom() - card.bottom()), 1)
    } else {
        (strip(card.origin.y + card.size.height / 2, 0), 0)
    }
}

fn rolled_into_its_edge(landing: Rect, screen: Rect) -> Rect {
    const NEAR: i32 = 64;

    let Rect { origin, size } = landing;
    let is_left = origin.x - screen.origin.x < NEAR;
    let is_right = screen.right() - landing.right() < NEAR;
    let is_top = origin.y - screen.origin.y < NEAR;

    match (is_left, is_right, is_top) {
        (true, false, _) => Rect::new(origin.x, origin.y, 0, size.height),
        (false, true, _) => Rect::new(landing.right(), origin.y, 0, size.height),
        (_, _, true) => Rect::new(origin.x, origin.y, size.width, 0),
        (_, _, false) => Rect::new(origin.x, landing.bottom(), size.width, 0),
    }
}

fn part_of(length: i32, share: f64) -> i32 {
    (f64::from(length) * share).round() as i32
}

fn scaled(area: Rect, share: f64, about: Point) -> Rect {
    let x = about.x + part_of(area.origin.x - about.x, share);
    let y = about.y + part_of(area.origin.y - about.y, share);

    Rect::new(
        x,
        y,
        about.x + part_of(area.right() - about.x, share) - x,
        about.y + part_of(area.bottom() - about.y, share) - y,
    )
}

const fn moved(area: Rect, by: Point) -> Rect {
    Rect::new(
        area.origin.x + by.x,
        area.origin.y + by.y,
        area.size.width,
        area.size.height,
    )
}

const fn down(by: i32) -> Point {
    Point { x: 0, y: by }
}

const fn toward(edge: Edge, by: i32) -> Point {
    match edge {
        Edge::Left => Point { x: -by, y: 0 },
        Edge::Right => Point { x: by, y: 0 },
        Edge::Top => Point { x: 0, y: -by },
        Edge::Bottom => Point { x: 0, y: by },
    }
}

const fn out_of_sight(edge: Edge, size: Size) -> Point {
    match edge {
        Edge::Left | Edge::Right => toward(edge, size.width),
        Edge::Top | Edge::Bottom => toward(edge, size.height),
    }
}

const fn beside(screen: Rect, between: i32, is_backwards: bool) -> Point {
    let by = screen.size.width + between;

    Point {
        x: if is_backwards { -by } else { by },
        y: 0,
    }
}

const fn middle_of(area: Rect) -> Point {
    Point {
        x: area.origin.x + area.size.width / 2,
        y: area.origin.y + area.size.height / 2,
    }
}
