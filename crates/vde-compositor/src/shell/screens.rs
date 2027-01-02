use std::time::Duration;

use vde_color::Described;
use vde_config::{Side, Stands};
use vde_core::{Point, Rect, Scale, Size, Turn};
use vde_input::{Input, MovementInAWindow, PlaceInAWindow, ScreenWindow, Tablet};
use vde_wm::{Beside, Stand, Standing, WindowId, stood};
use wayland_protocols::xdg::xdg_output::zv1::server::zxdg_output_v1::ZxdgOutputV1;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
    backend::{ClientId, GlobalId},
    protocol::wl_output::{self, Mode, Subpixel, WlOutput},
};

use super::{
    Shell, Subject, density::Density, heads::transform_of, manners, pacing::Beat, x11::X11,
};
use crate::stage::Stage;

const NAMED_SINCE: u32 = 4;
pub const DONE_SINCE: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub name: String,
    pub model: Option<String>,
    pub size: Size,
    pub millimetres: Size,
    pub scale: Scale,
    pub period: Duration,
    pub turned: Turn,
    pub stands: Option<Stands>,
    pub is_main: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeating {
    pub name: String,
    pub turned: Turn,
    pub size: Size,
    pub stage: Stage,
}

#[derive(Debug)]
pub struct Screen {
    pub shown: Shown,
    pub area: Rect,
    pub bound: Vec<WlOutput>,
    pub placed: Vec<ZxdgOutputV1>,
    pub beat: Option<Beat>,
    pub colours: (u64, Described),
    left_free: Rect,
    global: GlobalId,
}

impl Shown {
    fn standing(&self) -> Standing<'_> {
        Standing {
            name: &self.name,
            size: self.scale.covered(self.size),
            stands: match &self.stands {
                None => Stand::InTurn,
                Some(Stands::At(point)) => Stand::At(*point),

                Some(Stands::Beside(side, other)) => Stand::Beside(
                    match side {
                        Side::Left => Beside::Left,
                        Side::Right => Beside::Right,
                        Side::Above => Beside::Above,
                        Side::Below => Beside::Below,
                    },
                    other,
                ),
            },
        }
    }
}

impl Screen {
    fn is_built_in(&self) -> bool {
        const BUILT_IN: [&str; 3] = ["eDP", "LVDS", "DSI"];

        BUILT_IN
            .iter()
            .any(|kind| self.shown.name.starts_with(kind))
    }

    fn is_as_large_as(&self, (width, height): (f64, f64)) -> bool {
        const APART: f64 = 10.0;

        let Size {
            width: own_width,
            height: own_height,
        } = self.shown.millimetres;

        (f64::from(own_width) - width).abs() <= APART
            && (f64::from(own_height) - height).abs() <= APART
    }

    fn place(&self) -> (String, Rect) {
        (self.shown.name.clone(), self.area)
    }

    fn is_told_to_all(&self, x11: &X11) {
        for output in &self.bound {
            self.is_told_to(output, x11);
        }

        for placed in &self.placed {
            manners::told(placed, self, x11.density_for(placed), false);
        }

        for output in &self.bound {
            if output.version() >= DONE_SINCE {
                output.done();
            }
        }
    }

    fn is_told_to(&self, output: &WlOutput, x11: &X11) {
        let Shown {
            model,
            size,
            period,
            scale,
            turned,
            ..
        } = &self.shown;

        let is_the_server = x11.is_of_the_server(output);
        let density = if is_the_server {
            x11.density
        } else {
            Density::ONE
        };
        let at = density.point_in_pixels(self.area.origin);

        let native = turned.size(if is_the_server {
            density.size_in_pixels(self.area.size)
        } else {
            *size
        });
        let millihertz = 1_000_000_000_000_u128
            .checked_div(period.as_nanos())
            .and_then(|millihertz| i32::try_from(millihertz).ok())
            .unwrap_or_default();

        output.geometry(
            at.x,
            at.y,
            0,
            0,
            Subpixel::Unknown,
            String::new(),
            model.clone().unwrap_or_default(),
            transform_of(*turned),
        );
        output.mode(
            Mode::Current | Mode::Preferred,
            native.width,
            native.height,
            millihertz,
        );

        if output.version() >= DONE_SINCE {
            output.scale(if is_the_server { 1 } else { scale.whole() });
        }
    }
}

impl Shell {
    pub fn show_on(&mut self, mut screens: Vec<Shown>) {
        const VERSION: u32 = 4;

        for shown in &screens {
            if !self.arranged.contains(&shown.name) {
                self.arranged.push(shown.name.clone());
            }
        }

        screens.sort_by_key(|shown| {
            let place = self.arranged.iter().position(|name| *name == shown.name);

            (!shown.is_main, place)
        });

        let is_denser =
            !screens.is_empty() && self.takes_the_density(screens.iter().map(|shown| shown.scale));

        let standing: Vec<Standing<'_>> = screens.iter().map(Shown::standing).collect();
        let areas = stood(&standing);

        let mut before = std::mem::take(&mut self.screens);

        let places_before: Vec<(String, Rect)> = before.iter().map(Screen::place).collect();

        for (shown, area) in screens.into_iter().zip(areas) {
            let known = before.iter().position(|screen| {
                (&screen.shown.name, &screen.shown.model) == (&shown.name, &shown.model)
            });

            let screen = match known {
                Some(at) => {
                    let known = before.swap_remove(at);
                    let is_told_anew = is_denser || known.shown != shown || known.area != area;
                    let screen = Screen {
                        shown,
                        area,
                        ..known
                    };

                    if is_told_anew {
                        screen.is_told_to_all(&self.x11);
                    }

                    screen
                }

                None => Screen {
                    global: self
                        .handle
                        .create_global::<Self, WlOutput, String>(VERSION, shown.name.clone()),
                    shown,
                    area,
                    left_free: area,
                    bound: Vec::new(),
                    placed: Vec::new(),
                    beat: None,
                    colours: (self.next_number(), Described::SRGB),
                },
            };

            self.screens.push(screen);
        }

        for gone in before {
            self.handle.disable_global::<Self>(gone.global.clone());
            self.gone.push((self.now, gone.global));
        }

        self.is_stale = true;
        self.settle_the_parts();

        let places_after: Vec<(String, Rect)> = self.screens.iter().map(Screen::place).collect();

        let free: Vec<Rect> = self
            .screens
            .iter()
            .map(|screen| self.free_on(screen))
            .collect();

        self.desktop
            .screens_changed(&borrowed(&places_before), &borrowed(&places_after), &free);
        self.point_where_it_is();
        self.tell_windows();

        if is_denser {
            self.x11_follows_the_density();
        }

        self.tell_the_heads();
        self.power_without_gone_screens();
        self.tables_without_gone_screens();
        self.ask_for_icons();
        self.tell_the_remotes_of_the_desk();
        self.tell_the_takers_of_the_desk();
    }

    pub(super) fn tell_the_server_its_screens(&self) {
        for screen in &self.screens {
            screen.is_told_to_all(&self.x11);
        }
    }

    pub(super) fn make_way_for_the_parts(&mut self) {
        let free: Vec<Rect> = self
            .screens
            .iter()
            .map(|screen| self.free_on(screen))
            .collect();

        let mut changes = Vec::new();

        for (screen, now) in self.screens.iter_mut().zip(free) {
            let before = std::mem::replace(&mut screen.left_free, now);

            if before != now {
                changes.push((before, now));
            }
        }

        if changes.is_empty() {
            return;
        }

        let lay: Vec<(WindowId, Rect)> = self.where_windows_float();

        if !self.is_a_keyboard_docked() {
            self.puts_back_what_made_way();
        }

        for (before, now) in changes {
            self.desktop.makes_way(before, now);
        }

        let have_moved = self.where_windows_float() != lay;

        if self.is_a_keyboard_docked() {
            self.remembers_what_made_way(&lay);
        }

        if have_moved {
            self.asks_for_the_size_that_is_left(&lay);
            self.tell_windows();
        }
    }

    pub(super) fn forget_the_screens_long_gone(&mut self) {
        const UNTIL_ALL_KNOW: Duration = Duration::from_secs(10);

        for (_, global) in self
            .gone
            .extract_if(.., |(since, _)| *since + UNTIL_ALL_KNOW < self.now)
        {
            self.handle.remove_global::<Self>(global);
        }
    }

    pub(super) fn screen_below(&self, area: Rect) -> Option<&Screen> {
        let middle = Point {
            x: area.origin.x.saturating_add(area.size.width / 2),
            y: area.origin.y.saturating_add(area.size.height / 2),
        };

        self.screens
            .iter()
            .find(|screen| screen.area.holds(middle))
            .or_else(|| self.screens.iter().find(|screen| screen.area.meets(&area)))
            .or(self.screens.first())
    }

    pub(super) fn screen_in_use(&self) -> Option<&Screen> {
        self.pointer()
            .and_then(|pointer| {
                self.screens
                    .iter()
                    .find(|screen| screen.area.holds(pointer.at))
            })
            .or(self.screens.first())
    }

    pub(super) fn built_in_screen(&self) -> Option<&Screen> {
        self.screens.iter().find(|screen| screen.is_built_in())
    }

    pub(super) fn screen_of_the_tablet(&self, tablet: &Tablet) -> Option<&Screen> {
        let as_large = || {
            self.screens.iter().filter(|screen| {
                tablet
                    .millimetres
                    .is_some_and(|size| screen.is_as_large_as(size))
            })
        };
        let found = if tablet.about.is_built_in() {
            self.built_in_screen().or_else(|| the_only(as_large()))
        } else {
            the_only(as_large().filter(|screen| !screen.is_built_in()))
                .or_else(|| the_only(as_large()))
                .or_else(|| self.built_in_screen())
        };

        found.or_else(|| self.screens.first())
    }

    pub(super) fn placed_on_the_screen(
        &self,
        screen: Option<&Screen>,
        share: [f64; 2],
    ) -> (f64, f64) {
        let (area, turned) = screen.map_or_else(
            || (self.home(), Turn::Upright),
            |screen| (screen.area, screen.shown.turned),
        );

        placed_within(area, turned.back().found(share))
    }

    pub(super) fn placed_from_a_window(&self, place: PlaceInAWindow) -> Option<(f64, f64)> {
        let PlaceInAWindow {
            window,
            across,
            down,
        } = place;
        let shows_it = |name: &str| ScreenWindow::named(name) == Some(window);

        if let Some(screen) = self.screens.iter().find(|one| shows_it(&one.shown.name)) {
            let share = screen.shown.turned.back().found([across, down]);

            return Some(placed_within(screen.area, share));
        }

        let repeating = self.repeating.iter().find(|one| shows_it(&one.name))?;
        let source = self
            .screens
            .iter()
            .find(|screen| screen.shown.name == repeating.stage.of)?;

        let [across, down] = repeating.turned.back().found([across, down]);
        let Rect { origin, size } = repeating.stage.area;
        let within = |share: f64, whole: i32, from: i32, length: i32| {
            ((share * f64::from(whole) - f64::from(from)) / f64::from(length.max(1)))
                .clamp(0.0, 1.0)
        };

        Some(placed_within(
            source.area,
            [
                within(across, repeating.size.width, origin.x, size.width),
                within(down, repeating.size.height, origin.y, size.height),
            ],
        ))
    }

    pub(super) fn moved_from_a_window(&self, movement: MovementInAWindow) -> Option<Input> {
        let MovementInAWindow {
            window,
            right,
            down,
            bare,
        } = movement;
        let shows_it = |name: &str| ScreenWindow::named(name) == Some(window);

        let shares_moved = |turned: Turn, size: Size| {
            let picture = turned.size(size);
            let share = |moved: f64, side: i32| moved / f64::from(side.max(1));

            turned
                .back()
                .way([share(right, picture.width), share(down, picture.height)])
        };
        let moved = |turned: Turn, [across, down]: [f64; 2], area: Rect| {
            let [bare_right, bare_down] = turned.back().way([bare.0, bare.1]);

            Input::Moved {
                right: across * f64::from(area.size.width),
                down: down * f64::from(area.size.height),
                bare: (bare_right, bare_down),
            }
        };

        if let Some(screen) = self.screens.iter().find(|one| shows_it(&one.shown.name)) {
            let turned = screen.shown.turned;

            return Some(moved(
                turned,
                shares_moved(turned, screen.shown.size),
                screen.area,
            ));
        }

        let repeating = self.repeating.iter().find(|one| shows_it(&one.name))?;
        let source = self
            .screens
            .iter()
            .find(|screen| screen.shown.name == repeating.stage.of)?;

        let [across, down] = shares_moved(repeating.turned, repeating.size);
        let within = |share: f64, whole: i32, length: i32| {
            share * f64::from(whole) / f64::from(length.max(1))
        };
        let stage = repeating.stage.area.size;

        Some(moved(
            repeating.turned,
            [
                within(across, repeating.size.width, stage.width),
                within(down, repeating.size.height, stage.height),
            ],
            source.area,
        ))
    }

    pub fn windows_pointed_at(&self) -> Vec<PlaceInAWindow> {
        let Some((x, y)) = self.seat.place() else {
            return Vec::new();
        };

        let shares_of = |area: Rect| {
            let share = |place: f64, from: i32, length: i32| {
                (place - f64::from(from)) / f64::from(length.max(1))
            };

            [
                share(x, area.origin.x, area.size.width),
                share(y, area.origin.y, area.size.height),
            ]
        };
        let holds = |share: &[f64; 2]| share.iter().all(|along| (0.0..1.0).contains(along));
        let in_a_window = |name: &str, turned: Turn, share: [f64; 2]| {
            let window = ScreenWindow::named(name)?;
            let [across, down] = turned.found(share);

            Some(PlaceInAWindow {
                window,
                across,
                down,
            })
        };

        let Some((screen, share)) = self
            .screens
            .iter()
            .map(|screen| (screen, shares_of(screen.area)))
            .find(|(_, share)| holds(share))
        else {
            return Vec::new();
        };

        let own = in_a_window(&screen.shown.name, screen.shown.turned, share);
        let repeated = self
            .repeating
            .iter()
            .filter(|repeating| repeating.stage.of == screen.shown.name)
            .filter_map(|repeating| {
                let Rect { origin, size } = repeating.stage.area;
                let along = |share: f64, from: i32, length: i32, whole: i32| {
                    (f64::from(from) + share * f64::from(length)) / f64::from(whole.max(1))
                };

                let shown = [
                    along(share[0], origin.x, size.width, repeating.size.width),
                    along(share[1], origin.y, size.height, repeating.size.height),
                ];

                in_a_window(&repeating.name, repeating.turned, shown)
            });

        own.into_iter().chain(repeated).collect()
    }

    pub(super) fn placed_on_the_desk(&self, share: [f64; 2]) -> (f64, f64) {
        let place = placed_within(self.whole_desk().unwrap_or_default(), share);

        self.on_a_screen(place).unwrap_or(place)
    }

    pub fn screen_answering(&self, input: Input) -> Option<String> {
        let screen = match input {
            Input::Key { .. } => self.screen_typed_into().or_else(|| self.screen_in_use()),
            Input::Touch(_) => self.screen_touched(),

            Input::Pen(pen) => self.screen_of_the_pen(pen).or_else(|| self.screen_in_use()),

            _ => self.screen_in_use(),
        };

        screen.map(|screen| screen.shown.name.clone())
    }

    pub(super) fn screen_touched(&self) -> Option<&Screen> {
        self.touches
            .wished_screen()
            .and_then(|name| self.screen_named(name))
            .or_else(|| self.built_in_screen())
            .or_else(|| self.screens.first())
    }

    fn screen_typed_into(&self) -> Option<&Screen> {
        let typed_into = self.typed_into()?;
        let area = self
            .placed_of(Subject::AllAsItMoves)
            .into_iter()
            .find(|placed| placed.surface == typed_into && !placed.is_former)?
            .area;
        let middle = Point {
            x: area.origin.x.saturating_add(area.size.width / 2),
            y: area.origin.y.saturating_add(area.size.height / 2),
        };

        self.screens
            .iter()
            .find(|screen| screen.area.holds(middle))
            .or_else(|| self.screens.iter().find(|screen| screen.area.meets(&area)))
    }

    pub fn area_of(&self, screen: &str) -> Option<Rect> {
        self.screens
            .iter()
            .find(|known| known.shown.name == screen)
            .map(|known| known.area)
    }

    pub fn area_at(&self, (x, y): (f64, f64)) -> Option<Rect> {
        let point = Point {
            x: x.floor() as i32,
            y: y.floor() as i32,
        };

        self.screens
            .iter()
            .find(|known| known.area.holds(point))
            .map(|known| known.area)
    }
}

impl GlobalDispatch<WlOutput, String> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlOutput>,
        name: &String,
        data: &mut DataInit<'_, Self>,
    ) {
        let output = data.init(new, name.clone());
        let Some(screen) = shell
            .screens
            .iter_mut()
            .find(|screen| screen.shown.name == *name)
        else {
            return;
        };

        screen.is_told_to(&output, &shell.x11);

        if output.version() >= NAMED_SINCE {
            output.name(name.clone());
        }

        if output.version() >= DONE_SINCE {
            output.done();
        }

        for surface in shell.surfaces.values() {
            if surface.on.contains(name) && surface.raw.id().same_client_as(&output.id()) {
                surface.raw.enter(&output);
            }
        }

        screen.bound.push(output);
        shell.tell_the_pagers();
        shell.tell_the_listeners();
    }
}

impl Dispatch<WlOutput, String> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlOutput,
        _: wl_output::Request,
        _: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, output: &WlOutput, _: &String) {
        for screen in &mut shell.screens {
            screen.bound.retain(|bound| bound != output);
        }
    }
}

fn the_only<T>(mut found: impl Iterator<Item = T>) -> Option<T> {
    let first = found.next();

    first.filter(|_| found.next().is_none())
}

pub(super) fn placed_within(area: Rect, [across, down]: [f64; 2]) -> (f64, f64) {
    let along = |from: i32, length: i32, share: f64| {
        (f64::from(from) + share * f64::from(length)).min(f64::from(from + length) - 1.0)
    };

    (
        along(area.origin.x, area.size.width, across),
        along(area.origin.y, area.size.height, down),
    )
}

fn borrowed(places: &[(String, Rect)]) -> Vec<(&str, Rect)> {
    places
        .iter()
        .map(|(name, area)| (name.as_str(), *area))
        .collect()
}
