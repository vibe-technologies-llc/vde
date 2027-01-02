use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use vde_config::{Allowed, Bar, Meets, OnDesktop, OpensAs, OpensAt, Rule, Ruled};
use vde_core::{Point, Rect, Size};
use vde_wm::{Placement, Span, Tile, WindowId};
use wayland_protocols::wp::content_type::v1::server::wp_content_type_v1::Type;

use super::{Shell, pacing::Haste, surface::SurfaceId, window::Toplevel};

#[derive(Debug, Default)]
pub struct Ruling {
    pub hears_the_shortcuts: Option<SurfaceId>,
    rules: Vec<Rule>,
    kept_at: Option<PathBuf>,
    places: BTreeMap<String, Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filling {
    pub haste: Haste,
    pub is_a_game: bool,
    pub refresh: Option<Allowed>,
}

impl Ruling {
    fn keeps(&mut self, program: &str, place: Rect) -> io::Result<()> {
        if program.contains(['\t', '\n']) || self.places.get(program) == Some(&place) {
            return Ok(());
        }

        self.places.insert(program.to_owned(), place);

        let Some(path) = &self.kept_at else {
            return Ok(());
        };
        let lines: String = self
            .places
            .iter()
            .map(|(program, Rect { origin, size })| {
                format!(
                    "{program}\t{}\t{}\t{}\t{}\n",
                    origin.x, origin.y, size.width, size.height
                )
            })
            .collect();
        let next = path.with_added_extension("new");

        fs::write(&next, lines)?;
        fs::rename(next, path)
    }
}

impl Shell {
    pub fn keeps_the_places_at(&mut self, path: PathBuf) {
        self.ruling.places = places_in(&path);
        self.ruling.kept_at = Some(path);
    }

    pub fn is_ruled_by(&mut self, rules: &[Rule]) {
        if self.ruling.rules == rules {
            return;
        }

        self.ruling.rules = rules.to_vec();

        let all: Vec<WindowId> = self.toplevels.keys().copied().collect();

        for window in all {
            self.rule(window);
        }
    }

    pub(super) fn rule(&mut self, window: WindowId) {
        let Some(toplevel) = self.toplevels.get(&window) else {
            return;
        };

        self.icons.meet(&toplevel.app_id);

        let was_begun_as_a_game = toplevel.was_begun_as_a_game.unwrap_or_else(|| {
            self.process_of(toplevel.surface)
                .and_then(|process| u32::try_from(process).ok())
                .is_some_and(vde_kin::was_begun_as_a_game)
        });
        let is_named_like_a_game = was_begun_as_a_game
            || is_named_like_a_game(&toplevel.app_id)
            || self.icons.is_a_game(&toplevel.app_id);
        let ruled = if self.ruling.rules.is_empty() {
            Ruled::default()
        } else {
            Ruled::of(
                &self.ruling.rules,
                Meets {
                    program: &toplevel.app_id,
                    title: &toplevel.title,
                    is_a_dialog: toplevel.parent.is_some(),
                },
            )
        };

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        toplevel.is_named_like_a_game = is_named_like_a_game;
        toplevel.was_begun_as_a_game = Some(was_begun_as_a_game);

        if toplevel.ruled == ruled {
            return;
        }

        let before = std::mem::replace(&mut toplevel.ruled, ruled.clone());
        let is_open = self.desktop.window(window).is_some();

        if before.title_bar != ruled.title_bar {
            self.wears_what_it_should(window);
        }

        if is_open {
            if before.stays_on_top != ruled.stays_on_top {
                self.desktop
                    .stays_on_top(window, ruled.stays_on_top.unwrap_or_default());
            }

            if before.desktop != ruled.desktop {
                self.goes_to_its_desk(window, ruled.desktop);
            }

            self.is_stale = true;
            self.tell_windows();
        }
    }

    fn goes_to_its_desk(&mut self, window: WindowId, to: Option<OnDesktop>) {
        let last = self.desktop.desks().saturating_sub(1);

        match to {
            Some(OnDesktop::All) => self.send_to_the_desk(window, None),

            Some(OnDesktop::One(desk)) => {
                self.send_to_the_desk(window, Some(desk.saturating_sub(1).min(last)));
            }

            None => {}
        }
    }

    pub(super) fn opens_by_its_rule(&mut self, window: WindowId) {
        self.rule(window);

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        if let Some(placement) = toplevel.ruled.opens_as.map(placement_of) {
            toplevel.wanted = placement;
        }

        if let Some(size) = toplevel.ruled.size {
            toplevel.asked = Some(Size {
                width: size.width.max(1).into(),
                height: size.height.max(1).into(),
            });
        }

        if let Some(screen) = toplevel.ruled.screen.clone() {
            toplevel.wanted_on = Some(screen);
        }
    }

    pub(super) fn place_by_its_rule(
        &self,
        window: WindowId,
        size: Size,
        free: Rect,
    ) -> Option<Rect> {
        let toplevel = self.toplevels.get(&window)?;
        let screen = self
            .screen_below(free)
            .map_or(free, |screen| screen.area)
            .origin;
        let in_the_middle = Point {
            x: free.origin.x + (free.size.width - size.width) / 2,
            y: free.origin.y + (free.size.height - size.height) / 2,
        };
        let within = |at: Point| Point {
            x: at.x.min(free.right() - size.width).max(free.origin.x),
            y: at.y.min(free.bottom() - size.height).max(free.origin.y),
        };

        let origin = match toplevel.ruled.opens_at? {
            OpensAt::TheMiddle => within(in_the_middle),

            OpensAt::ThePointer => {
                let at = self.pointer()?.at;

                within(Point {
                    x: at.x - size.width / 2,
                    y: at.y - size.height / 2,
                })
            }

            OpensAt::WhereItWas => {
                let place = self.ruling.places.get(&toplevel.app_id)?;

                self.screens
                    .iter()
                    .any(|screen| screen.area.meets(place))
                    .then_some(place.origin)?
            }

            OpensAt::Place { x, y } => within(Point {
                x: screen.x + x,
                y: screen.y + y,
            }),
        };

        Some(Rect { origin, size })
    }

    pub(super) fn desk_by_its_rule(&self, window: WindowId) -> Option<Option<u32>> {
        let last = self.desktop.desks().saturating_sub(1);

        self.toplevels
            .get(&window)?
            .ruled
            .desktop
            .map(|desktop| match desktop {
                OnDesktop::All => None,
                OnDesktop::One(desk) => Some(desk.saturating_sub(1).min(last)),
            })
    }

    pub(super) fn has_opened_by_its_rule(
        &mut self,
        window: WindowId,
        had_the_keys: Option<WindowId>,
    ) {
        let Some(toplevel) = self.toplevels.get(&window) else {
            return;
        };
        let ruled = toplevel.ruled.clone();

        if ruled.is_empty() {
            return;
        }

        if ruled.stays_on_top == Some(true) {
            self.desktop.stays_on_top(window, true);
        }

        if toplevel.is_of_x11()
            && let Some(placement) = ruled.opens_as.map(placement_of)
        {
            self.put(window, placement);
        }

        if ruled.opens_as == Some(OpensAs::Minimized) {
            self.minimize(window);
        }

        if ruled.takes_the_keyboard == Some(false)
            && let Some(before) = had_the_keys.filter(|before| *before != window)
        {
            self.desktop.raise(before);
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub(super) fn remember_its_place(&mut self, window: WindowId) {
        let Some((toplevel, known)) = self.toplevels.get(&window).zip(self.desktop.window(window))
        else {
            return;
        };

        if toplevel.ruled.opens_at != Some(OpensAt::WhereItWas) {
            return;
        }

        let (program, place) = (toplevel.app_id.clone(), known.floating);

        if let Err(error) = self.ruling.keeps(&program, place) {
            tracing::warn!(
                program,
                error = &error as &dyn std::error::Error,
                "where the window was is not remembered"
            );
        }
    }

    pub(super) fn ruled_of(&self, surface: SurfaceId) -> Option<&Ruled> {
        self.toplevels
            .get(&self.window_of(surface)?)
            .map(|toplevel| &toplevel.ruled)
    }

    pub fn is_kept_from_captures(&self, surface: SurfaceId) -> bool {
        if self.ruling.rules.is_empty() {
            return false;
        }

        self.window_of(self.root_of(surface))
            .or_else(|| self.window_framed_by(surface))
            .is_some_and(|window| {
                [window, self.desktop.head_of(window)]
                    .iter()
                    .filter_map(|window| self.toplevels.get(window))
                    .any(|toplevel| toplevel.ruled.hidden_from_captures == Some(true))
            })
    }

    pub fn how_it_fills(&self, surface: SurfaceId) -> Filling {
        Filling {
            haste: self.haste_of(surface),
            is_a_game: self.is_a_game(surface),
            refresh: self
                .ruled_of(surface)
                .and_then(|ruled| ruled.variable_refresh),
        }
    }

    pub(super) fn is_a_game(&self, surface: SurfaceId) -> bool {
        let Some(shown) = self.surfaces.get(&surface) else {
            return false;
        };

        match shown.content {
            Type::Game => true,
            Type::Photo | Type::Video => false,

            _ => {
                shown.haste == Haste::AtOnce
                    || self
                        .window_of(surface)
                        .and_then(|window| self.toplevels.get(&window))
                        .is_some_and(|toplevel| {
                            toplevel.has_filled_and_locked || toplevel.is_named_like_a_game
                        })
            }
        }
    }

    pub(super) fn may_come_forward(&self, window: WindowId) -> bool {
        self.toplevels
            .get(&window)
            .is_none_or(|toplevel| toplevel.ruled.comes_forward != Some(false))
    }

    pub(super) fn has_locked_the_pointer(&mut self, surface: SurfaceId) {
        if let Some(toplevel) = self
            .window_of(surface)
            .and_then(|window| self.toplevels.get_mut(&window))
        {
            toplevel.has_filled_and_locked |= toplevel.wanted == Placement::Fullscreen;
        }
    }
}

impl Toplevel {
    pub const fn wears(&self) -> bool {
        match self.ruled.title_bar {
            Some(Bar::Always) => true,
            Some(Bar::Never) => false,
            None => self.asks_for_a_bar,
        }
    }
}

pub fn is_named_like_a_game(app_id: &str) -> bool {
    const BEGIN_WITH: [&str; 4] = ["steam_app_", "steam_proton", "gamescope", "minecraft"];

    let app_id = app_id.to_lowercase();

    BEGIN_WITH.iter().any(|name| app_id.starts_with(name))
}

const fn placement_of(opens: OpensAs) -> Placement {
    match opens {
        OpensAs::Normal | OpensAs::Minimized => Placement::Floating,
        OpensAs::Maximized => Placement::Maximized,
        OpensAs::FullScreen => Placement::Fullscreen,
        OpensAs::LeftHalf => Placement::Tiled(Tile::LEFT),
        OpensAs::RightHalf => Placement::Tiled(Tile::RIGHT),
        OpensAs::TopLeft => Placement::Tiled(Tile::of(Span::First, Span::First)),
        OpensAs::TopRight => Placement::Tiled(Tile::of(Span::Second, Span::First)),
        OpensAs::BottomLeft => Placement::Tiled(Tile::of(Span::First, Span::Second)),
        OpensAs::BottomRight => Placement::Tiled(Tile::of(Span::Second, Span::Second)),
    }
}

fn places_in(path: &Path) -> BTreeMap<String, Rect> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');

            let program = parts.next()?;
            let mut number = || parts.next()?.parse::<i32>().ok();

            Some((
                program.to_owned(),
                Rect::new(number()?, number()?, number()?, number()?),
            ))
        })
        .collect()
}
