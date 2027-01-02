use std::{
    collections::{HashMap, HashSet},
    mem,
    ops::Range,
    time::Duration,
};

use vde_config::{Comes, Corner, Crosses, Easing, Motion, Movement};
use vde_core::{Edge, Point, Rect, Size};
use vde_wm::{Placement, Window, WindowId};

use super::{
    Piece, Placed, Shell,
    filling::Stale,
    frames::Round,
    overview::{Laid, clipped},
    springs::{By, Course, Curve, Cut, Look, Moves, Start},
    styles::{self, Case, Hinge, Passage, Plan, Sizes, Stand},
    surface::SurfaceId,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Who {
    Window(WindowId),
    Of(SurfaceId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Window {
        placement: Placement,
        is_led_by_hand: bool,
        has_a_desk: bool,
        is_still: bool,
        is_a_dialog: bool,
    },
    Menu {
        grows_from: Option<Point>,
        shows_windows: bool,
        card: Option<Rect>,
        hinge: Option<Hinge>,
    },
    At(Edge),
    Level,
    Ground,
    Question,
    Lock,
    Cover,
    Carried,
    AtTheText,
}

#[derive(Clone, Debug)]
struct Actor {
    who: Who,
    kind: Kind,
    lies: Rect,
    goes: Rect,
    screen: Rect,
    pieces: Range<usize>,
}

#[derive(Debug, Default)]
pub struct Cast {
    actors: Vec<Actor>,
    pub placed: Vec<Placed>,
    pub is_undressed: bool,
}

#[derive(Clone, Copy, Debug)]
enum Way {
    Grows,
    Rises,
    Fades,
    From(Point),
    Into(Rect),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Goal {
    pub button: Rect,
    pub edge: Option<Edge>,
}

#[derive(Clone, Copy, Debug)]
enum Cause {
    Itself,
    AnotherDesk { is_backwards: bool },
    PutAway(Option<Goal>),
}

#[derive(Debug)]
struct Gone {
    actor: Actor,
    placed: Vec<Placed>,
    course: Course,
    to: Look,
    above: Option<Who>,
}

#[derive(Clone, Copy, Debug)]
struct Free {
    area: Rect,
    since: Option<Duration>,
}

#[derive(Debug, Default)]
pub struct Moving {
    wished: Option<Motion>,
    cast: Cast,
    shown: Vec<u32>,
    screens: Vec<Rect>,
    free: Vec<Free>,
    put_away: HashSet<WindowId>,
    there_at_once: HashSet<WindowId>,
    put_back: HashSet<WindowId>,
    courses: HashMap<Who, Course>,
    gone: Vec<Gone>,
    was_moving: bool,
    was_locked: bool,
}

struct Stage<'a> {
    begins: Vec<(Rect, Duration)>,
    made_room: Vec<Rect>,
    turned: Vec<(Rect, bool)>,
    put_away: &'a HashSet<WindowId>,
    elsewhere: &'a HashSet<WindowId>,
    goals: &'a HashMap<WindowId, Option<Goal>>,
}

impl Kind {
    const fn placement(self) -> Option<Placement> {
        match self {
            Self::Window { placement, .. } => Some(placement),
            _ => None,
        }
    }

    pub const fn in_the(corner: Corner) -> Self {
        Self::At(match corner {
            Corner::TopLeft | Corner::BottomLeft => Edge::Left,
            Corner::TopRight | Corner::BottomRight => Edge::Right,
            Corner::Top => Edge::Top,
            Corner::Bottom => Edge::Bottom,
        })
    }

    const fn is_led_by_hand(self) -> bool {
        matches!(
            self,
            Self::Window {
                is_led_by_hand: true,
                ..
            }
        )
    }

    const fn is_still(self) -> bool {
        matches!(self, Self::Window { is_still: true, .. })
    }

    const fn has_a_desk(self) -> bool {
        matches!(
            self,
            Self::Window {
                has_a_desk: true,
                ..
            }
        )
    }
}

impl Goal {
    fn put_into(self, actor: &Actor) -> Rect {
        within_the_button(self.button, actor.goes.size)
    }

    fn lies_toward(self, actor: &Actor) -> Edge {
        self.edge
            .unwrap_or_else(|| nearest_edge(self.put_into(actor), actor.screen))
    }
}

impl Actor {
    const fn at_rest(&self) -> Look {
        Look::whole(self.goes)
    }

    fn stands(&self) -> Stand {
        let card = match self.kind {
            Kind::Menu { card, .. } => card,
            _ => None,
        };

        Stand {
            goes: self.goes,
            card: card.unwrap_or(self.goes),
            screen: self.screen,
        }
    }

    fn stays_within(&self, plan: &Plan, cause: Cause) -> Option<Rect> {
        let is_put = self
            .kind
            .placement()
            .is_some_and(|placement| placement != Placement::Floating);
        let lies_within = |area: Rect| area.shared_with(&self.screen) == Some(area);
        let goes_within = match cause {
            Cause::PutAway(_) => lies_within(plan.away.area),
            Cause::Itself | Cause::AnotherDesk { .. } => true,
        };

        (is_put && lies_within(self.goes) && goes_within).then_some(self.screen)
    }

    const fn as_it_lies(&self) -> Look {
        Look::whole(self.lies)
    }

    const fn grew_from(&self) -> Option<(Rect, Point)> {
        match self.kind {
            Kind::Menu {
                grows_from: Some(from),
                ..
            } => Some((self.goes, from)),
            _ => None,
        }
    }

    fn moves_by_itself(&self, before: &Self) -> bool {
        let (
            Kind::Window { placement, .. },
            Kind::Window {
                placement: former, ..
            },
        ) = (self.kind, before.kind)
        else {
            return false;
        };
        let is_led = self.kind.is_led_by_hand() || before.kind.is_led_by_hand();
        let is_put = placement != Placement::Floating || self.goes.size == before.goes.size;

        self.goes != before.goes && (placement != former || is_put && !is_led)
    }

    const fn is_a_leaf(&self) -> bool {
        matches!(
            self.kind,
            Kind::Menu {
                hinge: Some(_),
                shows_windows: false,
                ..
            }
        )
    }

    fn turns_into(&self, card: Rect, plan: Plan) -> Plan {
        Plan {
            away: Look {
                cut: Cut::showing(card, self.goes),
                ..Look::whole(self.goes).unseen()
            },
            ..plan
        }
    }

    const fn shows_windows(&self) -> bool {
        matches!(
            self.kind,
            Kind::Menu {
                shows_windows: true,
                ..
            }
        )
    }

    fn is_the_panel_on(&self, screen: Rect) -> bool {
        matches!((self.kind, self.who), (Kind::At(_), Who::Of(_)))
            && self.screen == screen
            && (self.goes.size.width == screen.size.width
                || self.goes.size.height == screen.size.height)
    }

    fn is_beside_the_button_of(&self, before: &Self) -> bool {
        match (self.kind, before.kind) {
            (
                Kind::Menu {
                    hinge: Some(here), ..
                },
                Kind::Menu {
                    hinge: Some(there), ..
                },
            ) => here.button == there.button,
            _ => false,
        }
    }

    fn glides_from(&self, before: &Self) -> bool {
        self.shows_windows()
            && before.shows_windows()
            && self.goes != before.goes
            && !self.is_beside_the_button_of(before)
    }

    fn takes_the_place_of(&self, before: &Self) -> bool {
        self.shows_windows() && before.shows_windows() && self.goes == before.goes
    }

    fn was_carried_from(&self, before: &Self) -> Option<Point> {
        let is_carried = self.kind.is_led_by_hand()
            && self.goes.size == before.goes.size
            && self.kind.placement() == before.kind.placement();

        is_carried.then_some(Point {
            x: self.goes.origin.x - before.goes.origin.x,
            y: self.goes.origin.y - before.goes.origin.y,
        })
    }

    fn is_pulled_loose(&self, before: &Self) -> bool {
        self.kind.is_led_by_hand()
            && self.kind.placement() == Some(Placement::Floating)
            && self.kind.placement() != before.kind.placement()
    }

    fn keeps_its_placement(&self, before: &Self) -> bool {
        self.kind.placement() == before.kind.placement()
            && self.kind.placement() != Some(Placement::Floating)
            && self.screen == before.screen
    }

    const fn is_within(&self, before: &Self) -> bool {
        let (now, then) = (self.goes.size, before.goes.size);

        now.width <= then.width
            && now.height <= then.height
            && (now.width < then.width || now.height < then.height)
    }

    fn stays_on_its_screen(&self, before: &Self) -> Option<Rect> {
        let lies_within = |actor: &Self| actor.goes.shared_with(&self.screen) == Some(actor.goes);
        let is_put = |actor: &Self| {
            matches!(actor.kind, Kind::At(_))
                || actor
                    .kind
                    .placement()
                    .is_some_and(|placement| placement != Placement::Floating)
        };
        let stays = self.screen == before.screen && lies_within(self) && lies_within(before);

        (stays && (is_put(self) || is_put(before))).then_some(self.screen)
    }

    fn aside(&self, way: Way) -> Look {
        const SMALLER: i32 = 18;
        const LOWER: i32 = 28;

        let Rect { origin, size } = self.goes;

        let (area, opacity) = match way {
            Way::Grows => {
                let (across, down) = (size.width / SMALLER, size.height / SMALLER);
                let from = match self.kind {
                    Kind::Menu {
                        grows_from: Some(from),
                        ..
                    } => from,
                    _ => Point {
                        x: origin.x + size.width / 2,
                        y: origin.y + size.height / 2,
                    },
                };

                (
                    Rect::new(
                        origin.x + (from.x - origin.x) / SMALLER,
                        origin.y + (from.y - origin.y) / SMALLER,
                        size.width - across,
                        size.height - down,
                    ),
                    0.0,
                )
            }

            Way::Rises => (
                Rect::new(origin.x, origin.y + LOWER, size.width, size.height),
                0.0,
            ),
            Way::Fades => (self.goes, 0.0),
            Way::Into(area) => (area, 0.0),

            Way::From(by) => (
                Rect::new(origin.x + by.x, origin.y + by.y, size.width, size.height),
                1.0,
            ),
        };

        Look {
            opacity,
            ..Look::whole(area)
        }
    }
}

impl Cast {
    pub fn undressed() -> Self {
        Self {
            is_undressed: true,
            ..Self::default()
        }
    }

    pub fn is_cleared(&mut self) {
        self.actors.clear();
        self.placed.clear();
    }

    pub fn enters(
        &mut self,
        (who, kind): (Who, Kind),
        (lies, goes): (Rect, Rect),
        screen: Rect,
        placed: impl FnOnce(&mut Vec<Placed>),
    ) {
        let first = self.placed.len();

        placed(&mut self.placed);

        if self.placed.len() > first {
            self.actors.push(Actor {
                who,
                kind,
                lies,
                goes,
                screen,
                pieces: first..self.placed.len(),
            });
        }
    }

    fn windows(&self) -> impl Iterator<Item = WindowId> {
        self.actors.iter().filter_map(|actor| match actor.who {
            Who::Window(window) => Some(window),
            Who::Of(_) => None,
        })
    }

    fn of(&self, who: Who) -> Option<&Actor> {
        self.actors.iter().find(|actor| actor.who == who)
    }

    fn stand_still(&mut self, stands_still: impl Fn(WindowId) -> bool) {
        for actor in &mut self.actors {
            if let (Who::Window(window), Kind::Window { is_led_by_hand, .. }) =
                (actor.who, &mut actor.kind)
            {
                *is_led_by_hand &= !stands_still(window);
            }
        }
    }

    fn grows_as_before(&mut self, before: &Self) {
        for actor in &mut self.actors {
            let Kind::Menu {
                grows_from: Some(from),
                ..
            } = &mut actor.kind
            else {
                continue;
            };
            let Some((former, then)) = before.of(actor.who).and_then(Actor::grew_from) else {
                continue;
            };
            let now = actor.goes;

            *from = Point {
                x: (then.x + now.origin.x - former.origin.x).clamp(now.origin.x, now.right()),
                y: (then.y + now.origin.y - former.origin.y).clamp(now.origin.y, now.bottom()),
            };
        }
    }

    fn below_which_landings_are_shown(&self) -> Option<Who> {
        let windows = || {
            self.actors
                .iter()
                .rev()
                .filter(|actor| matches!(actor.kind, Kind::Window { .. }))
        };

        windows()
            .find(|actor| actor.kind.is_led_by_hand())
            .or_else(|| windows().next())
            .map(|actor| actor.who)
    }

    fn holds(&self, surface: SurfaceId) -> bool {
        self.placed.iter().any(|placed| placed.surface == surface)
    }
}

impl Gone {
    fn is_carried_by(&mut self, by: Point) {
        self.course.carried_by(by);
        self.to.area.origin.x += by.x;
        self.to.area.origin.y += by.y;
    }

    fn is_the_former(&self, who: Who) -> bool {
        self.actor.who == who && self.placed.iter().any(|placed| placed.is_former)
    }

    fn shows(&self, now: Duration) -> Rect {
        let look = self.course.look(self.to, now);
        let card = self.actor.stands().card;

        look.cut
            .shows_of(look.area)
            .and_then(|shown| shown.shared_with(&card))
            .unwrap_or(card)
    }
}

impl Moving {
    pub const fn is_as(&mut self, wished: Motion) {
        self.wished = Some(wished);
    }

    pub fn wished(&self) -> Motion {
        self.wished.unwrap_or_default()
    }

    pub fn lasts(&self, millis: u32) -> Duration {
        self.wished().lasts(millis)
    }

    pub fn still_shows(&self, surface: SurfaceId) -> bool {
        self.cast.holds(surface)
            || self
                .gone
                .iter()
                .any(|gone| gone.placed.iter().any(|placed| placed.surface == surface))
    }

    pub fn still_shows_the_former(&self, surface: SurfaceId) -> bool {
        self.gone.iter().any(|gone| {
            gone.placed
                .iter()
                .any(|placed| placed.is_former && placed.surface == surface)
        })
    }

    fn moves_on(&self, screen: Rect, now: Duration) -> bool {
        let is_seen_there = |actor: &Actor, course: &Course, to: Look| {
            let passes_over_it =
                course.within.is_none() && course.look(to, now).area.meets(&screen);

            actor.screen == screen || passes_over_it
        };
        let of_the_gone = self.gone.iter().any(|gone| {
            !gone.course.is_over(now) && is_seen_there(&gone.actor, &gone.course, gone.to)
        });

        of_the_gone
            || self.cast.actors.iter().any(|actor| {
                self.course_of(actor.who, now)
                    .is_some_and(|course| is_seen_there(actor, course, actor.at_rest()))
            })
    }

    pub(super) fn is_on(&self) -> bool {
        self.wished.is_some_and(|wished| wished.is_on)
    }

    pub(super) fn has_arrived(&self, surface: SurfaceId, now: Duration) -> bool {
        let who = Who::Of(surface);

        self.cast.of(who).is_some()
            && self
                .courses
                .get(&who)
                .is_none_or(|course| course.is_over(now))
    }

    pub(super) fn are_there_at_once(&mut self, windows: impl IntoIterator<Item = WindowId>) {
        self.there_at_once.extend(windows);
    }

    pub(super) fn is_put_back(&mut self, window: WindowId) {
        self.put_back.insert(window);
    }

    fn is_going_on(&self, now: Duration) -> bool {
        let courses = self.gone.iter().map(|gone| &gone.course);

        self.courses
            .values()
            .chain(courses)
            .any(|course| !course.is_over(now))
    }

    fn was_put_back(&self, who: Who) -> bool {
        matches!(who, Who::Window(window) if self.put_back.contains(&window))
    }

    fn comes_to_rest(&mut self) {
        self.courses.clear();
        self.gone.clear();
    }

    fn course_of(&self, who: Who, now: Duration) -> Option<&Course> {
        self.courses.get(&who).filter(|course| !course.is_over(now))
    }

    fn start_of(&self, actor: &Actor, now: Duration) -> Start {
        self.course_of(actor.who, now).map_or_else(
            || Start::from(actor.as_it_lies()),
            |course| course.turned(actor.at_rest(), now),
        )
    }

    fn as_it_is_seen(&self, actor: &Actor, now: Duration) -> Actor {
        let is_on_its_way = self.course_of(actor.who, now).is_some();

        Actor {
            goes: if is_on_its_way {
                actor.goes
            } else {
                actor.lies
            },
            ..actor.clone()
        }
    }

    fn plan(&self, wished: &Motion, actor: &Actor, cause: Cause, passage: Passage) -> Option<Plan> {
        let plan = self.plan_in_its_style(wished, actor, cause, passage)?;

        let within = plan.within.or_else(|| match actor.kind {
            Kind::At(_) => Some(actor.screen),
            _ => actor.stays_within(&plan, cause),
        });

        Some(Plan { within, ..plan })
    }

    fn plan_in_its_style(
        &self,
        wished: &Motion,
        actor: &Actor,
        cause: Cause,
        passage: Passage,
    ) -> Option<Plan> {
        if actor.kind.is_still() {
            return None;
        }

        if wished.style == Movement::Custom {
            return plan_of_ones_own(wished, actor, cause, passage);
        }

        let case = match (actor.kind, cause) {
            (Kind::Window { .. }, Cause::AnotherDesk { is_backwards }) => {
                Case::AnotherDesk { is_backwards }
            }

            (Kind::Window { .. }, Cause::PutAway(Some(goal))) => Case::PutAway {
                into: goal.put_into(actor),
                toward: goal.lies_toward(actor),
            },

            (Kind::Window { .. }, Cause::PutAway(None)) => Case::PutAwayInPlace,

            (
                Kind::Window {
                    is_a_dialog: true, ..
                }
                | Kind::Question,
                _,
            ) => Case::Question,

            (Kind::Window { .. }, Cause::Itself) => Case::Window { icon: None },

            (
                Kind::Menu {
                    hinge: Some(hinge),
                    shows_windows: true,
                    ..
                },
                _,
            ) => Case::Preview(hinge),

            (
                Kind::Menu {
                    hinge: Some(hinge), ..
                },
                _,
            ) => Case::Leaf(hinge),

            (Kind::Menu { grows_from, .. }, _) => Case::Menu {
                about: grows_from.unwrap_or_else(|| middle_of(actor.goes)),
            },

            (Kind::At(edge), _) if actor.is_the_panel_on(actor.screen) => Case::Panel(edge),
            (Kind::At(edge), _) => Case::Notice(edge),
            (Kind::Level, _) => Case::Level,
            (Kind::Ground, _) => Case::Ground,
            (Kind::Lock, _) => Case::Lock,
            (Kind::Cover | Kind::Carried | Kind::AtTheText, _) => return None,
        };

        Some(styles::plan(wished.style, case, actor.stands(), passage))
    }

    fn follow(&mut self, wished: &Motion, cast: &Cast, stage: &Stage<'_>) {
        let pace = wished.pace();
        let sizes = styles::sizes(wished);

        for actor in &cast.actors {
            let now = stage.begins_on(actor.screen);
            let turned = stage
                .turned_on(actor.screen)
                .filter(|_| actor.kind.has_a_desk());

            if let Some(before) = self.cast.of(actor.who) {
                let sizes = sizes.map(|sizes| {
                    if actor.is_pulled_loose(before) {
                        styles::pulled_loose()
                    } else if actor.is_within(before) {
                        sizes.shrinking()
                    } else {
                        sizes
                    }
                });

                if let Some(by) = actor.was_carried_from(before) {
                    if let Some(course) = self.courses.get_mut(&actor.who) {
                        course.carried_by(by);
                    }

                    for gone in &mut self.gone {
                        if gone.is_the_former(actor.who) {
                            gone.is_carried_by(by);
                        }
                    }
                }

                if actor.kind.is_led_by_hand() && actor.kind.placement() == before.kind.placement()
                {
                    self.courses
                        .retain(|who, course| *who != actor.who || !course.is_over(now));
                } else if actor.kind.is_still() {
                    self.courses.remove(&actor.who);
                } else if let Some(sizes) = sizes {
                    let start = self.start_of(before, now);

                    let start = if actor.glides_from(before) {
                        start.sized_about_the_middle(actor.goes.size)
                    } else if !actor.moves_by_itself(before) && !self.was_put_back(actor.who) {
                        if !matches!(actor.kind, Kind::Window { .. })
                            && let Some(course) = self.courses.get_mut(&actor.who)
                        {
                            course.leads_to_another(before.goes, actor.goes);
                        }

                        continue;
                    } else if stage.made_room.contains(&actor.screen)
                        && actor.keeps_its_placement(before)
                    {
                        let is_on_its_way = self
                            .courses
                            .get(&actor.who)
                            .is_some_and(|course| !course.is_over(now));

                        if is_on_its_way || start.look().area.origin == actor.goes.origin {
                            continue;
                        }

                        start.sized(actor.goes.size)
                    } else if sizes.is_uncovered {
                        start.uncovering(actor.goes.size)
                    } else {
                        start
                    };

                    if let Some(former) = self.as_it_was(before, actor, &sizes, (now, pace)) {
                        self.gone.retain(|gone| !gone.is_the_former(actor.who));
                        self.gone.push(former);
                    }

                    self.courses.insert(
                        actor.who,
                        Course::begun(start, actor.at_rest(), &sizes.moves, (now, pace))
                            .seen_within(actor.stays_on_its_screen(before)),
                    );
                }

                continue;
            }

            let was_put_away = match actor.who {
                Who::Window(window) => self.put_away.remove(&window),
                Who::Of(_) => false,
            };
            let cause = match turned {
                Some(is_backwards) => Cause::AnotherDesk { is_backwards },
                None if was_put_away => stage.put_away(actor.who),
                None => Cause::Itself,
            };
            let leaving = self
                .gone
                .iter()
                .position(|gone| {
                    !gone.is_the_former(actor.who)
                        && (gone.actor.who == actor.who || actor.takes_the_place_of(&gone.actor))
                })
                .map(|at| self.gone.remove(at));

            let is_there_at_once = match actor.who {
                Who::Window(window) => self.there_at_once.contains(&window),
                Who::Of(_) => false,
            };

            if actor.kind == Kind::Lock || is_there_at_once {
                continue;
            }

            if let Some(plan) = self.plan(wished, actor, cause, Passage::Comes) {
                let plan = match self.leaf_before(wished, actor, cast, now) {
                    Some(card) => actor.turns_into(card, plan),
                    None => plan,
                };
                let start = leaving.map_or_else(
                    || Start::from(plan.away),
                    |gone| gone.course.turned(gone.to, now),
                );
                let rests = Look {
                    cut: plan.rests_cut,
                    ..actor.at_rest()
                };

                self.courses.insert(
                    actor.who,
                    Course::begun(start, rests, &plan.moves, (now, pace)).seen_within(plan.within),
                );
            }
        }

        let mut above = None;
        let mut gone = Vec::new();

        for actor in &self.cast.actors {
            if cast.of(actor.who).is_some() {
                above = Some(actor.who);
                continue;
            }

            let cause = match actor.who {
                Who::Window(window) if stage.put_away.contains(&window) => {
                    stage.put_away(actor.who)
                }

                Who::Window(window) if stage.elsewhere.contains(&window) => {
                    match stage.turned_on(actor.screen) {
                        Some(is_backwards) => Cause::AnotherDesk {
                            is_backwards: !is_backwards,
                        },
                        None => Cause::Itself,
                    }
                }

                _ => Cause::Itself,
            };

            if actor.kind == Kind::Ground || actor.kind.is_led_by_hand() {
                continue;
            }

            let now = stage.begins_on(actor.screen);

            let actor = &self.as_it_is_seen(actor, now);

            if let Some(plan) = self.plan(wished, actor, cause, Passage::Goes) {
                let after = cast.actors.iter().find(|other| {
                    wished.style == Movement::Flow
                        && actor.is_a_leaf()
                        && other.is_a_leaf()
                        && other.screen == actor.screen
                });
                let plan = match after {
                    Some(after) => actor.turns_into(after.stands().card, plan),
                    None => plan,
                };

                gone.push(Gone {
                    placed: self.cast.placed[actor.pieces.clone()].to_vec(),
                    course: Course::begun(
                        self.start_of(actor, now).cut_at_least(plan.rests_cut),
                        plan.away,
                        &plan.moves,
                        (now, pace),
                    )
                    .seen_within(plan.within),
                    to: plan.away,
                    actor: actor.clone(),
                    above,
                });
            }
        }

        self.gone.extend(gone);
        self.put_away.extend(stage.put_away.iter().copied());
        self.courses.retain(|who, _| cast.of(*who).is_some());
    }

    fn as_it_was(
        &self,
        before: &Actor,
        actor: &Actor,
        sizes: &Sizes,
        (now, pace): (Duration, f64),
    ) -> Option<Gone> {
        let is_another_size = before.goes.size != actor.goes.size;

        if !is_another_size || !matches!(actor.kind, Kind::Window { .. }) {
            return None;
        }

        let start = self.start_of(before, now);
        let (start, to) = if sizes.is_uncovered {
            let area = Rect {
                origin: actor.goes.origin,
                size: before.goes.size,
            };
            let covers = |cut: f64| if cut > Cut::AROUND { cut } else { 0.0 };
            let Cut { right, bottom, .. } = Cut::showing(actor.goes, area);

            let to = Look {
                area,
                opacity: 0.0,
                cut: Cut {
                    right: covers(right),
                    bottom: covers(bottom),
                    ..Cut::NONE
                },
            };
            let edge = |cut: f64| cut.min(Cut::AROUND);

            (
                start.cut_at_least(Cut {
                    right: edge(to.cut.right),
                    bottom: edge(to.cut.bottom),
                    ..Cut::NONE
                }),
                to,
            )
        } else {
            (start, Look::whole(actor.goes).unseen())
        };

        Some(Gone {
            placed: self.cast.placed[before.pieces.clone()]
                .iter()
                .filter(|placed| {
                    placed.piece == Piece::Picture
                        || placed.piece == Piece::Bar && sizes.is_uncovered
                })
                .map(|placed| Placed {
                    is_former: true,
                    ..*placed
                })
                .collect(),
            course: Course::begun(start, to, &sizes.moves.fading(sizes.fades), (now, pace))
                .seen_within(actor.stays_on_its_screen(before)),
            to,
            actor: before.clone(),
            above: Some(actor.who),
        })
    }

    fn leaf_before(
        &self,
        wished: &Motion,
        leaf: &Actor,
        cast: &Cast,
        now: Duration,
    ) -> Option<Rect> {
        if wished.style != Movement::Flow || !leaf.is_a_leaf() {
            return None;
        }

        let gives_way = |other: &Actor| other.is_a_leaf() && other.screen == leaf.screen;
        let leaving = self
            .gone
            .iter()
            .find(|gone| gives_way(&gone.actor) && !gone.course.is_over(now))
            .map(|gone| gone.shows(now));

        leaving.or_else(|| {
            self.cast
                .actors
                .iter()
                .find(|other| gives_way(other) && cast.of(other.who).is_none())
                .map(|other| other.stands().card)
        })
    }

    fn leave_the_lock(&self, wished: &Motion, now: Duration) -> Vec<Gone> {
        self.cast
            .actors
            .iter()
            .filter(|actor| actor.kind == Kind::Lock)
            .filter_map(|actor| {
                let plan = self.plan(wished, actor, Cause::Itself, Passage::Goes)?;
                let start = Start::from(actor.at_rest());

                Some(Gone {
                    actor: actor.clone(),
                    placed: self.cast.placed[actor.pieces.clone()].to_vec(),
                    course: Course::begun(start, plan.away, &plan.moves, (now, wished.pace()))
                        .seen_within(plan.within),
                    to: plan.away,
                    above: Some(actor.who),
                })
            })
            .collect()
    }

    fn lay_an_actor(&self, cast: &Cast, actor: &Actor, now: Duration, laid: &mut Vec<Laid>) {
        let pieces = &cast.placed[actor.pieces.clone()];

        match self.course_of(actor.who, now) {
            Some(course) => {
                let look = course.look(actor.at_rest(), now);

                lay_as(pieces, actor.lies, look, course.within, laid);
            }

            None => laid.extend(pieces.iter().copied().map(Laid::of)),
        }
    }

    fn lay(&self, now: Duration, cast: &Cast, indicated: Option<Laid>) -> Vec<Laid> {
        let mut laid = Vec::with_capacity(cast.placed.len());
        let gone_above = |who: Option<Who>, laid: &mut Vec<Laid>| {
            for gone in self.gone.iter().filter(|gone| gone.above == who) {
                let look = gone.course.look(gone.to, now);

                lay_as(
                    &gone.placed,
                    gone.actor.lies,
                    look,
                    gone.course.within,
                    laid,
                );
            }
        };

        let below = cast.below_which_landings_are_shown();
        let mut indicated = indicated;

        gone_above(None, &mut laid);

        for actor in &cast.actors {
            if Some(actor.who) == below {
                laid.extend(indicated.take());
            }

            self.lay_an_actor(cast, actor, now, &mut laid);
            gone_above(Some(actor.who), &mut laid);
        }

        for gone in &self.gone {
            let is_left_alone = gone.above.is_some_and(|who| cast.of(who).is_none());

            if is_left_alone {
                let look = gone.course.look(gone.to, now);

                lay_as(
                    &gone.placed,
                    gone.actor.lies,
                    look,
                    gone.course.within,
                    &mut laid,
                );
            }
        }

        laid
    }

    pub(super) fn is_still(&self) -> bool {
        self.wished.is_some_and(|wished| !wished.is_on)
    }
}

impl Shell {
    pub fn moves_as(&mut self, wished: Motion) {
        self.moving.is_as(wished);
    }

    pub(super) fn set_in_motion(&mut self) {
        const FOLLOWS_WITHIN: Duration = Duration::from_millis(400);

        let Some(wished) = self.moving.wished.filter(|wished| wished.is_on) else {
            self.moving = Moving {
                wished: self.moving.wished,
                ..Moving::default()
            };
            return;
        };
        let mut cast = self.cast();

        let placed_by_their_programs = mem::take(&mut self.x11.placed_by_their_programs);

        let screens: Vec<Rect> = self.screens.iter().map(|screen| screen.area).collect();
        let shown: Vec<u32> = self
            .screens
            .iter()
            .map(|screen| self.desktop.shown_on(&screen.shown.name))
            .collect();
        let (put_away, elsewhere) = self.windows_out_of_sight();
        let mut moving = mem::take(&mut self.moving);

        let goals: HashMap<WindowId, Option<Goal>> = moving
            .cast
            .windows()
            .filter(|window| put_away.contains(window))
            .chain(
                cast.windows()
                    .filter(|window| moving.put_away.contains(window)),
            )
            .map(|window| (window, self.goal_of(window)))
            .collect();

        cast.grows_as_before(&moving.cast);

        let free: Vec<Free> = self
            .screens
            .iter()
            .enumerate()
            .map(|(at, screen)| {
                let area = self.free_on(screen);

                match moving.free.get(at) {
                    Some(before) if before.area == area => *before,

                    before => Free {
                        area,
                        since: before.map(|_| self.now),
                    },
                }
            })
            .collect();

        let stage = Stage {
            begins: self
                .screens
                .iter()
                .map(|screen| (screen.area, self.begins_on(screen)))
                .collect(),
            made_room: screens
                .iter()
                .zip(&free)
                .filter(|(_, free)| {
                    free.since
                        .is_some_and(|since| self.now.saturating_sub(since) < FOLLOWS_WITHIN)
                })
                .map(|(screen, _)| *screen)
                .collect(),
            turned: screens
                .iter()
                .zip(shown.iter().zip(&moving.shown))
                .filter(|(_, (now, before))| now != before)
                .map(|(screen, (now, before))| (*screen, now < before))
                .collect(),
            put_away: &put_away,
            elsewhere: &elsewhere,
            goals: &goals,
        };

        if self.overview.is_some() || self.is_locked() || screens != moving.screens {
            moving.comes_to_rest();
        } else if moving.was_locked {
            moving.gone = moving.leave_the_lock(&wished, self.begins_now());
        } else {
            moving.follow(&wished, &cast, &stage);
        }

        moving.put_away.retain(|window| put_away.contains(window));
        moving.put_away.extend(&put_away);
        moving.there_at_once.clear();
        moving.put_back.clear();
        moving.shown = shown;
        moving.screens = screens;
        moving.free = free;
        moving.was_locked = self.is_locked();
        cast.stand_still(|window| {
            placed_by_their_programs.contains(&window) && !self.is_led_by_hand(window)
        });
        moving.cast = cast;
        self.moving = moving;
    }

    fn windows_out_of_sight(&self) -> (HashSet<WindowId>, HashSet<WindowId>) {
        let hidden = self
            .toplevels
            .keys()
            .filter_map(|window| self.desktop.window(*window));
        let (put_away, others): (Vec<&Window>, Vec<&Window>) = hidden.partition(|window| {
            window.is_minimized
                || window.parent.is_some()
                    && self
                        .desktop
                        .window(self.desktop.head_of(window.id))
                        .is_some_and(|head| head.is_minimized)
        });
        let elsewhere = others
            .into_iter()
            .filter(|window| !self.desktop.is_here(window.id));

        (
            put_away.into_iter().map(|window| window.id).collect(),
            elsewhere.map(|window| window.id).collect(),
        )
    }

    pub(super) fn keep_moving(&mut self) {
        let is_moving = self.moving.is_going_on(self.now)
            || self.is_the_landing_moving()
            || self.is_what_is_carried_fading()
            || self.is_an_unused_one_fading()
            || self.is_a_veil_fading()
            || self.is_a_film_frame_fading()
            || self.is_flashing()
            || self.is_anything_paling();

        if is_moving || self.moving.was_moving {
            self.stale.join(Stale::Everywhere);
        }

        if !self.moving.is_going_on(self.now) {
            self.moving.comes_to_rest();
        }

        self.forget_the_veils_that_are_gone();
        self.give_the_panels_their_place();
        self.forget_the_landing_once_unseen();
        self.forget_the_film_frames_once_unseen();
        self.forget_the_flash_once_over();

        self.moving.was_moving = is_moving;
    }

    pub fn still_shows_the_former(&self, surface: SurfaceId) -> bool {
        self.moving.still_shows_the_former(surface)
    }

    pub(super) fn is_something_moving_on(&self, screen: Rect) -> bool {
        self.moving.moves_on(screen, self.now)
    }

    pub(super) fn laid_as_it_moves(&self) -> Vec<Laid> {
        let cast = self.cast();

        let indicated = self.landing_as_it_is_seen();

        let is_in_motion = self.moving.is_going_on(self.now) || indicated.is_some();

        if is_in_motion && !self.is_locked() {
            self.moving.lay(self.seen_at(), &cast, indicated)
        } else {
            cast.placed.into_iter().map(Laid::of).collect()
        }
    }
}

impl Stage<'_> {
    fn begins_on(&self, screen: Rect) -> Duration {
        self.begins
            .iter()
            .find(|(known, _)| *known == screen)
            .or(self.begins.first())
            .map(|(_, begins)| *begins)
            .unwrap_or_default()
    }

    fn turned_on(&self, screen: Rect) -> Option<bool> {
        self.turned
            .iter()
            .find(|(turned, _)| *turned == screen)
            .map(|(_, is_backwards)| *is_backwards)
    }

    fn put_away(&self, who: Who) -> Cause {
        Cause::PutAway(match who {
            Who::Window(window) => self.goals.get(&window).copied().flatten(),
            Who::Of(_) => None,
        })
    }
}

fn plan_of_ones_own(
    wished: &Motion,
    actor: &Actor,
    cause: Cause,
    passage: Passage,
) -> Option<Plan> {
    let (way, lasts, easing) = way(wished, actor, cause, passage)?;
    let by = |curve: Curve| By::Curve { lasts, curve };

    let chosen = by(Curve::Chosen(easing, wished.curve));

    let moves = match (cause, passage) {
        (Cause::PutAway(Some(_)), Passage::Comes) => {
            Moves::by(chosen_or(easing, chosen, by(Curve::OutOfTheButton)))
                .fading(by(Curve::ShowsEarly))
        }

        (Cause::PutAway(Some(_)), Passage::Goes) => {
            Moves::by(chosen_or(easing, chosen, by(Curve::IntoTheButton)))
                .fading(by(Curve::FadesLate))
        }

        _ => Moves::by(chosen),
    };
    let plan = Plan::of(actor.aside(way), moves);

    Some(match cause {
        Cause::AnotherDesk { .. } => plan.within(actor.screen),
        _ => plan,
    })
}

fn chosen_or(easing: Easing, chosen: By, usual: By) -> By {
    if easing == Easing::EaseOut {
        usual
    } else {
        chosen
    }
}

fn way(
    wished: &Motion,
    actor: &Actor,
    cause: Cause,
    passage: Passage,
) -> Option<(Way, Duration, Easing)> {
    const OF_THE_GROUND: u32 = 400;

    let comes = |comes: Comes| match comes {
        Comes::Growing => Some(Way::Grows),
        Comes::Rising => Some(Way::Rises),
        Comes::Fading => Some(Way::Fades),
        Comes::AtOnce => None,
    };
    let crosses = |crosses: Crosses, by: Point| match crosses {
        Crosses::Sliding => Some(Way::From(by)),
        Crosses::Fading => Some(Way::Fades),
        Crosses::AtOnce => None,
    };
    let goes = matches!(passage, Passage::Goes);

    let as_it_passes =
        |opens: Comes, closes: Option<Comes>| comes(closes.filter(|_| goes).unwrap_or(opens));
    let lasts_as_it_passes = |opens: u32, closes: Option<u32>| {
        if goes {
            Motion::closing(opens, closes)
        } else {
            opens
        }
    };

    let of_a_window = || {
        (
            as_it_passes(wished.windows, wished.windows_close),
            lasts_as_it_passes(wished.windows_last, wished.windows_close_last),
            wished.windows_curve,
        )
    };
    let notices_last = lasts_as_it_passes(wished.notices_last, wished.notices_close_last);

    let Size { width, height } = actor.goes.size;

    let (way, lasts, easing) = match (actor.kind, cause) {
        (Kind::Window { .. }, Cause::AnotherDesk { is_backwards }) => {
            let wide = actor.screen.size.width;
            let by = Point {
                x: if is_backwards { -wide } else { wide },
                y: 0,
            };

            (
                crosses(wished.desktops, by),
                wished.desktops_last,
                wished.desktops_curve,
            )
        }

        (Kind::Window { .. }, Cause::PutAway(None)) => (
            comes(wished.windows).map(|_| Way::Grows),
            lasts_as_it_passes(wished.windows_last, None),
            wished.windows_curve,
        ),

        (Kind::Window { .. }, Cause::PutAway(Some(goal))) => (
            comes(wished.windows).map(|_| Way::Into(goal.put_into(actor))),
            wished.windows_last.min(Motion::LONGEST) * 3 / 2,
            wished.windows_curve,
        ),

        (Kind::Window { .. }, Cause::Itself) => of_a_window(),
        (Kind::Menu { .. }, _) => (
            as_it_passes(wished.menus, wished.menus_close),
            lasts_as_it_passes(wished.menus_last, wished.menus_close_last),
            wished.menus_curve,
        ),

        (Kind::At(edge), _) => {
            let by = match edge {
                Edge::Left => Point { x: -width, y: 0 },
                Edge::Right => Point { x: width, y: 0 },
                Edge::Top => Point { x: 0, y: -height },
                Edge::Bottom => Point { x: 0, y: height },
            };

            (
                crosses(
                    wished
                        .notices_close
                        .filter(|_| goes)
                        .unwrap_or(wished.notices),
                    by,
                ),
                notices_last,
                wished.notices_curve,
            )
        }

        (Kind::Level, _) => (
            as_it_passes(wished.menus, wished.menus_close),
            notices_last,
            wished.notices_curve,
        ),
        (Kind::Ground, _) => (
            Some(Way::Fades),
            lasts_as_it_passes(OF_THE_GROUND, None),
            Easing::EaseOut,
        ),
        (Kind::Question, _) => of_a_window(),
        (Kind::Lock, _) => (
            Some(Way::Fades),
            lasts_as_it_passes(wished.windows_last, None),
            Easing::EaseOut,
        ),
        (Kind::Cover | Kind::Carried | Kind::AtTheText, _) => (None, 0, Easing::EaseOut),
    };
    let lasts = wished.lasts(lasts);

    way.filter(|_| lasts > Duration::ZERO)
        .map(|way| (way, lasts, easing))
}

const fn middle_of(area: Rect) -> Point {
    Point {
        x: area.origin.x + area.size.width / 2,
        y: area.origin.y + area.size.height / 2,
    }
}

fn nearest_edge(area: Rect, screen: Rect) -> Edge {
    let Point { x, y } = middle_of(area);

    [
        (Edge::Bottom, screen.bottom() - y),
        (Edge::Top, y - screen.origin.y),
        (Edge::Left, x - screen.origin.x),
        (Edge::Right, screen.right() - x),
    ]
    .into_iter()
    .min_by_key(|(_, away)| *away)
    .map_or(Edge::Bottom, |(edge, _)| edge)
}

fn within_the_button(button: Rect, window: Size) -> Rect {
    const LONGER_THAN_AN_ICON: i32 = 2;
    const OF_THE_BUTTON: f64 = 0.7;

    let Size { width, height } = button.size;

    let short = width.min(height);

    let across = if width > LONGER_THAN_AN_ICON * height {
        short / 2
    } else {
        width / 2
    };
    let share =
        f64::from(short) * OF_THE_BUTTON / f64::from(window.width.max(window.height).max(1));
    let length = |length: i32| ((f64::from(length) * share).round() as i32).max(1);
    let (wide, tall) = (length(window.width), length(window.height));

    Rect::new(
        button.origin.x + across - wide / 2,
        button.origin.y + height / 2 - tall / 2,
        wide,
        tall,
    )
}

fn uncovered(placed: Placed, shown: Rect) -> Option<Placed> {
    const CORNER: f32 = 12.0;

    let cut = |round: Round| Round {
        area: round.area.shared_with(&shown).unwrap_or_default(),
        ..round
    };

    match (placed.piece, placed.round) {
        (Piece::Bar | Piece::Crown | Piece::Handle, _) => clipped(placed, shown),

        (Piece::Picture, round) => {
            let round = round.map_or(
                Round {
                    area: shown,
                    corner: CORNER,
                },
                cut,
            );

            clipped(
                Placed {
                    round: Some(round),
                    ..placed
                },
                shown,
            )
        }

        (
            Piece::Line
            | Piece::Seam
            | Piece::Ring
            | Piece::Shade
            | Piece::Empty
            | Piece::Veil
            | Piece::Shadow,
            round,
        ) => {
            let whole = round?;
            let rest = cut(whole);
            let around = (placed.area.size.width - whole.area.size.width) / 2;

            (!rest.area.is_empty()).then_some(Placed {
                area: rest.area.inset(-around),
                round: Some(rest),
                ..placed
            })
        }
    }
}

fn lay_as(pieces: &[Placed], lies: Rect, look: Look, within: Option<Rect>, laid: &mut Vec<Laid>) {
    let shown = look.cut.shows_of(look.area);

    laid.extend(
        pieces
            .iter()
            .map(|placed| Placed {
                opacity: placed.opacity * look.is_seen_by(),
                ..placed.carried(lies, look.area)
            })
            .filter_map(|placed| match shown {
                Some(shown) => uncovered(placed, shown),
                None => Some(placed),
            })
            .filter_map(|placed| match within {
                Some(within) => clipped(placed, within),
                None => Some(placed),
            })
            .map(Laid::of),
    );
}
