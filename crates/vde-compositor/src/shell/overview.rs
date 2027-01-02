use std::{collections::HashMap, time::Duration};

use vde_core::{Edge, Point, Rect, Size};
use vde_wm::{Placement, Window, WindowId, spread};

use super::{
    Piece, Placed, Round, Shell, Subject,
    parts::Layer,
    screens::Screen,
    seat::LEFT,
    springs::{By, Run},
    styles,
    surface::SurfaceId,
    switching::whole_notches,
};

pub const CORNER_OF_A_DESK: i32 = 7;
pub const CORNER_FROM_ABOVE: i32 = 10;
pub const RING: i32 = 2;
pub const SIDE_OF_AN_ICON: i32 = 20;

const FROM_A_WINDOW_TO_ITS_TITLE: i32 = 10;
const TITLE_OF_A_WINDOW: i32 = 20;
const BELOW_A_WINDOW: i32 = FROM_A_WINDOW_TO_ITS_TITLE + TITLE_OF_A_WINDOW;
const FROM_A_DESK_TO_ITS_NAME: i32 = 8;
const NAME_OF_A_DESK: i32 = 16;
const MIDDLE: u16 = 0x112;
const RIGHT: u16 = 0x111;
const ESCAPE: u16 = 1;
const ENTER: u16 = 28;
const SPACE: u16 = 57;
const TAB: u16 = 15;
const DELETE: u16 = 111;
const ARROWS: [(u16, Edge); 4] = [
    (105, Edge::Left),
    (106, Edge::Right),
    (103, Edge::Top),
    (108, Edge::Bottom),
];

pub type SeenFromAbove = (Vec<(WindowId, Rect, bool)>, Option<WindowId>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Desk,
    AroundADesk { is_marked: bool },
    NameOfADesk { desk: u32, is_shown: bool },
    AnotherDesk { is_pointed: bool },
    NameOfAnotherDesk,
    NoWindows,
    Switcher,
    Press,
    AroundTheChosen,
    Title(SurfaceId),
    Close { is_pointed: bool },
    Landing,
    AroundAFilm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pub area: Rect,
    pub fill: Fill,
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Laid {
    Picture(Box<Placed>),
    Plate(Plate),
}

#[derive(Debug)]
pub struct Overview {
    turning: Run,
    by: By,
    pace: f64,
    is_closing: bool,
    was_moving: bool,
    pub(super) chosen: Option<WindowId>,
    is_close_pointed: bool,
    desk_pointed: Option<OfTheDesks>,
    scrolled_by: f64,
    pressed: Option<Pressed>,
    went: HashMap<WindowId, Rect>,
    glides: HashMap<WindowId, Glide>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OfTheDesks {
    Desk(u32),
    Another,
}

#[derive(Clone, Copy, Debug)]
struct Glide {
    from: Rect,
    run: Run,
}

#[derive(Clone, Copy, Debug)]
struct Pressed {
    window: WindowId,
    from: Point,
    is_carried: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    window: WindowId,
    lies: Rect,
    goes: Rect,
    is_put_away: bool,
    is_carried: bool,
}

impl Laid {
    pub(super) fn of(placed: Placed) -> Self {
        Self::Picture(Box::new(placed))
    }
}

impl Overview {
    fn opened_at(now: Duration, by: By, pace: f64) -> Self {
        Self {
            turning: Run::begun(0.0, 1.0, by, (now, pace)),
            by,
            pace,
            is_closing: false,
            was_moving: true,
            chosen: None,
            is_close_pointed: false,
            desk_pointed: None,
            scrolled_by: 0.0,
            pressed: None,
            went: HashMap::new(),
            glides: HashMap::new(),
        }
    }

    fn is_turning(&self, now: Duration) -> bool {
        !self.turning.is_over(now)
    }

    fn is_moving(&self, now: Duration) -> bool {
        self.is_turning(now) || !self.glides.is_empty()
    }

    fn share(&self, now: Duration) -> f64 {
        self.turning.at(now)
    }

    fn seen_at(&self, window: WindowId, goes: Rect, now: Duration) -> Rect {
        self.glides
            .get(&window)
            .map_or(goes, |glide| between(glide.from, goes, glide.run.at(now)))
    }

    fn glides_to(&mut self, spots: &[Spot], now: Duration) {
        let mut went = HashMap::new();

        for spot in spots {
            let before = self
                .went
                .get(&spot.window)
                .filter(|before| **before != spot.goes);

            if spot.is_carried {
                self.glides.remove(&spot.window);
            } else if let Some(before) = before {
                let from = self.seen_at(spot.window, *before, now);

                self.glides.insert(
                    spot.window,
                    Glide {
                        from,
                        run: Run::begun(0.0, 1.0, self.by, (now, self.pace)),
                    },
                );
            }

            went.insert(spot.window, spot.goes);
        }

        self.went = went;
        self.glides
            .retain(|window, glide| self.went.contains_key(window) && !glide.run.is_over(now));
    }

    fn turns_back(&mut self, now: Duration) {
        self.is_closing = !self.is_closing;
        self.turning = self
            .turning
            .turned(if self.is_closing { 0.0 } else { 1.0 }, self.by, now);
        self.was_moving = true;
        self.pressed = None;
    }
}

impl Shell {
    pub fn show_all_windows_or_not(&mut self) {
        if self.is_seen_from_above() {
            self.leave_the_overview();
        } else if !self.is_locked() {
            self.open_the_overview();
        }
    }

    pub(super) fn open_the_overview(&mut self) {
        self.stop_switching(false);
        self.close_the_overlay();
        self.dismiss_menus();
        self.let_go_of_the_pointer();

        let now = self.begins_now();

        match &mut self.overview {
            Some(overview) if overview.is_closing => overview.turns_back(now),
            Some(_) => return,

            None => {
                let wished = self.moving.wished();

                self.overview = Some(Overview::opened_at(
                    now,
                    styles::spreads(&wished),
                    wished.pace(),
                ));
            }
        }

        self.is_stale = true;
        self.ask_for_icons();
        self.focus();
        self.look_below_the_pointer(0);
        self.point_from_above();
        self.look_who_is_seen();
    }

    pub(super) fn leave_the_overview(&mut self) {
        let now = self.begins_now();

        if let Some(overview) = self
            .overview
            .as_mut()
            .filter(|overview| !overview.is_closing)
        {
            overview.turns_back(now);
            self.is_stale = true;
            self.focus();
            self.look_below_the_pointer(0);
        }
    }

    pub(super) fn is_seen_from_above(&self) -> bool {
        self.overview
            .as_ref()
            .is_some_and(|overview| !overview.is_closing)
    }

    pub(super) fn move_the_overview(&mut self) {
        let spots: Vec<Spot> = if self.overview.is_some() {
            self.all_spots().collect()
        } else {
            return;
        };
        let begins = self.begins_now();
        let Some(overview) = &mut self.overview else {
            return;
        };

        overview.glides_to(&spots, begins);

        let is_moving = overview.is_moving(self.now);

        self.is_stale |= is_moving || overview.was_moving;
        overview.was_moving = is_moving;

        if overview.is_closing && !overview.is_turning(self.now) {
            self.overview = None;
            self.look_who_is_seen();
        }
    }

    fn windows_on(&self, screen: &Screen) -> Vec<(&Window, Rect)> {
        self.desktop
            .all_here()
            .filter(|window| self.toplevels.contains_key(&window.id))
            .map(|window| (window, self.area_of_window(window)))
            .filter(|(window, _)| self.is_on(window, screen))
            .collect()
    }

    fn is_on(&self, window: &Window, screen: &Screen) -> bool {
        self.screen_below(window.floating)
            .is_some_and(|below| below.shown.name == screen.shown.name)
    }

    fn room_for_windows(&self, screen: &Screen) -> Rect {
        const ASIDE: i32 = 48;
        const BELOW_THE_NAMES: i32 = 30;
        const FROM_THE_FOOT: i32 = 8;

        let free = self.free_on(screen);
        let top = self
            .desks_from_above(screen)
            .first()
            .map_or(free.origin.y, |(_, area)| {
                name_below(*area).bottom() + BELOW_THE_NAMES
            });

        Rect::new(
            free.origin.x + ASIDE,
            top,
            (free.size.width - 2 * ASIDE).max(1),
            free.bottom()
                .saturating_sub(top)
                .saturating_sub(BELOW_A_WINDOW + FROM_THE_FOOT)
                .max(1),
        )
    }

    fn desks_from_above(&self, screen: &Screen) -> Vec<(OfTheDesks, Rect)> {
        const OF_A_HUNDRED: i32 = 11;
        const FROM_THE_EDGE: i32 = 20;
        const BETWEEN: i32 = 16;

        let free = self.free_on(screen);
        let whole = screen.area.size;
        let count = self.desktop.desks();
        let has_another = count < vde_config::Desks::MOST;

        let gaps = BETWEEN * (count as i32 - 1 + i32::from(has_another));
        let room = (free.size.width - 2 * FROM_THE_EDGE - gaps).max(1);
        let parts = i64::from(count) * i64::from(whole.width)
            + i64::from(if has_another { whole.height } else { 0 });

        let most = (i64::from(room) * i64::from(whole.width) / parts.max(1)) as i32;

        let width = (whole.width * OF_A_HUNDRED / 100).clamp(1, most.max(1));
        let height = (width * whole.height / whole.width.max(1)).max(1);
        let another = has_another.then_some((OfTheDesks::Another, height));

        let widths = (0..count)
            .map(|desk| (OfTheDesks::Desk(desk), width))
            .chain(another);
        let wide = width * count as i32 + another.map_or(0, |(_, width)| width) + gaps;

        let mut left = free.origin.x + (free.size.width - wide) / 2;

        widths
            .map(|(which, width)| {
                let area = Rect::new(left, free.origin.y + FROM_THE_EDGE, width, height);

                left += width + BETWEEN;
                (which, area)
            })
            .collect()
    }

    fn spots_on(&self, screen: &Screen) -> Vec<Spot> {
        const BETWEEN: Size = Size {
            width: 30,
            height: 24 + BELOW_A_WINDOW,
        };

        let windows = self.windows_on(screen);
        let areas: Vec<Rect> = windows.iter().map(|(_, area)| *area).collect();
        let put = spread(&areas, self.room_for_windows(screen), BETWEEN);

        windows
            .into_iter()
            .zip(put)
            .map(|((window, lies), goes)| {
                let is_carried = self.is_carried_from_above(window.id);

                Spot {
                    window: window.id,
                    lies,
                    goes: if is_carried {
                        self.below_the_pointer(goes)
                    } else {
                        goes
                    },
                    is_put_away: !self.desktop.is_seen(window),
                    is_carried,
                }
            })
            .collect()
    }

    fn all_spots(&self) -> impl DoubleEndedIterator<Item = Spot> {
        self.screens
            .iter()
            .flat_map(|screen| self.spots_on(screen))
            .collect::<Vec<Spot>>()
            .into_iter()
    }

    fn is_carried_from_above(&self, window: WindowId) -> bool {
        self.overview
            .as_ref()
            .and_then(|overview| overview.pressed)
            .is_some_and(|pressed| pressed.is_carried && pressed.window == window)
    }

    fn below_the_pointer(&self, goes: Rect) -> Rect {
        const MADE_SMALLER: i32 = 2;

        match self.pointer() {
            Some(pointer) => {
                let size = Size {
                    width: goes.size.width / MADE_SMALLER,
                    height: goes.size.height / MADE_SMALLER,
                };

                Rect {
                    origin: Point {
                        x: pointer.at.x.saturating_sub(size.width / 2),
                        y: pointer.at.y.saturating_sub(size.height / 2),
                    },
                    size,
                }
            }

            None => goes,
        }
    }

    pub fn laid(&self, subject: Subject) -> Vec<Laid> {
        let is_shown_alone = subject.is_shown_alone() || subject == Subject::Pointer;
        let Some(overview) = self
            .overview
            .as_ref()
            .filter(|_| !is_shown_alone && !self.is_locked())
        else {
            return match subject {
                Subject::AllAsItMoves | Subject::AllAtRest => {
                    let mut laid = if subject == Subject::AllAsItMoves {
                        self.laid_as_it_moves()
                    } else {
                        self.cast().placed.into_iter().map(Laid::of).collect()
                    };

                    self.lay_the_switcher(&mut laid);
                    self.lay_the_press(&mut laid);
                    laid
                }

                Subject::Window(_) | Subject::Panel(_) => {
                    self.placed_of(subject).into_iter().map(Laid::of).collect()
                }

                Subject::Pointer => Vec::new(),
            };
        };
        let share = overview.share(self.seen_at());
        let seen = share.clamp(0.0, 1.0);
        let mut laid = Vec::new();

        self.lay_parts(&[Layer::Ground, Layer::Below], darkened(seen), &mut laid);

        for screen in &self.screens {
            self.lay_the_desks(overview, screen, seen, &mut laid);

            if self.windows_on(screen).is_empty() {
                laid.push(Laid::Plate(Plate {
                    area: in_the_middle(self.room_for_windows(screen)),
                    fill: Fill::NoWindows,
                    opacity: seen as f32,
                }));
            }
        }

        let (carried, still): (Vec<Spot>, Vec<Spot>) =
            self.all_spots().partition(|spot| spot.is_carried);

        for spot in still.into_iter().chain(carried) {
            self.lay_a_window(overview, spot, share, &mut laid);
        }

        self.lay_parts(
            &[
                Layer::Edge,
                Layer::Corner,
                Layer::Above,
                Layer::Question,
                Layer::Keyboard,
            ],
            1.0,
            &mut laid,
        );
        laid
    }

    fn lay_parts(&self, layers: &[Layer], opacity: f32, laid: &mut Vec<Laid>) {
        let mut placed = Vec::new();

        for layer in layers {
            self.place_parts(*layer, &mut placed);
        }

        laid.extend(placed.into_iter().map(|placed| {
            Laid::of(Placed {
                opacity: placed.opacity * opacity,
                ..placed
            })
        }));
    }

    fn lay_the_desks(
        &self,
        overview: &Overview,
        screen: &Screen,
        share: f64,
        laid: &mut Vec<Laid>,
    ) {
        let carries = overview.pressed.is_some_and(|pressed| pressed.is_carried);

        for (which, area) in self.desks_from_above(screen) {
            let is_pointed = overview.desk_pointed == Some(which);
            let plate = |area, fill| {
                Laid::Plate(Plate {
                    area,
                    fill,
                    opacity: share as f32,
                })
            };

            let OfTheDesks::Desk(desk) = which else {
                laid.push(plate(area, Fill::AnotherDesk { is_pointed }));
                laid.push(plate(around_a_name(area), Fill::NameOfAnotherDesk));
                continue;
            };
            let is_shown = desk == self.desktop.shown_on(&screen.shown.name);
            let is_marked = is_shown || carries && is_pointed;

            laid.push(plate(area, Fill::Desk));

            let within = |placed: Placed| {
                let placed = placed.carried(screen.area, area);

                if !is_drawn_on_a_desk(&placed, area) {
                    return None;
                }

                clipped(
                    Placed {
                        opacity: placed.opacity * share as f32,
                        round: Some(rounded_on_a_desk(&placed, area)),
                        ..placed
                    },
                    area,
                )
            };
            let mut ground = Vec::new();

            self.place_parts(Layer::Ground, &mut ground);
            laid.extend(ground.into_iter().filter_map(within).map(Laid::of));

            for window in self
                .desktop
                .on_the_desk(desk)
                .filter(|window| self.is_on(window, screen))
            {
                laid.extend(
                    self.pictures_of(window)
                        .into_iter()
                        .filter_map(within)
                        .map(Laid::of),
                );
            }

            laid.push(plate(
                area.inset(if is_marked { -RING } else { -1 }),
                Fill::AroundADesk { is_marked },
            ));
            laid.push(plate(
                around_a_name(area),
                Fill::NameOfADesk { desk, is_shown },
            ));
        }
    }

    fn lay_a_window(&self, overview: &Overview, spot: Spot, share: f64, laid: &mut Vec<Laid>) {
        const OF_THOSE_PUT_AWAY: f64 = 0.5;

        let (Some(window), Some(toplevel)) = (
            self.desktop.window(spot.window),
            self.toplevels.get(&spot.window),
        ) else {
            return;
        };
        let goes = overview.seen_at(spot.window, spot.goes, self.seen_at());
        let seen = share.clamp(0.0, 1.0);

        let (area, opacity) = if spot.is_put_away {
            (goes, seen * OF_THOSE_PUT_AWAY)
        } else {
            (between(spot.lies, goes, share), 1.0)
        };

        let is_chosen = overview.chosen == Some(spot.window) && !spot.is_carried;
        let plate = |area, fill| {
            Laid::Plate(Plate {
                area,
                fill,
                opacity: seen as f32,
            })
        };

        laid.extend(self.pictures_of(window).into_iter().map(|placed| {
            let placed = placed.carried(spot.lies, area);

            Laid::of(Placed {
                opacity: placed.opacity * opacity as f32,
                round: rounded_from_above(&placed, window.placement, area, seen),
                ..placed
            })
        }));

        if is_chosen || spot.is_carried {
            laid.push(plate(area.inset(-RING), Fill::AroundTheChosen));
        }

        if !spot.is_carried {
            let below = title_below(Rect {
                origin: Point {
                    x: area.origin.x + (area.size.width - spot.goes.size.width) / 2,
                    y: area.bottom() - spot.goes.size.height,
                },
                size: spot.goes.size,
            });

            laid.push(plate(below, Fill::Title(toplevel.frame)));
        }

        if is_chosen && !overview.is_closing {
            laid.push(plate(
                close_of(area),
                Fill::Close {
                    is_pointed: overview.is_close_pointed,
                },
            ));
        }
    }

    pub(super) fn pictures_of(&self, window: &Window) -> Vec<Placed> {
        let mut placed = Vec::new();

        self.place_a_window(window, &mut placed);

        placed
    }

    fn window_from_above(&self, at: Point) -> Option<WindowId> {
        self.all_spots()
            .rfind(|spot| spot.goes.holds(at) || title_below(spot.goes).holds(at))
            .map(|spot| spot.window)
    }

    fn close_from_above(&self, at: Point) -> Option<WindowId> {
        let chosen = self.overview.as_ref()?.chosen?;

        self.all_spots()
            .find(|spot| spot.window == chosen && close_of(spot.goes).holds(at))
            .map(|spot| spot.window)
    }

    fn desk_from_above(&self, at: Point) -> Option<OfTheDesks> {
        self.screens
            .iter()
            .flat_map(|screen| self.desks_from_above(screen))
            .find(|(_, area)| area.holds(at) || name_below(*area).holds(at))
            .map(|(which, _)| which)
    }

    pub(super) fn point_from_above(&mut self) {
        const CARRIED_AFTER: i32 = 8;

        let Some(at) = self.pointer().map(|pointer| pointer.at) else {
            return;
        };
        let is_free = self.seat.pointed_at.is_none();

        let closes = self.close_from_above(at).filter(|_| is_free);
        let below = closes.or_else(|| self.window_from_above(at).filter(|_| is_free));
        let desk = self.desk_from_above(at).filter(|_| is_free);
        let Some(overview) = &mut self.overview else {
            return;
        };

        self.is_stale |= overview.desk_pointed != desk;
        overview.desk_pointed = desk;

        if let Some(pressed) = &mut overview.pressed {
            let away = (at.x - pressed.from.x)
                .abs()
                .max((at.y - pressed.from.y).abs());

            pressed.is_carried |= away > CARRIED_AFTER;
            self.is_stale |= pressed.is_carried;
            return;
        }

        if below.is_some() && overview.chosen != below {
            overview.chosen = below;
            self.is_stale = true;
        }

        if overview.is_close_pointed != closes.is_some() {
            overview.is_close_pointed = closes.is_some();
            self.is_stale = true;
        }
    }

    pub(super) fn click_from_above(&mut self, code: u16, is_pressed: bool) {
        let Some(at) = self.pointer().map(|pointer| pointer.at) else {
            return;
        };
        let closes = self.close_from_above(at);
        let (window, desk) = (self.window_from_above(at), self.desk_from_above(at));
        let screen = self.name_of_the_screen_in_use();
        let Some(overview) = &mut self.overview else {
            return;
        };

        match (code, is_pressed, overview.pressed.take()) {
            (LEFT, true, _) if closes.is_some() => {
                if let Some(window) = closes {
                    self.ask_to_close(window);
                }
            }

            (LEFT, true, _) => {
                overview.pressed = window.map(|window| Pressed {
                    window,
                    from: at,
                    is_carried: false,
                });

                match desk {
                    Some(OfTheDesks::Desk(desk)) if desk != self.desktop.shown_on(&screen) => {
                        self.go_to_the_desk(desk, &screen);
                    }

                    Some(OfTheDesks::Another) => {
                        self.add_a_desk();
                    }

                    Some(OfTheDesks::Desk(_)) => {}
                    _ if window.is_none() => self.leave_the_overview(),
                    _ => {}
                }
            }

            (LEFT, false, Some(pressed)) if pressed.is_carried => {
                self.is_stale = true;

                let desk = match desk {
                    Some(OfTheDesks::Desk(desk)) => Some(desk),
                    Some(OfTheDesks::Another) => self.add_a_desk(),
                    None => None,
                };

                if let Some(desk) = desk {
                    self.drop_on_the_desk(pressed.window, desk, &screen);
                }
            }

            (LEFT, false, Some(pressed)) => self.take_from_above(pressed.window),

            (MIDDLE, true, _) => {
                if let Some(window) = window {
                    self.ask_to_close(window);
                }
            }

            (RIGHT, true, _) => {
                if let Some(window) = window {
                    self.choose_from_above(window);
                    self.show_the_menu_of_a_window_from_above(window, at);
                }
            }

            _ => {}
        }
    }

    fn show_the_menu_of_a_window_from_above(&self, window: WindowId, at: Point) {
        let head = self.desktop.head_of(window);
        let Some(lies) = self
            .desktop
            .window(head)
            .map(|head| self.area_of_window(head).origin)
        else {
            return;
        };

        self.show_the_menu_of(
            head,
            Point {
                x: at.x.saturating_sub(lies.x),
                y: at.y.saturating_sub(lies.y),
            },
        );
    }

    pub(super) fn windows_from_above(&self) -> Option<SeenFromAbove> {
        let overview = self
            .overview
            .as_ref()
            .filter(|_| self.is_seen_from_above())?;
        let windows = self
            .all_spots()
            .map(|spot| (spot.window, spot.goes, spot.is_put_away))
            .collect();

        Some((windows, overview.chosen))
    }

    pub(super) fn take_from_above(&mut self, window: WindowId) {
        self.bring(window);
        self.turns_away_from_what_waits();
        self.leave_the_overview();
    }

    pub(super) fn type_from_above(&mut self, code: u16) {
        let chosen = self
            .overview
            .as_ref()
            .and_then(|overview| overview.chosen)
            .filter(|window| self.desktop.is_here(*window));

        match (code, chosen) {
            (ESCAPE, _) => self.leave_the_overview(),
            (ENTER | SPACE, Some(window)) => self.take_from_above(window),
            (ENTER, None) => self.leave_the_overview(),
            (DELETE, Some(window)) => self.ask_to_close(window),
            (TAB, _) => self.choose_after(chosen, self.seat.is_shift_held()),

            _ => {
                let toward = ARROWS.into_iter().find(|(arrow, _)| *arrow == code);

                if let Some((_, toward)) = toward {
                    self.choose_beside(chosen, toward);
                }
            }
        }
    }

    fn choose_after(&mut self, chosen: Option<WindowId>, is_backwards: bool) {
        let spots: Vec<Spot> = self.all_spots().collect();
        let count = spots.len();

        let at = spots
            .iter()
            .position(|spot| Some(spot.window) == chosen)
            .map(|at| if is_backwards { at + count - 1 } else { at + 1 } % count)
            .unwrap_or_else(|| {
                if is_backwards {
                    count.saturating_sub(1)
                } else {
                    0
                }
            });

        if let Some(spot) = spots.get(at) {
            self.choose_from_above(spot.window);
        }
    }

    fn choose_beside(&mut self, chosen: Option<WindowId>, toward: Edge) {
        let spots: Vec<Spot> = self.all_spots().collect();
        let from = spots.iter().find(|spot| Some(spot.window) == chosen);
        let next = match from {
            None => spots.last(),

            Some(from) => spots
                .iter()
                .filter_map(|spot| Some((away_from(from.goes, spot.goes, toward)?, spot)))
                .min_by_key(|(away, _)| *away)
                .map(|(_, spot)| spot),
        };

        if let Some(next) = next {
            self.choose_from_above(next.window);
        }
    }

    fn choose_from_above(&mut self, window: WindowId) {
        if let Some(overview) = &mut self.overview {
            overview.chosen = Some(window);
            overview.is_close_pointed = false;
            self.is_stale = true;
        }
    }

    pub(super) fn scroll_the_desks(&mut self, notches: f64) {
        let Some(overview) = &mut self.overview else {
            return;
        };
        let whole = whole_notches(&mut overview.scrolled_by, notches);

        for _ in 0..whole.unsigned_abs() {
            self.step_the_desk(whole < 0, false);
        }
    }

    pub(super) fn searches_from_above(&mut self, code: u16) {
        let is_free = self.is_seen_from_above() && self.menu().is_none();

        if is_free && self.seat.writes_a_letter(code) {
            self.search();
        }
    }
}

const fn title_below(window: Rect) -> Rect {
    const ASIDE: i32 = 12;

    Rect::new(
        window.origin.x - ASIDE,
        window.bottom() + FROM_A_WINDOW_TO_ITS_TITLE,
        window.size.width + 2 * ASIDE,
        TITLE_OF_A_WINDOW,
    )
}

const fn name_below(desk: Rect) -> Rect {
    Rect::new(
        desk.origin.x,
        desk.bottom() + FROM_A_DESK_TO_ITS_NAME,
        desk.size.width,
        NAME_OF_A_DESK,
    )
}

const fn around_a_name(desk: Rect) -> Rect {
    const ROOM_FOR_ITS_SHADOW: i32 = 4;

    name_below(desk).inset(-ROOM_FOR_ITS_SHADOW)
}

const fn in_the_middle(room: Rect) -> Rect {
    const SIZE: Size = Size {
        width: 320,
        height: 66,
    };

    Rect::new(
        room.origin.x + (room.size.width - SIZE.width) / 2,
        room.origin.y + (room.size.height - SIZE.height) / 2,
        SIZE.width,
        SIZE.height,
    )
}

const fn close_of(window: Rect) -> Rect {
    const SIDE: i32 = 26;
    const INWARD: i32 = 8;

    Rect::new(
        window.right() - SIDE - INWARD,
        window.origin.y + INWARD,
        SIDE,
        SIDE,
    )
}

fn rounded_from_above(
    placed: &Placed,
    placement: Placement,
    window: Rect,
    share: f64,
) -> Option<Round> {
    let is_cut_already = placed.round.is_some_and(|round| round.corner > 0.0);

    if !is_cut_already && placement == Placement::Floating {
        return placed.round;
    }

    let before = placed.round.map_or(0.0, |round| round.corner);

    Some(Round {
        area: placed.round.map_or(window, |round| round.area),
        corner: before + (CORNER_FROM_ABOVE as f32 - before) * share as f32,
    })
}

fn is_drawn_on_a_desk(placed: &Placed, desk: Rect) -> bool {
    match (placed.piece, placed.round) {
        (Piece::Picture | Piece::Bar | Piece::Empty | Piece::Veil, _) => true,

        (Piece::Line, Some(Round { area, .. })) => {
            area.origin.x >= desk.origin.x
                && area.origin.y >= desk.origin.y
                && area.right() <= desk.right()
                && area.bottom() <= desk.bottom()
        }

        _ => false,
    }
}

fn rounded_on_a_desk(placed: &Placed, desk: Rect) -> Round {
    let corner = CORNER_OF_A_DESK as f32;

    match (placed.piece, placed.round) {
        (Piece::Picture, _) | (_, None) => Round { area: desk, corner },

        (_, Some(round)) if round.area.origin == desk.origin => Round {
            corner: round.corner.max(corner),
            ..round
        },

        (_, Some(round)) => round,
    }
}

fn away_from(from: Rect, to: Rect, toward: Edge) -> Option<i64> {
    const ASIDE_COUNTS: i64 = 3;

    let middle = |area: Rect| {
        (
            i64::from(area.origin.x) * 2 + i64::from(area.size.width),
            i64::from(area.origin.y) * 2 + i64::from(area.size.height),
        )
    };
    let ((x, y), (to_x, to_y)) = (middle(from), middle(to));

    let (ahead, aside) = match toward {
        Edge::Left => (x - to_x, to_y - y),
        Edge::Right => (to_x - x, to_y - y),
        Edge::Top => (y - to_y, to_x - x),
        Edge::Bottom => (to_y - y, to_x - x),
    };

    (ahead > 0).then_some(ahead + aside.abs() * ASIDE_COUNTS)
}

fn darkened(share: f64) -> f32 {
    const LEFT_OVER: f64 = 0.3;

    (1.0 - share * (1.0 - LEFT_OVER)) as f32
}

pub(super) fn between(from: Rect, to: Rect, share: f64) -> Rect {
    let at = |from: i32, to: i32| {
        (f64::from(from) + (f64::from(to) - f64::from(from)) * share).round() as i32
    };

    Rect::new(
        at(from.origin.x, to.origin.x),
        at(from.origin.y, to.origin.y),
        at(from.size.width, to.size.width),
        at(from.size.height, to.size.height),
    )
}

pub(super) fn moved(area: Rect, from: Rect, to: Rect) -> Rect {
    let along = |at: i32, from: i32, length: i32, to: i32, long: i32| {
        let share = f64::from(at.saturating_sub(from)) / f64::from(length.max(1));

        (f64::from(to) + share * f64::from(long)).round() as i32
    };
    let across = |at| {
        along(
            at,
            from.origin.x,
            from.size.width,
            to.origin.x,
            to.size.width,
        )
    };
    let down = |at| {
        along(
            at,
            from.origin.y,
            from.size.height,
            to.origin.y,
            to.size.height,
        )
    };

    let (left, top) = (across(area.origin.x), down(area.origin.y));

    Rect::new(
        left,
        top,
        across(area.right()) - left,
        down(area.bottom()) - top,
    )
}

pub(super) fn clipped(placed: Placed, within: Rect) -> Option<Placed> {
    let area = placed.area;
    let left = area.origin.x.max(within.origin.x);
    let top = area.origin.y.max(within.origin.y);
    let right = area.right().min(within.right());
    let bottom = area.bottom().min(within.bottom());

    if left >= right || top >= bottom {
        return None;
    }

    let share = |at: i32, from: i32, length: i32| (at - from) as f32 / length as f32;
    let across = [
        share(left, area.origin.x, area.size.width),
        share(right, area.origin.x, area.size.width),
    ];
    let down = [
        share(top, area.origin.y, area.size.height),
        share(bottom, area.origin.y, area.size.height),
    ];

    Some(Placed {
        area: Rect::new(left, top, right - left, bottom - top),
        uncut: placed.uncut.or(Some(area)),
        seen: placed.seen.cut(across, down),
        ..placed
    })
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Rect};

    use super::{away_from, between, moved};

    #[test]
    fn what_lies_in_a_window_goes_with_it() {
        let (window, half) = (Rect::new(100, 100, 400, 200), Rect::new(0, 0, 200, 100));

        assert_eq!(moved(window, window, half), half);
        assert_eq!(
            moved(Rect::new(200, 150, 100, 100), window, half),
            Rect::new(50, 25, 50, 50)
        );
        assert_eq!(between(window, half, 0.0), window);
        assert_eq!(between(window, half, 1.0), half);
        assert_eq!(between(window, half, 0.5), Rect::new(50, 50, 300, 150));
    }

    #[test]
    fn an_arrow_goes_to_what_lies_that_way_and_nearest() {
        let from = Rect::new(0, 0, 100, 100);
        let (beside, further) = (Rect::new(120, 0, 100, 100), Rect::new(240, 0, 100, 100));

        assert!(away_from(from, beside, Edge::Right) < away_from(from, further, Edge::Right));
        assert_eq!(away_from(from, beside, Edge::Left), None);
        assert_eq!(away_from(from, beside, Edge::Top), None);
    }
}
