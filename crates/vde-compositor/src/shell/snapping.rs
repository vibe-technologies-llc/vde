use std::time::Duration;

use vde_core::{Edge, Point, Rect};
use vde_wm::{Placement, Span, Spot, Step, Tile, WindowId};

use super::{
    Fill, Laid, Plate, Shell,
    screens::Screen,
    seat::Grab,
    springs::{Course, Look, Moves, Start},
    styles::{self, Landed},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    screen: String,
    placement: Placement,
    spot: Option<Spot>,
    pub(super) area: Rect,
}

#[derive(Clone, Copy, Debug)]
pub struct Hovering {
    at: Point,
    since: Duration,
    is_indicated: bool,
    pulled_off: Option<Placement>,
}

#[derive(Clone, Copy, Debug)]
pub struct Indicator {
    course: Course,
    to: Look,
}

impl Shell {
    pub fn step_the_focused(&mut self, toward: Edge) {
        let Some(window) = self.head_that_is_used() else {
            return;
        };
        let Some(known) = self.desktop.window(window).copied() else {
            return;
        };
        let is_arranged = self
            .desktop
            .home_of(&known)
            .is_some_and(|(screen, desk)| self.arranges_on(&screen, desk));

        match known.placement {
            Placement::Maximized if is_arranged && toward != Edge::Top => {
                self.put(window, Placement::Floating);
                return;
            }

            Placement::Floating | Placement::Arranged if is_arranged => {
                self.go_to_the_window_beside(window, known.floating, toward);
                return;
            }

            _ => {}
        }

        match known.placement.stepped(toward) {
            Step::Stay => {}
            Step::Minimize => self.minimize(window),

            Step::Put(placement) => {
                let screen = self.screen_below(known.floating).map(name_of);

                self.put_there(window, screen, placement);
            }

            Step::PutBeyond(placement) => {
                if let Some(screen) = self.screen_beyond(known.floating, toward).map(name_of) {
                    self.put_there(window, Some(screen), placement);
                }
            }
        }
    }

    fn go_to_the_window_beside(&mut self, window: WindowId, floating: Rect, toward: Edge) {
        let beyond = || {
            self.screen_beyond(floating, toward)
                .and_then(|screen| self.window_used_last_on(screen))
        };

        if let Some(beside) = self.window_beside(window, toward).or_else(beyond) {
            self.bring(beside);
        }
    }

    pub fn send_the_focused(&mut self, toward: Edge) {
        let Some(window) = self.head_that_is_used() else {
            return;
        };
        let Some(known) = self.desktop.window(window).copied() else {
            return;
        };

        let beside = (known.placement == Placement::Arranged)
            .then(|| self.window_beside(window, toward))
            .flatten();

        if let Some(beside) = beside {
            self.exchange_with(window, beside);
        } else if let Some(screen) = self.screen_beyond(known.floating, toward).map(name_of) {
            self.goes_over_to(window, screen, known.placement);
        }
    }

    fn goes_over_to(&mut self, window: WindowId, screen: String, placement: Placement) {
        let was_arranged = self.may_be_arranged(window);

        self.put_there(window, Some(screen), placement);
        self.settles_where_it_came(window, was_arranged);
    }

    pub(super) fn tile(&mut self, window: WindowId, tile: Tile) {
        let screen = self
            .desktop
            .window(window)
            .and_then(|known| self.screen_below(known.floating))
            .map(name_of);

        self.put_there(window, screen, Placement::Tiled(tile));
        self.bring(window);
    }

    pub(super) fn move_to(&mut self, window: WindowId, screen: String) {
        if let Some(placement) = self.desktop.window(window).map(|known| known.placement) {
            self.goes_over_to(window, screen, placement);
            self.bring(window);
        }
    }

    pub(super) fn is_the_landing_moving(&self) -> bool {
        self.indicator
            .is_some_and(|indicator| !indicator.course.is_over(self.now))
    }

    pub(super) fn forget_the_landing_once_unseen(&mut self) {
        let now = self.now;

        self.indicator
            .take_if(|indicator| indicator.course.is_over(now) && indicator.to.opacity <= 0.0);
    }

    pub(super) fn landing_as_it_is_seen(&self) -> Option<Laid> {
        let indicator = self.indicator?;
        let look = indicator.course.look(indicator.to, self.seen_at());

        Some(Laid::Plate(Plate {
            area: look.area,
            fill: Fill::Landing,
            opacity: look.opacity,
        }))
    }

    fn indicate(&mut self, from: Look, to: Look, moves: &Moves) {
        let now = self.begins_now();
        let start = self.indicator.map_or_else(
            || Start::from(from),
            |indicator| indicator.course.turned(indicator.to, now),
        );

        self.indicator = Some(Indicator {
            course: Course::begun(start, to, moves, (now, self.moving.wished().pace())),
            to,
        });
        self.is_stale = true;
    }

    pub(super) fn is_pulled_off(&mut self, placement: Placement, at: Point) {
        self.hovering = Some(Hovering {
            at,
            since: self.now,
            is_indicated: false,
            pulled_off: (placement != Placement::Arranged).then_some(placement),
        });
    }

    pub(super) fn indicates_where_it_lands_at(&self) -> Option<Duration> {
        const SLOWS_DOWN_FOR: Duration = Duration::from_millis(90);

        self.landing.as_ref()?;
        self.hovering
            .filter(|hovering| !hovering.is_indicated && hovering.pulled_off.is_none())
            .map(|hovering| hovering.since + SLOWS_DOWN_FOR)
    }

    pub(super) fn indicate_where_it_lands_when_due(&mut self) {
        let is_due = self
            .indicates_where_it_lands_at()
            .is_some_and(|due| due <= self.now);

        if is_due
            && let Some(hovering) = &mut self.hovering
            && let Some(area) = self.landing.as_ref().map(|landing| landing.area)
        {
            hovering.is_indicated = true;
            self.indicate_the_landing(area);
        }
    }

    fn indicate_the_landing(&mut self, area: Rect) {
        let wished = self.moving.wished();
        let before = self.before_it_is_indicated(area);

        self.indicate(before, Look::whole(area), &styles::indicates(&wished));
    }

    fn before_it_is_indicated(&self, landing: Rect) -> Look {
        let screen = self
            .screen_below(landing)
            .map_or(landing, |screen| screen.area);
        let lies = match self.grabs() {
            Some(Grab::Moves { window, .. }) => self.desktop.window(window),
            _ => None,
        }
        .map(|known| self.area_of_window(known))
        .unwrap_or_default();

        styles::before_it_is_indicated(self.moving.wished().style, lies, landing, screen)
    }

    pub(super) fn stop_indicating(&mut self, landed: Landed) {
        self.hovering = None;

        if let Some(indicator) = self.indicator {
            let to = indicator.to.unseen();

            self.indicate(
                to,
                to,
                &styles::stops_indicating(&self.moving.wished(), landed),
            );
        }
    }

    pub(super) fn look_where_it_lands(&mut self, window: WindowId, at: Point) {
        let landing = self.screen_in_use().and_then(|screen| {
            let name = &screen.shown.name;
            let desk = self.desktop.shown_on(name);

            if self.may_be_dropped_into(window, name, desk) {
                return self.landing_in_the_tree(window, at, screen, desk);
            }

            let placement = Placement::beside(at, screen.area)?;
            let (_, split) = self.split_with(window, placement, screen);

            let area = placement.area(screen.area, self.free_on(screen), split)?;

            self.fits(window, area).then(|| Landing {
                screen: name_of(screen),
                placement,
                spot: None,
                area,
            })
        });

        let hovering = self.hovers_at(at, landing.as_ref());

        if landing == self.landing {
            return;
        }

        match (&landing, &self.landing) {
            (Some(landing), _) if hovering.is_indicated => self.indicate_the_landing(landing.area),

            (None, Some(left)) => {
                let away = self.before_it_is_indicated(left.area);

                if self.indicator.is_some() {
                    self.indicate(
                        away,
                        away.unseen(),
                        &styles::stops_indicating(&self.moving.wished(), Landed::Elsewhere),
                    );
                }
            }

            _ => {}
        }

        self.landing = landing;
    }

    fn hovers_at(&mut self, at: Point, landing: Option<&Landing>) -> Hovering {
        const A_STEP: i32 = 12;

        let anew = Hovering {
            at,
            since: self.now,
            is_indicated: false,
            pulled_off: None,
        };
        let before = self.hovering.unwrap_or(anew);

        let has_moved_on = (at.x - before.at.x).abs() + (at.y - before.at.y).abs() > A_STEP
            || self.landing.is_none();

        let hovering = Hovering {
            pulled_off: before
                .pulled_off
                .filter(|off| landing.is_some_and(|landing| landing.placement == *off)),
            is_indicated: before.is_indicated && landing.is_some(),
            ..if has_moved_on { anew } else { before }
        };

        self.hovering = Some(hovering);
        hovering
    }

    fn landing_in_the_tree(
        &self,
        window: WindowId,
        at: Point,
        screen: &Screen,
        desk: u32,
    ) -> Option<Landing> {
        let free = self.free_on(screen);
        let home = (screen.shown.name.as_str(), desk);
        let is_from_a_tree = matches!(
            self.grabs(),
            Some(Grab::Moves {
                is_from_a_tree: true,
                ..
            })
        );
        let within = Point {
            x: at.x.min(free.right() - 1).max(free.origin.x),
            y: at.y.min(free.bottom() - 1).max(free.origin.y),
        };

        let spot = match Placement::beside(at, screen.area) {
            Some(Placement::Tiled(tile)) => Spot::Along(if tile.across == Span::Second {
                Edge::Right
            } else {
                Edge::Left
            }),

            Some(placement) => {
                return Some(Landing {
                    screen: name_of(screen),
                    placement,
                    spot: None,
                    area: free,
                });
            }

            None if is_from_a_tree => self.desktop.spot_at(within, window, home, free),
            None => return None,
        };

        Some(Landing {
            screen: name_of(screen),
            placement: Placement::Arranged,
            spot: Some(spot),
            area: self.desktop.area_at_the_spot(spot, window, home, free),
        })
    }

    pub(super) fn land(&mut self, window: WindowId, from: Point) {
        let Some(Landing {
            screen,
            placement,
            spot,
            ..
        }) = self.landing.take()
        else {
            return;
        };

        self.stop_indicating(Landed::There);

        if let Some(known) = self.desktop.window(window).copied() {
            self.desktop.lies_at(
                window,
                Rect {
                    origin: from,
                    ..known.floating
                },
            );
        }

        if let Some(spot) = spot {
            self.put_there(window, Some(screen), Placement::Floating);
            self.desktop.takes_the_spot(window, spot);
            self.put(window, placement);
        } else {
            self.put_there(window, Some(screen), placement);
        }
    }

    pub(super) fn put_there(
        &mut self,
        window: WindowId,
        screen: Option<String>,
        placement: Placement,
    ) {
        let Some(screen) =
            screen.and_then(|name| self.screens.iter().find(|known| known.shown.name == name))
        else {
            return;
        };

        let (home, free, name) = (screen.area, self.free_on(screen), screen.shown.name.clone());
        let (desk, split) = self.split_with(window, placement, screen);

        let fits = placement
            .area(home, free, split)
            .is_none_or(|area| self.fits(window, area));
        let Some(known) = self.desktop.window(window).copied().filter(|_| fits) else {
            return;
        };
        let is_there = self
            .screen_below(known.floating)
            .is_some_and(|screen| screen.area == home);

        if !is_there {
            let place = self.desktop.place_for(known.floating.size, free);

            self.desktop.lies_at(window, place);
            self.is_stale = true;
        }

        if matches!(placement, Placement::Tiled(_)) {
            self.desktop.is_split(&name, desk, split);
        }

        self.put(window, placement);
    }

    fn fits(&self, window: WindowId, area: Rect) -> bool {
        self.toplevels
            .get(&window)
            .is_some_and(|toplevel| toplevel.bounded(area.size) == area.size)
    }

    pub(super) fn head_that_is_used(&self) -> Option<WindowId> {
        self.desktop
            .focused()
            .map(|window| self.desktop.head_of(window.id))
    }

    fn screen_beyond(&self, floating: Rect, toward: Edge) -> Option<&Screen> {
        let here = self.screen_below(floating)?.area;
        let away = |area: Rect| match toward {
            Edge::Left => here.origin.x - area.right(),
            Edge::Right => area.origin.x - here.right(),
            Edge::Top => here.origin.y - area.bottom(),
            Edge::Bottom => area.origin.y - here.bottom(),
        };
        let aside = |area: Rect| match toward {
            Edge::Left | Edge::Right => (here.origin.y - area.origin.y).abs(),
            Edge::Top | Edge::Bottom => (here.origin.x - area.origin.x).abs(),
        };

        self.screens
            .iter()
            .filter(|screen| away(screen.area) >= 0)
            .min_by_key(|screen| (away(screen.area), aside(screen.area)))
    }
}

fn name_of(screen: &Screen) -> String {
    screen.shown.name.clone()
}
