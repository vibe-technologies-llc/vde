use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    thread,
    time::Duration,
};

use vde_config::{
    ColourRange, Screen, Settings, Stands, Varies, WishedMode, X11Scale, repeated_by,
};
use vde_connections::sound;
use vde_core::{Point, Rect as Area, Rgb, Turn, mending::mended};
use vde_edid::Edid;
use vde_status::{Light, Lights, LightsShown};
use vde_toolkit::{
    Button, Drawn, Drops, Element, Post, Setting, Steer, Steered, Stroke, Tone, Towards, in_a_card,
    wayland::{ModeHere, ScreenHere, screens_here},
    widgets::{
        Along, Coming, Entrance, Entry, Glider, Icon, Ink, Moving, Rect, Size, Sketch, Tint, mixed,
        named,
    },
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    arranging::{Guide, apart, drawn_to, guides, landing, next_beside, stands_to},
    colour_profiles,
    scenes::ROUND,
    sheet::{Change, Fold, Head, Lens, Reach, Row, Sheet},
    words,
};

const TALL: f32 = 230.0;
const TALL_FOR_ONE: f32 = 236.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub(crate) here: ScreenHere,
    pub(crate) takes_hdr: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    at: usize,
    from: (f32, f32),
    began: Area,
    carried: Option<Carried>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Carried {
    seen: Point,
    lands: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Paper {
    size: (f32, f32),
    unit: f32,
}

#[derive(Debug, Default)]
pub struct Screens {
    pub here: Vec<Known>,
    picked: Option<String>,
    held: Option<Held>,
    draft: Option<Vec<(String, Point)>>,
    paper: Rc<Cell<Paper>>,
    pub lights: LightsShown,
    lit_by: Option<Lights>,
    profiles_folder: Option<PathBuf>,
    profiles: RefCell<BTreeMap<String, String>>,
}

#[derive(Clone, Debug)]
pub struct Turned {
    pub groups: Range<usize>,
    pub place: usize,
    pub name: String,
}

#[derive(Clone, Debug)]
struct Pictured {
    area: Area,
    name: String,
    numbers: String,
    is_main: bool,
    is_held: bool,
}

#[derive(Clone, Debug)]
struct Landing {
    area: Area,
    guides: Vec<Guide>,
}

#[derive(Clone, Debug)]
struct Map {
    screens: Vec<Pictured>,
    picked: Option<usize>,
    landing: Option<Landing>,
    whole: Area,
    paper: Rc<Cell<Paper>>,
}

impl Default for Paper {
    fn default() -> Self {
        Self {
            size: (840.0, TALL),
            unit: 1.0,
        }
    }
}

impl Known {
    pub fn name(&self) -> &str {
        &self.here.name
    }

    pub fn takes_range(&self) -> bool {
        self.here.name.starts_with("HDMI-")
    }

    #[cfg(test)]
    pub fn made_up(name: &str, model: &str) -> Self {
        let mode = vde_toolkit::wayland::ModeHere {
            width: 2560,
            height: 1440,
            ..Default::default()
        };

        Self {
            here: ScreenHere {
                name: name.to_owned(),
                model: model.to_owned(),
                modes: vec![mode],
                current: Some(mode),
                is_on: true,
                at: Point::default(),
                scale: 1.0,
                turned: vde_core::Turn::Upright,
                may_vary: false,
            },
            takes_hdr: false,
        }
    }

    pub const fn scale(&self) -> f64 {
        self.here.scale
    }

    pub fn label(&self) -> String {
        let ScreenHere { name, model, .. } = &self.here;

        if model.is_empty() || model == name {
            name.clone()
        } else {
            format!("{model} ({name})")
        }
    }

    pub fn all() -> Vec<Self> {
        screens_here()
            .unwrap_or_default()
            .into_iter()
            .map(|here| Self {
                takes_hdr: takes_hdr(&here.name),
                here,
            })
            .collect()
    }

    pub fn looked_for_later(post: &Post<Message>) {
        const TAKES_EFFECT_WITHIN: [Duration; 2] =
            [Duration::from_millis(400), Duration::from_secs(2)];

        let post = post.clone();

        thread::spawn(move || {
            for waits in TAKES_EFFECT_WITHIN {
                thread::sleep(waits);

                if !post.send(Message::Screens(Self::all())) {
                    return;
                }
            }
        });
    }
}

fn takes_hdr(name: &str) -> bool {
    const CARDS: &str = "/sys/class/drm";

    fs::read_dir(CARDS)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|known| known.split_once('-'))
                .is_some_and(|(_, connector)| connector == name)
        })
        .filter_map(|entry| fs::read(entry.path().join("edid")).ok())
        .filter_map(|bytes| Edid::parsed(&bytes).ok())
        .any(|edid| edid.hdr.is_some_and(|hdr| hdr.takes_pq))
}

impl Screens {
    pub fn with_profiles_in(folder: Option<PathBuf>) -> Self {
        Self {
            profiles_folder: folder,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn showing(here: Vec<Known>) -> Self {
        Self {
            here,
            ..Self::default()
        }
    }

    pub fn look_at_the_lights(&mut self, post: &Post<Message>) {
        if let Some(lights) = &self.lit_by {
            lights.look_again();
            return;
        }

        let lights = Lights::watched(|| {
            let here = screens_here().unwrap_or_default().into_iter();

            here.filter(|screen| screen.is_on)
                .map(|screen| screen.name)
                .collect()
        });
        let post = post.clone();

        lights.tell(move |lights| post.send(Message::Lit(lights.to_vec())));
        self.lit_by = Some(lights);
    }

    pub fn brighten(&mut self, screen: String, share: f32) {
        self.lights.put(&screen, share);

        if let Some(lights) = &self.lit_by {
            lights.put(screen, share);
        }
    }

    fn light_of(&self, screen: &str) -> Option<&Light> {
        self.lights.all().iter().find(|light| light.is_of(screen))
    }

    fn profile_shown(&self, name: &str) -> String {
        self.profiles
            .borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(|| colour_profiles::shown(self.profiles_folder.as_deref(), name))
            .clone()
    }

    pub fn forget_the_profiles(&mut self) {
        self.profiles.get_mut().clear();
    }

    pub fn pick(&mut self, name: String) {
        self.picked = Some(name);
        self.held = None;
    }

    pub fn become_here(&mut self, here: Vec<Known>) {
        let stand_as_before = here.len() == self.here.len()
            && here.iter().zip(&self.here).all(|(now, before)| {
                (now.name(), now.here.is_on, now.here.area())
                    == (before.name(), before.here.is_on, before.here.area())
            });

        if !stand_as_before {
            self.leave();
        }

        self.here = here;
    }

    pub fn leave(&mut self) {
        self.held = None;
        self.draft = None;
    }

    pub fn mind(&mut self, settings: &Settings) {
        let is_of_others = self.draft.as_ref().is_some_and(|draft| {
            let standing = self.standing(settings).into_iter();

            !standing
                .map(|at| self.here[at].name())
                .eq(draft.iter().map(|(name, _)| name.as_str()))
        });

        if is_of_others {
            self.leave();
        }
    }

    fn picked(&self) -> Option<usize> {
        let of_the_name = |name: &String| self.here.iter().position(|known| known.name() == name);

        self.picked
            .as_ref()
            .and_then(of_the_name)
            .or_else(|| (!self.here.is_empty()).then_some(0))
    }

    fn repeated<'a>(&self, name: &str, settings: &'a Settings) -> Option<&'a str> {
        repeated_by(&settings.screens, name, |name| {
            self.here
                .iter()
                .any(|known| known.here.is_on && known.name() == name)
        })
    }

    fn standing(&self, settings: &Settings) -> Vec<usize> {
        let stands =
            |known: &Known| known.here.is_on && self.repeated(known.name(), settings).is_none();

        (0..self.here.len())
            .filter(|at| stands(&self.here[*at]))
            .collect()
    }

    fn numbers_shown_on(&self, at: usize, settings: &Settings) -> String {
        let name = self.here[at].name();

        self.here
            .iter()
            .enumerate()
            .filter(|(other, known)| {
                *other == at
                    || known.here.is_on && self.repeated(known.name(), settings) == Some(name)
            })
            .map(|(at, _)| (at + 1).to_string())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    fn main(&self, settings: &Settings) -> Option<usize> {
        let standing = self.standing(settings);
        let is_main = |at: &usize| {
            settings
                .screens
                .get(self.here[*at].name())
                .is_some_and(|screen| screen.is_main)
        };

        standing
            .iter()
            .copied()
            .find(is_main)
            .or_else(|| standing.first().copied())
    }

    fn arranged(&self, settings: &Settings) -> Vec<(usize, Area)> {
        let drafted = |name: &str| {
            self.draft
                .iter()
                .flatten()
                .find(|(drafted, _)| drafted == name)
                .map(|(_, origin)| *origin)
        };

        self.standing(settings)
            .into_iter()
            .map(|at| {
                let area = self.here[at].here.area();

                (
                    at,
                    Area {
                        origin: drafted(self.here[at].name()).unwrap_or(area.origin),
                        ..area
                    },
                )
            })
            .collect()
    }

    fn map(&self, settings: &Settings) -> Option<Map> {
        let picked = self.picked()?;
        let main = self.main(settings);
        let arranged = self.arranged(settings);
        let whole = arranged
            .iter()
            .map(|(_, area)| *area)
            .reduce(|one, other| one.joined_with(&other))?;
        let picked = self
            .repeated(self.here[picked].name(), settings)
            .and_then(|name| self.here.iter().position(|known| known.name() == name))
            .unwrap_or(picked);
        let carried = self
            .held
            .and_then(|held| held.carried.map(|carried| (held, carried)));

        let screens = arranged
            .iter()
            .map(|(at, area)| {
                let known = &self.here[*at];
                let seen = carried
                    .filter(|(held, _)| held.at == *at)
                    .map(|(_, carried)| carried.seen);

                Pictured {
                    area: Area {
                        origin: seen.unwrap_or(area.origin),
                        ..*area
                    },
                    name: known.name().to_owned(),
                    numbers: self.numbers_shown_on(*at, settings),
                    is_main: main == Some(*at),
                    is_held: seen.is_some(),
                }
            })
            .collect();
        let landing = carried.map(|(held, carried)| {
            let area = Area {
                origin: carried.lands,
                ..held.began
            };

            Landing {
                area,
                guides: guides(area, &all_but(held.at, &arranged)),
            }
        });

        Some(Map {
            screens,
            picked: arranged.iter().position(|(at, _)| *at == picked),
            landing,
            whole,
            paper: Rc::clone(&self.paper),
        })
    }

    pub fn stroke(&mut self, stroke: Stroke, settings: &Settings) {
        match stroke {
            Stroke::Begins { across, down } => self.take_hold((across, down), settings),
            Stroke::Goes { across, down } => self.carry((across, down), settings),

            Stroke::Ends => {
                let held = self.held.take();

                if let Some((held, carried)) =
                    held.and_then(|held| held.carried.map(|carried| (held, carried)))
                {
                    self.put(held.at, carried.lands, settings);
                }
            }

            Stroke::Over { .. } => {}
        }
    }

    fn take_hold(&mut self, from: (f32, f32), settings: &Settings) {
        let found = self.map(settings).and_then(|map| map.at(from));
        let Some((at, began)) = found.and_then(|at| self.arranged(settings).get(at).copied())
        else {
            return;
        };

        self.picked = Some(self.here[at].name().to_owned());
        self.held = Some(Held {
            at,
            from,
            began,
            carried: None,
        });
    }

    fn carry(&mut self, to: (f32, f32), settings: &Settings) {
        const BEGINS_AFTER: f32 = 4.0;
        const DRAWN_WITHIN: f32 = 9.0;

        let (Some(held), Some(map)) = (self.held, self.map(settings)) else {
            return;
        };
        let Paper { size, unit } = self.paper.get();

        let scale = map.scale(size);
        let (right, down) = ((to.0 - held.from.0) * size.0, (to.1 - held.from.1) * size.1);

        if held.carried.is_none() && right.hypot(down) < BEGINS_AFTER * unit {
            return;
        }

        let others = all_but(held.at, &self.arranged(settings));
        let reach = (DRAWN_WITHIN * unit / scale) as i32;
        let hand = moved(
            held.began,
            Point {
                x: (right / scale).round() as i32,
                y: (down / scale).round() as i32,
            },
        );

        if let Some(lands) = landing(hand, &others, reach) {
            self.held = Some(Held {
                carried: Some(Carried {
                    seen: drawn_to(hand.origin, lands, reach),
                    lands,
                }),
                ..held
            });
        }
    }

    pub fn steer(&mut self, steer: Steer, settings: &Settings) -> Option<Change> {
        match steer {
            Steer::Moves(towards) => {
                let (at, area, others) = self.picked_among(settings)?;

                let next = next_beside(area, &others, towards)?;

                self.held = None;
                self.put(at, next, settings);
                None
            }

            Steer::Takes => self.apply(settings),

            Steer::Back => {
                self.leave();
                None
            }

            Steer::Sizes(towards) => {
                if let Some(name) = self.beside_the_picked(towards, settings) {
                    self.pick(name);
                }

                None
            }
        }
    }

    fn beside_the_picked(&self, towards: Towards, settings: &Settings) -> Option<String> {
        let (_, from, _) = self.picked_among(settings)?;
        let middle = |area: Area| {
            (
                i64::from(area.origin.x) * 2 + i64::from(area.size.width),
                i64::from(area.origin.y) * 2 + i64::from(area.size.height),
            )
        };

        let (x, y) = middle(from);

        self.arranged(settings)
            .into_iter()
            .filter_map(|(at, area)| {
                let (across, down) = (middle(area).0 - x, middle(area).1 - y);

                let (along, aside) = match towards {
                    Towards::Left => (-across, down),
                    Towards::Right => (across, down),
                    Towards::Up => (-down, across),
                    Towards::Down => (down, across),
                };

                (along > 0).then_some((along + 2 * aside.abs(), at))
            })
            .min()
            .map(|(_, at)| self.here[at].name().to_owned())
    }

    fn has_one_off_the_map(&self, settings: &Settings) -> bool {
        self.standing(settings).len() < self.here.len()
    }

    fn picked_among(&self, settings: &Settings) -> Option<(usize, Area, Vec<Area>)> {
        let arranged = self.arranged(settings);
        let (picked, area) = *arranged.get(self.map(settings)?.picked?)?;

        let others = all_but(picked, &arranged);

        (!others.is_empty()).then_some((picked, area, others))
    }

    fn told(&self, settings: &Settings) -> String {
        let Some((at, area, _)) = self.picked_among(settings) else {
            return String::new();
        };

        let nearest = self
            .arranged(settings)
            .into_iter()
            .filter(|(other, _)| *other != at)
            .min_by_key(|(_, other)| apart(area, *other));

        let Some((other, against)) = nearest else {
            return String::new();
        };

        let stands = stands_to(
            (area, self.here[at].name()),
            (against, self.here[other].name()),
        );

        if self.draft.is_some() {
            words::screens_steer_pending(stands)
        } else {
            stands
        }
    }

    fn put(&mut self, at: usize, origin: Point, settings: &Settings) {
        let arranged = self.arranged(settings);
        let wished: Vec<Area> = arranged
            .iter()
            .map(|(other, area)| {
                if *other == at {
                    Area { origin, ..*area }
                } else {
                    *area
                }
            })
            .collect();
        let is_set: Vec<Area> = arranged
            .iter()
            .map(|(at, _)| self.here[*at].here.area())
            .collect();
        let wished = mended(&wished);

        self.draft = (wished != mended(&is_set)).then(|| {
            arranged
                .iter()
                .zip(wished)
                .map(|((at, _), area)| (self.here[*at].name().to_owned(), area.origin))
                .collect()
        });
    }

    pub fn apply(&mut self, settings: &Settings) -> Option<Change> {
        let draft = self.draft.take()?;
        let by = on_the_desktop_of_those_gone(&draft, settings);

        self.held = None;

        for (name, origin) in &draft {
            if let Some(known) = self.here.iter_mut().find(|known| known.name() == name) {
                known.here.at = *origin;
            }
        }

        Some(Change::by(move |settings| {
            for (name, origin) in &draft {
                settings.screens.entry(name.clone()).or_default().stands =
                    Some(Stands::At(Point {
                        x: origin.x.saturating_add(by.x),
                        y: origin.y.saturating_add(by.y),
                    }));
            }
        }))
    }
}

impl Map {
    fn scale(&self, (wide, tall): (f32, f32)) -> f32 {
        const FILLED_BY_ONE: f32 = 0.66;
        const FILLED_BY_ALL: f32 = 0.94;
        const ROOM_TO_LAND: f32 = 0.3;

        let largest = |length: fn(&Pictured) -> i32| {
            self.screens.iter().map(length).max().unwrap_or_default() as f32
        };
        let (filled, room) = if self.screens.len() > 1 {
            (FILLED_BY_ALL, ROOM_TO_LAND)
        } else {
            (FILLED_BY_ONE, 0.0)
        };

        let share = |length: f32, whole: i32, largest: f32| {
            length * filled / (whole as f32 + room * largest).max(1.0)
        };

        share(
            wide,
            self.whole.size.width,
            largest(|screen| screen.area.size.width),
        )
        .min(share(
            tall,
            self.whole.size.height,
            largest(|screen| screen.area.size.height),
        ))
    }

    fn put(&self, at: Point, within: Rect) -> (f32, f32) {
        let scale = self.scale((within.width, within.height));
        let from_the_middle = |at: i32, from: i32, length: i32| {
            (at as f32 - from as f32 - length as f32 / 2.0) * scale
        };
        let Area { origin, size } = self.whole;

        (
            (within.x + within.width / 2.0 + from_the_middle(at.x, origin.x, size.width)).round(),
            (within.y + within.height / 2.0 + from_the_middle(at.y, origin.y, size.height)).round(),
        )
    }

    fn shown(&self, area: Area, within: Rect) -> Rect {
        let (left, top) = self.put(area.origin, within);
        let (right, bottom) = self.put(
            Point {
                x: area.right(),
                y: area.bottom(),
            },
            within,
        );

        Rect::new(left, top, right - left, bottom - top)
    }

    fn at(&self, (across, down): (f32, f32)) -> Option<usize> {
        let (wide, tall) = self.paper.get().size;

        let within = Rect::new(0.0, 0.0, wide, tall);

        self.screens.iter().rposition(|screen| {
            self.shown(screen.area, within)
                .holds(across * wide, down * tall)
        })
    }

    fn draw(&self, within: Rect, on: &mut Sketch<'_>) {
        self.paper.set(Paper {
            size: (within.width, within.height),
            unit: on.of(1.0),
        });

        let wear = *on.wear;
        let ground = wear.bar;

        on.fill(within, ground, on.of(ROUND));

        let outer = on.clip_within(within);

        on.come(Coming {
            is_there: true,
            is_held: true,
            ..Coming::from(Entrance::Of(named("the map of the screens")), (0.0, 0.0))
                .at_in_the_window((within.x, within.y))
        });

        if let Some(landing) = &self.landing {
            self.draw_where_it_lands(landing.area, ground, within, on);
            self.draw_the_guides(&landing.guides, true, within, on);
        }

        for (place, screen) in self.screens.iter().enumerate() {
            if Some(place) != self.picked {
                self.draw_a_screen(screen, false, within, on);
            }
        }

        if let Some(screen) = self.picked.and_then(|picked| self.screens.get(picked)) {
            self.draw_a_screen(screen, true, within, on);
        }

        if let Some(landing) = &self.landing {
            self.draw_the_guides(&landing.guides, false, within, on);
        }

        on.entered();
        on.clip_to(outer);
    }

    fn draw_where_it_lands(&self, area: Area, ground: Rgb, within: Rect, on: &mut Sketch<'_>) {
        let wear = *on.wear;
        let glides = |part: &str, rect, colour, radius| Moving::Gliding {
            who: Glider::Of(named(("where a screen lands", part))),
            along: Along::Both,
            rect,
            tint: Tint::solid(colour),
            radius,
            is_held: false,
        };
        let rect = self.shown(area, within).inset(on.of(1.0));
        let (radius, thick) = (on.of(7.0), on.of(2.0));

        on.moving(glides(
            "edge",
            rect,
            mixed(ground, wear.accent, 0.6),
            radius,
        ));
        on.moving(glides(
            "ground",
            rect.inset(thick),
            mixed(ground, wear.accent, 0.12),
            radius - thick,
        ));
    }

    fn draw_the_guides(
        &self,
        guides: &[Guide],
        lie_in_the_middle: bool,
        within: Rect,
        on: &mut Sketch<'_>,
    ) {
        const THICK: f32 = 2.0;
        const PAST_THE_ENDS: f32 = 14.0;

        let thick = on.of(THICK);
        let past = on.of(PAST_THE_ENDS);
        let colour = on.wear.accent_ink;

        for guide in guides
            .iter()
            .filter(|guide| guide.lies_in_the_middle == lie_in_the_middle)
        {
            let (left, top) = self.put(guide.from, within);
            let (right, bottom) = self.put(guide.to, within);
            let middle = (thick / 2.0).round();

            let line = if guide.from.y == guide.to.y {
                Rect::new(left - past, top - middle, right - left + 2.0 * past, thick)
            } else {
                Rect::new(left - middle, top - past, thick, bottom - top + 2.0 * past)
            };

            on.fill(line, colour, 0.0);
        }
    }

    fn draw_a_screen(&self, screen: &Pictured, is_picked: bool, within: Rect, on: &mut Sketch<'_>) {
        const BAR: f32 = 12.0;
        const MARK: (f32, f32) = (0.4, 3.0);
        const ASIDE: f32 = 8.0;
        const ABOVE: f32 = 8.0;
        const BETWEEN: f32 = 13.0;
        const CASTS: f32 = 18.0;

        let wear = *on.wear;
        let rect = self.shown(screen.area, within).inset(on.of(1.0));
        let radius = on.of(6.0);
        let thick = if is_picked { on.of(1.5) } else { on.thin() };
        let (ground, edge) = if is_picked {
            (mixed(wear.ground, wear.accent, 0.2), wear.accent)
        } else {
            (wear.raised, wear.line)
        };
        let glides = |part: &str, rect, colour, radius| Moving::Gliding {
            who: Glider::Of(named(("a screen on the map", &screen.name, part))),
            along: Along::Both,
            rect,
            tint: Tint::solid(colour),
            radius,
            is_held: screen.is_held,
        };

        if screen.is_held {
            on.shade(rect, on.of(CASTS), 0.26);
        }

        on.moving(glides("edge", rect, edge, radius));
        on.moving(glides("ground", rect.inset(thick), ground, radius - thick));

        if screen.is_main {
            let (wide, tall) = ((rect.width * MARK.0).round(), on.of(MARK.1));

            on.moving(glides(
                "main",
                Rect::new(
                    rect.x + ((rect.width - wide) / 2.0).round(),
                    rect.bottom() - on.of(BAR / 2.0) - tall,
                    wide,
                    tall,
                ),
                if is_picked { wear.accent } else { wear.faint },
                tall / 2.0,
            ));
        }

        let room = Rect {
            x: rect.x + on.of(ASIDE),
            width: rect.width - 2.0 * on.of(ASIDE),
            height: rect.height - if screen.is_main { on.of(BAR) } else { 0.0 },
            ..rect
        };
        let (number, name) = (
            on.measure.letters(Size::Large).capital,
            on.measure.letters(Size::Small).capital,
        );

        let both = number + on.of(BETWEEN) + name;
        let below = Some(screen.name.as_str()).filter(|name| {
            both + 2.0 * on.of(ABOVE) <= room.height
                && on.measure.width_as(Size::Small, false, name) <= room.width
        });

        let tall = if below.is_some() { both } else { number };
        let line = Rect {
            y: room.y + (room.height - tall) / 2.0,
            height: number,
            ..room
        };
        let middle = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);

        on.come(Coming {
            is_there: true,
            is_held: screen.is_held,
            ..Coming::from(
                Entrance::Of(named(("what a screen is called", &screen.name))),
                (0.0, 0.0),
            )
            .at((middle.0 - within.x, middle.1 - within.y))
        });

        let ink = if is_picked {
            wear.accent_ink
        } else {
            wear.text
        };

        on.middle(
            line,
            &screen.numbers,
            Ink::of(ink, ground).sized(Size::Large).bold(),
        );

        if let Some(below) = below {
            on.middle(
                Rect {
                    y: line.y + both - name,
                    height: name,
                    ..line
                },
                below,
                Ink::of(if is_picked { ink } else { wear.faint }, ground).small(),
            );
        }

        on.entered();
    }
}

fn all_but(at: usize, arranged: &[(usize, Area)]) -> Vec<Area> {
    arranged
        .iter()
        .filter(|(other, _)| *other != at)
        .map(|(_, area)| *area)
        .collect()
}

fn on_the_desktop_of_those_gone(draft: &[(String, Point)], settings: &Settings) -> Point {
    let moved: Vec<Point> = draft
        .iter()
        .filter_map(|(name, origin)| match settings.screens.get(name)?.stands {
            Some(Stands::At(stored)) => Some(Point {
                x: stored.x.saturating_sub(origin.x),
                y: stored.y.saturating_sub(origin.y),
            }),

            _ => None,
        })
        .collect();

    moved
        .iter()
        .rev()
        .max_by_key(|by| moved.iter().filter(|other| other == by).count())
        .copied()
        .unwrap_or_default()
}

const fn moved(area: Area, by: Point) -> Area {
    Area {
        origin: Point {
            x: area.origin.x + by.x,
            y: area.origin.y + by.y,
        },
        ..area
    }
}

fn of_the_screen<T: 'static>(name: &str, part: fn(&mut Screen) -> &mut T) -> impl Lens<T> + use<T> {
    fn lens<T, L: for<'a> Fn(&'a mut Settings) -> &'a mut T>(lens: L) -> L {
        lens
    }

    let name = name.to_owned();

    lens(move |settings: &mut Settings| part(settings.screens.entry(name.clone()).or_default()))
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    of_the_screens(sheet, app);

    let of_x11 = sheet.drops(
        words::screens_x11(),
        words::screens_x11_about(),
        vec![
            (words::screens_x11_sharp().to_owned(), X11Scale::Sharp),
            (
                words::screens_x11_stretched().to_owned(),
                X11Scale::Stretched,
            ),
        ],
        |settings| &mut settings.windows.x11_scale,
    );

    sheet.group("", vec![of_x11]);
}

pub fn head(app: &SettingsApp) -> Option<Element<Message>> {
    (!app.screens.here.is_empty()).then(|| {
        in_a_card::button(
            "show the numbers of the screens",
            words::screens_show_numbers(),
            (Tone::Plain, None),
            Some(Message::ShowTheNumbers),
        )
    })
}

pub fn turned_by_the_tabs(app: &SettingsApp) -> Option<Turned> {
    const THE_MAP: usize = 2;
    const OF_ONE_SCREEN: usize = 2;

    let screens = &app.screens;
    let place = screens.picked().filter(|_| screens.here.len() > 1)?;

    screens.map(&app.settings)?;

    let first = THE_MAP + usize::from(screens.has_one_off_the_map(&app.settings));

    Some(Turned {
        groups: first..first + OF_ONE_SCREEN,
        place,
        name: screens.here[place].name().to_owned(),
    })
}

fn of_the_screens(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW_THE_MAP: f32 = 12.0;

    let screens = &app.screens;
    let (Some(picked), Some(map)) = (screens.picked(), screens.map(&app.settings)) else {
        return;
    };
    let several = screens.here.len() > 1;

    let map = Element::Drawn(Drawn {
        wide: None,
        tall: if several { TALL } else { TALL_FOR_ONE },
        draw: Rc::new(move |within, on| map.draw(within, on)),
    })
    .stroked(Message::Stroke);

    let is_drafted = screens.draft.is_some();
    let map = if several {
        map.steered(Steered {
            key: "screens".to_owned(),
            name: words::screens_arrange().to_owned(),
            told: screens.told(&app.settings),
            is_holding: is_drafted,
            said: Rc::new(Message::Steer),
        })
    } else {
        map
    };
    let hint = match (several, is_drafted) {
        (false, _) => words::screens_another_hint(),
        (true, false) => words::screens_arrange_hint(),
        (true, true) => words::screens_not_applied(),
    };
    let mut foot = vec![Element::toned(hint, Tone::Faint), Element::Spread];

    if !is_drafted {
        foot = vec![Element::prose(hint, Tone::Faint)];
    }

    if is_drafted {
        foot.extend([
            Element::button(words::screens_reset(), Message::ResetTheArrangement),
            Element::Button(Button {
                text: words::screens_apply().to_owned(),
                icon: None,
                is_main: true,
                means: Some(Message::ApplyTheArrangement),
            }),
        ]);
    }

    sheet.picture("", BELOW_THE_MAP, map);
    sheet.picture("", 0.0, Element::apart(8, foot));

    if screens.has_one_off_the_map(&app.settings) {
        sheet.free("", tabs(screens, picked));
    }

    let known = &screens.here[picked];
    let rows = of_the_picture(sheet, app, picked, known);
    let title = words::screens_tab_title(known.label(), picked + 1);
    let games = of_games(sheet, screens, known, app.fold("advanced display"));

    sheet.group(title, rows);
    sheet.group(words::screens_games_and_colour(), games);
}

fn tabs(screens: &Screens, picked: usize) -> Element<Message> {
    let options = screens
        .here
        .iter()
        .enumerate()
        .map(|(at, known)| {
            (
                format!("{} · {}", at + 1, known.name()),
                Message::PickAScreen(known.name().to_owned()),
            )
        })
        .collect();

    Element::setting(
        words::screens_change(),
        "",
        Setting::Choice {
            options,
            chosen: Some(picked),
        },
        None,
    )
}

fn of_the_picture(sheet: &mut Sheet, app: &SettingsApp, picked: usize, known: &Known) -> Vec<Row> {
    let scales = [
        (words::screens_scale_auto(), None),
        ("100 %", Some(1.0)),
        ("125 %", Some(1.25)),
        ("150 %", Some(1.5)),
        ("175 %", Some(1.75)),
        ("200 %", Some(2.0)),
    ]
    .map(|(name, scale)| (name.to_owned(), scale))
    .to_vec();
    let turns = [
        (words::turn_upright(), Turn::Upright),
        (words::edge_left(), Turn::ThreeQuarters),
        (words::edge_right(), Turn::Quarter),
        (words::turn_upside_down(), Turn::Half),
    ]
    .map(|(name, turn)| (name.to_owned(), turn))
    .to_vec();

    let name = known.name();
    let several = app.screens.here.len() > 1;
    let repeats = app.screens.repeated(name, &app.settings).is_some();
    let mut rows = Vec::new();

    if several {
        rows.push(what_it_shows(sheet, app, picked));
    }

    if several && !repeats {
        let is_main = app.screens.main(&app.settings) == Some(picked);
        let of_it = name.to_owned();
        let main = Change::by(move |settings| {
            for screen in settings.screens.values_mut() {
                screen.is_main = false;
            }

            settings.screens.entry(of_it.clone()).or_default().is_main = true;
        });
        let about = words::screens_main_about();

        rows.push(Row::of(
            words::screens_main(),
            about,
            Element::setting(
                words::screens_main(),
                about,
                Setting::Switch {
                    is_on: is_main,
                    turned: main.into(),
                },
                None,
            ),
        ));
    }

    rows.extend(app.screens.light_of(name).map(brightness));

    let mode = sheet.now(of_the_screen(name, |screen| &mut screen.mode));
    let current = known.here.current.unwrap_or_default();

    rows.push(resolution(known, mode, current));
    rows.push(refresh(known, mode, current));

    if !repeats {
        rows.push(sheet.drops(
            words::screens_size_of_everything(),
            "",
            scales,
            of_the_screen(name, |screen| &mut screen.scale),
        ));
    }

    rows.push(
        sheet
            .drops(
                words::screens_rotation(),
                words::screens_rotation_about(),
                turns,
                of_the_screen(name, |screen| &mut screen.turned),
            )
            .briefly(),
    );

    if several {
        rows.push(sheet.switch(
            words::screens_use_this(),
            "",
            of_the_screen(name, |screen| &mut screen.is_on),
        ));
    }

    rows
}

fn brightness(light: &Light) -> Row {
    let screen = light.screen.clone();

    Row::of(
        common::brightness(),
        "",
        Element::setting(
            common::brightness(),
            "",
            Setting::Slider {
                of: String::new(),
                number: sound::number_of(light.share()),
                slid: Rc::new(move |share| Message::Brighten(screen.clone(), share as f32)),
            },
            None,
        ),
    )
}

fn what_it_shows(sheet: &mut Sheet, app: &SettingsApp, picked: usize) -> Row {
    let screens = &app.screens;
    let name = screens.here[picked].name();
    let shown = of_the_screen(name, |screen| &mut screen.repeats);
    let wished = sheet.now(shown.clone());

    let another = |(at, known): (usize, &Known)| {
        let is_wished = wished.as_deref() == Some(known.name());
        let may_be_repeated =
            known.here.is_on && screens.repeated(known.name(), &app.settings) != Some(name);

        (at != picked && (is_wished || may_be_repeated)).then(|| {
            (
                words::screens_same_as(format!("{} · {}", at + 1, known.name())),
                Some(known.name().to_owned()),
            )
        })
    };
    let gone = wished
        .clone()
        .filter(|name| !screens.here.iter().any(|known| known.name() == name))
        .map(|name| (words::screens_same_as(&name), Some(name)));

    let options = std::iter::once((words::screens_own_desktop().to_owned(), None))
        .chain(screens.here.iter().enumerate().filter_map(another))
        .chain(gone)
        .collect();

    sheet
        .drops(
            words::screens_shows(),
            words::screens_shows_about(),
            options,
            shown,
        )
        .briefly()
}

fn of_games(sheet: &mut Sheet, screens: &Screens, known: &Known, fold: Fold) -> Vec<Row> {
    let name = known.name();
    let varies = [
        (words::screens_vrr_for_games(), Varies::ForGames),
        (words::screens_vrr_full_screen(), Varies::WhenFilled),
        (words::always(), Varies::Always),
        (words::never(), Varies::Never),
    ]
    .map(|(name, varies)| (name.to_owned(), varies));

    let mut rows = Vec::new();

    if known.here.may_vary {
        rows.push(sheet.drops(
            words::screens_vrr(),
            words::screens_vrr_about(),
            varies.into(),
            of_the_screen(name, |screen| &mut screen.varies),
        ));
    }

    if known.takes_hdr {
        let is_hdr = sheet.now(of_the_screen(name, |screen| &mut screen.is_hdr));

        rows.push(sheet.switch(
            "HDR",
            words::screens_hdr_about(),
            of_the_screen(name, |screen| &mut screen.is_hdr),
        ));

        if is_hdr {
            rows.push(sheet.number(
                words::screens_white_nits(),
                words::screens_white_nits_about(),
                Reach {
                    least: 80,
                    most: 500,
                    step: 10.0,
                    unit: "nits",
                },
                of_the_screen(name, |screen| &mut screen.white_nits),
            ));
        }
    }

    let mut further = vec![sheet.switch(
        words::screens_correct_colours(),
        words::screens_correct_colours_about(),
        of_the_screen(name, |screen| &mut screen.is_corrected),
    )];

    if sheet.now(of_the_screen(name, |screen| &mut screen.is_corrected)) {
        further.push(colour_profile(sheet, screens, known));
    }

    further.push(colour_of_white(sheet, name));

    if known.takes_range() {
        let ranges = [
            (words::screens_range_automatic(), ColourRange::Automatic),
            (words::screens_range_full(), ColourRange::Full),
            (words::screens_range_limited(), ColourRange::Limited),
        ]
        .map(|(name, range)| (name.to_owned(), range))
        .to_vec();

        further.push(sheet.drops(
            words::screens_range(),
            words::screens_range_about(),
            ranges,
            of_the_screen(name, |screen| &mut screen.range),
        ));
    }

    further.push(sheet.switch(
        words::screens_tearing(),
        words::screens_tearing_about(),
        of_the_screen(name, |screen| &mut screen.tears),
    ));

    let head = Head::of(
        words::advanced(),
        words::screens_advanced_about(),
        Vec::new(),
    );

    rows.push(Row::opening(head, fold, further));
    rows
}

fn colour_profile(sheet: &mut Sheet, screens: &Screens, known: &Known) -> Row {
    let screen = known.name();
    let chosen = sheet.now(of_the_screen(screen, |screen| &mut screen.profile));
    let rests = known.takes_hdr && sheet.now(of_the_screen(screen, |screen| &mut screen.is_hdr));

    let about = match (&chosen, rests) {
        (None, false) => words::screens_profile_about().to_owned(),
        (None, true) => words::screens_profile_about_resting().to_owned(),
        (Some(profile), false) => screens.profile_shown(profile),
        (Some(profile), true) => words::screens_profile_resting(screens.profile_shown(profile)),
    };

    let name = words::screens_profile();
    let undo = chosen
        .is_some()
        .then(|| Change::to(of_the_screen(screen, |screen| &mut screen.profile), None).into());

    Row::of(
        name,
        &about,
        Element::setting(
            name,
            &about,
            Setting::Press {
                text: words::choose_ellipsis().to_owned(),
                means: Some(Message::ChooseAColourProfile(screen.to_owned())),
            },
            undo,
        ),
    )
}

fn colour_of_white(sheet: &mut Sheet, screen: &str) -> Row {
    const OFFERED: [u32; 11] = [
        4000, 4500, 5000, 5500, 6000, 6500, 7000, 7500, 8000, 9000, 10_000,
    ];

    let white = of_the_screen(screen, |screen| &mut screen.white);
    let chosen = sheet.now(white.clone());
    let mut offered = OFFERED.to_vec();

    if let Some(chosen) = chosen
        && !offered.contains(&chosen)
    {
        offered.push(chosen);
        offered.sort_unstable();
    }

    let named = |kelvin: u32| {
        let kelvin = kelvin.clamp(*Screen::WHITES.start(), *Screen::WHITES.end());

        if kelvin == *Screen::WHITES.start() {
            words::screens_white_warm(kelvin)
        } else if kelvin == *Screen::WHITES.end() {
            words::screens_white_cool(kelvin)
        } else {
            words::screens_white_kelvin(kelvin)
        }
    };
    let options = std::iter::once((words::screens_white_own().to_owned(), None))
        .chain(
            offered
                .into_iter()
                .map(|kelvin| (named(kelvin), Some(kelvin))),
        )
        .collect();

    sheet.drops(
        words::screens_white(),
        words::screens_white_about(),
        options,
        white,
    )
}

fn resolution(known: &Known, wished: Option<WishedMode>, current: ModeHere) -> Row {
    let mut sizes: Vec<(i32, i32)> = Vec::new();

    for mode in &known.here.modes {
        let size = (mode.width, mode.height);

        if !sizes.contains(&size) {
            sizes.push(size);
        }
    }

    let best = sizes.first().copied();
    let chosen = wished.map_or(best, |mode| {
        Some((i32::from(mode.width), i32::from(mode.height)))
    });
    let named = |size: (i32, i32)| {
        if Some(size) == best {
            words::screens_resolution_best(size.1, size.0)
        } else {
            format!("{} × {}", size.0, size.1)
        }
    };
    let name = known.name().to_owned();

    let options = sizes
        .into_iter()
        .map(|size| {
            let mode = (Some(size) != best).then(|| mode_of(size, None)).flatten();

            (named(size), Some(size) == chosen, mode)
        })
        .collect();

    dropping(
        words::screens_resolution(),
        named(chosen.unwrap_or((current.width, current.height))),
        options,
        name,
        wished.is_some(),
    )
}

fn refresh(known: &Known, wished: Option<WishedMode>, current: ModeHere) -> Row {
    let best = known
        .here
        .modes
        .first()
        .map(|mode| (mode.width, mode.height));
    let size = wished
        .map(|mode| (i32::from(mode.width), i32::from(mode.height)))
        .or(best)
        .unwrap_or((current.width, current.height));
    let mut rates: Vec<i32> = known
        .here
        .modes
        .iter()
        .filter(|mode| (mode.width, mode.height) == size)
        .map(|mode| mode.millihertz)
        .collect();

    rates.sort_unstable();
    rates.dedup();
    rates.reverse();

    let hertz = |rate: i32| (f64::from(rate) / 10.0).round() / 100.0;
    let fastest = rates.first().copied();

    let named = |rate: i32| {
        let rate_text = vde_words::numbers().shortest(hertz(rate), 2);

        if Some(rate) == fastest {
            words::screens_refresh_fastest(rate_text)
        } else {
            format!("{rate_text} Hz")
        }
    };
    let chosen = wished
        .and_then(|mode| mode.hertz)
        .and_then(|wished| {
            let away = |rate: &i32| (f64::from(*rate) / 1000.0 - wished).abs();

            rates
                .iter()
                .copied()
                .min_by(|first, second| away(first).total_cmp(&away(second)))
        })
        .or(fastest);

    let options = rates
        .iter()
        .map(|rate| {
            let is_usual = Some(*rate) == fastest;
            let mode = if is_usual && Some(size) == best {
                None
            } else {
                mode_of(size, (!is_usual).then(|| hertz(*rate)))
            };

            (named(*rate), Some(*rate) == chosen, mode)
        })
        .collect();

    dropping(
        words::screens_refresh_rate(),
        named(chosen.unwrap_or(current.millihertz)),
        options,
        known.name().to_owned(),
        false,
    )
}

fn mode_of((width, height): (i32, i32), hertz: Option<f64>) -> Option<WishedMode> {
    Some(WishedMode {
        width: width.try_into().ok()?,
        height: height.try_into().ok()?,
        hertz,
    })
}

fn dropping(
    name: &str,
    text: String,
    options: Vec<(String, bool, Option<WishedMode>)>,
    screen: String,
    is_changed: bool,
) -> Row {
    let of_it = screen.clone();
    let menu = Rc::new(move || {
        let entries = options
            .iter()
            .map(|(name, is_chosen, mode)| Entry {
                means: Change::to(of_the_screen(&of_it, |screen| &mut screen.mode), *mode).into(),
                icon: if *is_chosen { Icon::Check } else { Icon::Blank },
                text: name.clone(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    });
    let undo = is_changed
        .then(|| Change::to(of_the_screen(&screen, |screen| &mut screen.mode), None).into());

    Row::of(
        name,
        "",
        Element::setting(
            name,
            "",
            Setting::Drops {
                text,
                drops: Drops::Menu(menu),
            },
            undo,
        ),
    )
}

#[cfg(test)]
mod tests {
    use vde_config::{ColourRange, Screen, Settings, Stands};
    use vde_core::{Point, Rect as Area};
    use vde_toolkit::{
        Before, Drops, Element, Setting, Steer, Stroke, Towards,
        wayland::{ModeHere, ScreenHere},
        widgets::Icon,
    };

    use super::{
        Known, Light, Paper, Rect, Screens, mode_of, of_games, of_the_screens, turned_by_the_tabs,
    };
    use crate::{
        Message, SettingsApp,
        colour_profiles::tests::{Folder, profile},
        sheet::{Fold, Row, Sheet},
        words,
    };

    fn standing_at(
        name: &str,
        (x, y): (i32, i32),
        (width, height): (i32, i32),
        scale: f64,
    ) -> Known {
        Known {
            here: ScreenHere {
                name: name.to_owned(),
                is_on: true,
                scale,
                at: Point { x, y },
                current: Some(ModeHere {
                    width,
                    height,
                    millihertz: 60_000,
                }),
                ..ScreenHere::default()
            },
            takes_hdr: false,
        }
    }

    fn screens() -> Screens {
        Screens {
            here: vec![
                standing_at("DP-1", (0, 0), (2560, 1440), 1.0),
                standing_at("DP-2", (2560, 0), (1920, 1080), 1.0),
            ],
            ..Screens::default()
        }
    }

    fn three_of_mixed_scales() -> Screens {
        Screens {
            here: vec![
                standing_at("eDP-1", (0, 400), (2560, 1600), 1.5),
                standing_at("DP-1", (1707, 0), (3840, 2160), 1.25),
                standing_at("DP-2", (4779, 648), (1920, 1080), 1.0),
            ],
            ..Screens::default()
        }
    }

    fn carry(screens: &mut Screens, settings: &Settings, name: &str, (x, y): (i32, i32)) {
        let map = screens.map(settings).unwrap();
        let Paper {
            size: (wide, tall), ..
        } = screens.paper.get();
        let pictured = map
            .screens
            .iter()
            .find(|screen| screen.name == name)
            .unwrap();

        let shown = map.shown(pictured.area, Rect::new(0.0, 0.0, wide, tall));
        let (across, down) = (
            (shown.x + shown.width / 2.0) / wide,
            (shown.y + shown.height / 2.0) / tall,
        );
        let scale = map.scale((wide, tall));

        screens.stroke(Stroke::Begins { across, down }, settings);
        screens.stroke(
            Stroke::Goes {
                across: across + x as f32 * scale / wide,
                down: down + y as f32 * scale / tall,
            },
            settings,
        );
    }

    fn drag(screens: &mut Screens, settings: &Settings, name: &str, by: (i32, i32)) {
        carry(screens, settings, name, by);
        screens.stroke(Stroke::Ends, settings);
    }

    fn lie(screens: &Screens, settings: &Settings) -> Vec<(i32, i32)> {
        screens
            .arranged(settings)
            .iter()
            .map(|(_, area)| (area.origin.x, area.origin.y))
            .collect()
    }

    fn stored(settings: &Settings, name: &str) -> Option<(i32, i32)> {
        match settings.screens.get(name)?.stands {
            Some(Stands::At(at)) => Some((at.x, at.y)),
            _ => None,
        }
    }

    #[test]
    fn each_screen_that_can_be_dimmed_has_a_light_of_its_own() {
        let mut screens = screens();

        screens
            .lights
            .become_known(vec![Light::of("DP-1", 0.8), Light::of("DP-2", 0.4)]);
        screens.brighten("DP-2".to_owned(), 0.5);

        let share = |name| screens.light_of(name).map(Light::share);

        assert_eq!(share("DP-1"), Some(0.8));
        assert_eq!(share("DP-2"), Some(0.5));
        assert_eq!(share("HDMI-A-1"), None);
    }

    #[test]
    fn screens_dragged_one_after_another_are_set_by_one_change_once_it_is_applied() {
        let mut screens = three_of_mixed_scales();
        let mut settings = Settings::default();

        drag(&mut screens, &settings, "DP-2", (-6000, 0));

        assert_eq!(screens.picked(), Some(2));
        assert_eq!(lie(&screens, &settings), [(1920, 400), (3627, 0), (0, 648)]);

        drag(&mut screens, &settings, "eDP-1", (0, -3000));

        let drafted = lie(&screens, &settings);

        assert_eq!(settings, Settings::default());

        let change = screens.apply(&settings).unwrap();

        change.make(&mut settings);

        assert_eq!(screens.draft, None);
        assert_eq!(lie(&screens, &settings), drafted);

        for (name, at) in ["eDP-1", "DP-1", "DP-2"].into_iter().zip(drafted) {
            assert_eq!(stored(&settings, name), Some(at));
        }

        assert!(screens.apply(&settings).is_none());
    }

    #[test]
    fn a_screen_follows_the_hand_and_shows_where_it_lands_while_the_others_stay() {
        let mut screens = screens();
        let settings = Settings::default();

        carry(&mut screens, &settings, "DP-2", (400, 700));

        let map = screens.map(&settings).unwrap();
        let hand = map.screens[1].area.origin;

        assert!(
            (hand.x - 2960).abs() < 10 && (hand.y - 700).abs() < 10,
            "{hand:?}"
        );
        assert!(map.screens[1].is_held && !map.screens[0].is_held);
        assert_eq!(map.screens[0].area, Area::new(0, 0, 2560, 1440));

        let lands = map.landing.unwrap().area.origin;

        assert_eq!((lands.x, lands.y), (2560, hand.y));
        assert_eq!(screens.draft, None);

        screens.stroke(Stroke::Ends, &settings);

        assert!(screens.map(&settings).unwrap().landing.is_none());
        assert_eq!(lie(&screens, &settings), [(0, 0), (2560, hand.y)]);
    }

    #[test]
    fn a_click_that_trembles_picks_a_screen_and_moves_none() {
        let mut screens = screens();
        let settings = Settings::default();

        drag(&mut screens, &settings, "DP-2", (20, 20));

        assert_eq!(screens.picked(), Some(1));
        assert_eq!(screens.draft, None);
    }

    #[test]
    fn the_screens_left_by_the_middle_one_move_up_to_each_other() {
        let at = |name, x| standing_at(name, (x, 0), (2560, 1440), 1.0);
        let mut screens = Screens {
            here: vec![at("DP-1", 0), at("DP-2", 2560), at("DP-3", 5120)],
            ..Screens::default()
        };
        let settings = Settings::default();

        drag(&mut screens, &settings, "DP-2", (-2560, -1500));

        assert_eq!(lie(&screens, &settings), [(0, 1440), (0, 0), (2560, 1440)]);

        drag(&mut screens, &settings, "DP-2", (6000, 1500));

        assert_eq!(lie(&screens, &settings), [(0, 0), (5120, 0), (2560, 0)]);

        drag(&mut screens, &settings, "DP-3", (6000, 0));

        assert_eq!(screens.draft, None);
    }

    #[test]
    fn what_is_put_back_where_it_was_leaves_nothing_to_apply() {
        let mut screens = screens();
        let settings = Settings::default();

        drag(&mut screens, &settings, "DP-2", (-5000, 0));

        assert!(screens.draft.is_some());

        drag(&mut screens, &settings, "DP-2", (5000, 0));

        assert_eq!(screens.draft, None);
    }

    #[test]
    fn a_screen_that_is_off_keeps_its_place_beside_those_that_are_arranged() {
        let mut screens = three_of_mixed_scales();
        let mut settings = Settings::default();

        for (name, at) in [
            ("eDP-1", (0, 400)),
            ("DP-1", (1707, 0)),
            ("DP-2", (4779, 648)),
        ] {
            settings.screens.entry(name.to_owned()).or_default().stands =
                Some(Stands::At(Point { x: at.0, y: at.1 }));
        }

        screens.here[0].here.is_on = false;
        screens.here[1].here.at = Point::default();
        screens.here[2].here.at = Point { x: 3072, y: 648 };

        drag(&mut screens, &settings, "DP-2", (-3072, 1500));
        screens.apply(&settings).unwrap().make(&mut settings);

        assert_eq!(stored(&settings, "eDP-1"), Some((0, 400)));
        assert_eq!(stored(&settings, "DP-1"), Some((1707, 0)));
        assert_eq!(stored(&settings, "DP-2"), Some((1707, 1728)));
    }

    #[test]
    fn screens_are_arranged_by_the_arrows_and_stand_there_once_enter_applies_them() {
        let mut screens = screens();
        let mut settings = Settings::default();

        screens.pick("DP-2".to_owned());

        assert_eq!(
            screens.told(&settings),
            "DP-2 is right of DP-1, aligned at the top"
        );

        let moves = |screens: &mut Screens, towards, settings: &Settings| {
            assert!(screens.steer(Steer::Moves(towards), settings).is_none());
        };

        moves(&mut screens, Towards::Left, &settings);

        assert_eq!(
            screens.told(&settings),
            "DP-2 is left of DP-1, aligned at the top. Press Enter to apply, Esc to reset."
        );

        moves(&mut screens, Towards::Down, &settings);

        assert!(screens.told(&settings).contains("centered"));

        screens.steer(Steer::Back, &settings);

        assert_eq!(
            screens.told(&settings),
            "DP-2 is right of DP-1, aligned at the top"
        );
        assert!(screens.steer(Steer::Takes, &settings).is_none());

        moves(&mut screens, Towards::Up, &settings);

        assert!(
            screens
                .told(&settings)
                .starts_with("DP-2 is above DP-1, aligned on the right")
        );

        screens
            .steer(Steer::Takes, &settings)
            .unwrap()
            .make(&mut settings);

        assert_eq!(stored(&settings, "DP-1"), Some((0, 1080)));
        assert_eq!(stored(&settings, "DP-2"), Some((640, 0)));
    }

    #[test]
    fn the_arrows_pick_the_screen_beside_while_shift_is_held() {
        let mut screens = screens();
        let settings = Settings::default();

        screens.pick("DP-2".to_owned());

        for (towards, picked) in [
            (Towards::Left, "DP-1"),
            (Towards::Right, "DP-2"),
            (Towards::Right, "DP-2"),
        ] {
            screens.steer(Steer::Sizes(towards), &settings);

            assert_eq!(screens.picked.as_deref(), Some(picked), "{towards:?}");
        }

        assert!(screens.draft.is_none());
    }

    #[test]
    fn a_screen_that_is_not_on_the_map_is_reached_by_its_name() {
        let app = |is_on: bool| {
            let mut screens = screens();

            screens.here[1].here.is_on = is_on;
            SettingsApp {
                screens,
                ..SettingsApp::default()
            }
        };
        let groups_of = |app: &SettingsApp| {
            let mut sheet = Sheet::of(&app.settings);

            of_the_screens(&mut sheet, app);
            sheet.groups.len()
        };
        let (all, one_off) = (app(true), app(false));

        assert_eq!(groups_of(&one_off), groups_of(&all) + 1);
        assert_eq!(turned_by_the_tabs(&all).unwrap().groups, 2..4);
        assert_eq!(turned_by_the_tabs(&one_off).unwrap().groups, 3..5);
    }

    #[test]
    fn what_is_drafted_is_dropped_where_the_screens_change_and_kept_where_they_do_not() {
        let settings = Settings::default();
        let drafted = || {
            let mut screens = three_of_mixed_scales();

            drag(&mut screens, &settings, "DP-2", (-6000, 0));

            assert!(screens.draft.is_some());
            screens
        };

        let change = |change: fn(&mut Vec<Known>)| {
            let mut screens = drafted();

            let mut here = screens.here.clone();

            change(&mut here);
            carry(&mut screens, &settings, "DP-1", (500, 500));
            screens.become_here(here);
            (screens.draft.is_some(), screens.held.is_some())
        };

        assert_eq!(change(|_| {}), (true, true));
        assert_eq!(change(|here| here[0].takes_hdr = true), (true, true));
        assert_eq!(change(|here| _ = here.pop()), (false, false));
        assert_eq!(change(|here| here[0].here.is_on = false), (false, false));
        assert_eq!(change(|here| here[0].here.scale = 2.0), (false, false));

        let mut screens = drafted();
        let mut repeating = settings.clone();

        screens.mind(&repeating);

        assert!(screens.draft.is_some());

        repeating
            .screens
            .entry("DP-2".to_owned())
            .or_default()
            .repeats = Some("DP-1".to_owned());
        screens.mind(&repeating);

        assert!(screens.draft.is_none());
    }

    #[test]
    fn a_screen_that_repeats_another_lies_on_it_in_the_map_and_is_never_the_main_one() {
        let mut screens = screens();
        let mut settings = Settings::default();

        let second = settings.screens.entry("DP-2".to_owned()).or_default();

        second.repeats = Some("DP-1".to_owned());
        second.is_main = true;
        screens.pick("DP-2".to_owned());

        let map = screens.map(&settings).unwrap();

        assert_eq!(map.screens.len(), 1);
        assert_eq!(map.screens[0].numbers, "1 · 2");
        assert_eq!(map.picked, Some(0));
        assert_eq!(map.whole, Area::new(0, 0, 2560, 1440));
        assert_eq!(screens.main(&settings), Some(0));

        screens.here[0].here.is_on = false;

        assert_eq!(screens.map(&settings).unwrap().screens[0].numbers, "2");
        assert_eq!(screens.main(&settings), Some(1));
    }

    #[test]
    fn a_mode_is_asked_for_with_its_rate_or_the_fastest() {
        let mode = mode_of((2560, 1440), Some(59.95)).unwrap();

        assert_eq!(mode.to_string(), "2560x1440@59.95");
        assert_eq!(
            mode_of((2560, 1440), None).unwrap().to_string(),
            "2560x1440"
        );
    }

    #[test]
    fn a_map_whose_picked_screen_is_off_marks_none() {
        let screen = |name: &str, x, is_on| Known {
            here: ScreenHere {
                name: name.to_owned(),
                is_on,
                scale: 1.0,
                at: Point { x, y: 0 },
                current: Some(ModeHere {
                    width: 1920,
                    height: 1080,
                    millihertz: 60_000,
                }),
                ..ScreenHere::default()
            },
            takes_hdr: false,
        };
        let settings = Settings::default();

        for off in 0..3 {
            let names = ["DP-1", "DP-2", "DP-3"];
            let here = names
                .iter()
                .enumerate()
                .map(|(at, name)| screen(name, at as i32 * 1920, at != off))
                .collect();
            let mut screens = Screens {
                here,
                ..Screens::default()
            };

            screens.pick(names[off].to_owned());

            assert_eq!(screens.map(&settings).unwrap().picked, None);

            for (shown, at) in (0..3).filter(|at| *at != off).enumerate() {
                screens.pick(names[at].to_owned());

                assert_eq!(screens.map(&settings).unwrap().picked, Some(shown));
            }
        }
    }

    #[test]
    fn the_colour_range_choice_is_shown_only_for_hdmi_and_changes_the_setting() {
        let known = |name: &str| Known {
            here: ScreenHere {
                name: name.to_owned(),
                is_on: true,
                scale: 1.0,
                current: Some(ModeHere {
                    width: 1920,
                    height: 1080,
                    millihertz: 60_000,
                }),
                ..ScreenHere::default()
            },
            takes_hdr: false,
        };
        let mut settings = Settings::default();

        let mut sheet = Sheet::of(&settings);

        assert!(
            all_of_games(&mut sheet, &Screens::default(), &known("DP-1"))
                .iter()
                .all(|row| row.name != words::screens_range())
        );

        let rows = all_of_games(&mut sheet, &Screens::default(), &known("HDMI-A-1"));
        let row = rows
            .into_iter()
            .find(|row| row.name == words::screens_range())
            .expect("colour range row is shown for HDMI");

        let Element::Setting {
            control:
                Setting::Drops {
                    drops: Drops::Menu(menu),
                    ..
                },
            ..
        } = row.element
        else {
            panic!("colour range is not a choice");
        };
        let options = menu().remove(0);

        assert_eq!(options.len(), 3);
        assert_eq!(options[0].icon, Icon::Check);

        for (at, expected) in [(1, ColourRange::Full), (2, ColourRange::Limited)] {
            let Message::Change(change) = &options[at].means else {
                panic!("choice option does not change settings");
            };

            change.make(&mut settings);

            assert_eq!(settings.screens["HDMI-A-1"].range, expected);
        }
    }

    fn all_of_games(sheet: &mut Sheet, screens: &Screens, known: &Known) -> Vec<Row> {
        let fold = Fold {
            key: "advanced".to_owned(),
            is_open: true,
            turned: Message::Ready,
        };
        let rows = of_games(sheet, screens, known, fold);

        sheet.group("", rows);
        sheet.groups.pop().unwrap().every_row()
    }

    fn rows_of(screens: &Screens, settings: &Settings, takes_hdr: bool) -> Vec<Row> {
        let known = Known {
            takes_hdr,
            ..Known::made_up("DP-1", "Panel")
        };
        let mut sheet = Sheet::of(settings);

        all_of_games(&mut sheet, screens, &known)
    }

    fn with(screen: Screen) -> Settings {
        let mut settings = Settings::default();

        settings.screens.insert("DP-1".to_owned(), screen);
        settings
    }

    fn row<'a>(rows: &'a [Row], name: &str) -> Option<&'a Row> {
        rows.iter().find(|row| row.name == name)
    }

    #[test]
    fn a_refresh_that_varies_is_offered_only_for_a_screen_that_can() {
        let settings = Settings::default();

        for may_vary in [true, false] {
            let mut known = Known::made_up("DP-1", "Panel");

            known.here.may_vary = may_vary;

            let rows = all_of_games(&mut Sheet::of(&settings), &Screens::default(), &known);

            assert_eq!(row(&rows, words::screens_vrr()).is_some(), may_vary);
            assert!(row(&rows, words::screens_tearing()).is_some());
        }
    }

    #[test]
    fn the_profile_is_offered_only_while_colours_are_corrected_and_the_white_always() {
        let screens = Screens::default();

        for is_corrected in [true, false] {
            let settings = with(Screen {
                is_corrected,
                ..Screen::default()
            });
            let rows = rows_of(&screens, &settings, false);

            assert_eq!(row(&rows, words::screens_profile()).is_some(), is_corrected);
            assert!(row(&rows, words::screens_white()).is_some());
        }
    }

    #[test]
    fn a_profile_is_told_by_its_name_and_can_be_put_back_to_the_screens_own() {
        let folder = Folder::new("row");

        std::fs::write(
            folder.0.join("panel.icc"),
            profile(2.4, Some("Studio panel")),
        )
        .unwrap();

        let screens = Screens::with_profiles_in(Some(folder.0.clone()));
        let chosen = Screen {
            profile: Some("panel.icc".to_owned()),
            ..Screen::default()
        };
        let mut settings = with(chosen.clone());

        let rows = rows_of(&screens, &settings, false);
        let found = row(&rows, words::screens_profile()).unwrap();

        assert_eq!(found.about, "Studio panel");

        let Element::Setting {
            control: Setting::Press { means, .. },
            before,
            ..
        } = &found.element
        else {
            panic!("the profile is not chosen by a button");
        };

        assert!(matches!(means, Some(Message::ChooseAColourProfile(screen)) if screen == "DP-1"));

        let Some(Before {
            means: Message::Change(back),
            ..
        }) = before
        else {
            panic!("there is no way back");
        };

        back.make(&mut settings);

        assert_eq!(settings.screens["DP-1"].profile, None);

        let rows = rows_of(&screens, &settings, false);
        let found = row(&rows, words::screens_profile()).unwrap();

        assert_eq!(found.about, words::screens_profile_about());
        assert!(matches!(
            &found.element,
            Element::Setting { before: None, .. }
        ));
    }

    #[test]
    fn with_hdr_the_profile_stays_and_says_that_it_rests() {
        let screens = Screens::default();
        let about = |screen: Screen, takes_hdr| {
            let rows = rows_of(&screens, &with(screen), takes_hdr);

            row(&rows, words::screens_profile()).unwrap().about.clone()
        };
        let hdr = Screen {
            is_hdr: true,
            ..Screen::default()
        };
        let named = Screen {
            profile: Some("panel.icc".to_owned()),
            ..hdr.clone()
        };

        assert_eq!(
            about(hdr.clone(), true),
            words::screens_profile_about_resting()
        );
        assert_eq!(
            about(named, true),
            words::screens_profile_resting("panel.icc")
        );
        assert_eq!(about(hdr, false), words::screens_profile_about());
    }

    #[test]
    fn a_white_is_chosen_from_warm_to_cool_and_given_back() {
        let white = |settings: &Settings| {
            let rows = rows_of(&Screens::default(), settings, false);
            let found = rows
                .into_iter()
                .find(|row| row.name == words::screens_white())
                .unwrap();
            let Element::Setting {
                control: Setting::Drops { text, drops },
                before,
                ..
            } = found.element
            else {
                panic!("the white is not dropped from a list");
            };
            let Drops::Menu(menu) = drops else {
                panic!("the white is no menu");
            };

            (text, menu().concat(), before.map(|undo| undo.means))
        };
        let mut settings = Settings::default();

        let (text, entries, undo) = white(&settings);

        assert_eq!(text, words::screens_white_own());
        assert!(undo.is_none());
        assert_eq!(entries.len(), 12);
        assert_eq!(entries[1].text, words::screens_white_warm(4000));
        assert_eq!(entries[11].text, words::screens_white_cool(10_000));

        entries[3].means.clone().made(&mut settings);

        assert_eq!(settings.screens["DP-1"].white, Some(5000));

        let (text, _, undo) = white(&settings);

        assert_eq!(text, words::screens_white_kelvin(5000));

        undo.unwrap().made(&mut settings);

        assert_eq!(settings.screens["DP-1"].white, None);

        let written = with(Screen {
            white: Some(5300),
            ..Screen::default()
        });
        let (text, entries, _) = white(&written);

        assert_eq!(text, words::screens_white_kelvin(5300));
        assert_eq!(entries.len(), 13);
    }

    impl Message {
        fn made(self, settings: &mut Settings) {
            let Self::Change(change) = self else {
                panic!("it changes no setting");
            };

            change.make(settings);
        }
    }
}
