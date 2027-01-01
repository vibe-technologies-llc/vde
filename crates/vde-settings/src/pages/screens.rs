use std::{
    cell::RefCell, collections::BTreeMap, fs, ops::Range, path::PathBuf, rc::Rc, thread,
    time::Duration,
};

use vde_config::{
    ColourRange, Screen, Settings, Stands, Varies, WishedMode, X11Scale, repeated_by,
};
use vde_connections::sound;
use vde_core::{Point, Rect as Area, Size as Covered, Turn};
use vde_edid::Edid;
use vde_status::{Light, Lights, LightsShown};
use vde_toolkit::{
    Drawn, Drops, Element, Post, Setting, Steer, Steered, Stroke, Tone, Towards,
    wayland::{ModeHere, ScreenHere, screens_here},
    widgets::{Entry, Icon, Ink, Rect, Size, Sketch, mixed},
};
use vde_words::common;

use crate::{
    Message, SettingsApp, colour_profiles,
    sheet::{Change, Lens, Reach, Row, Sheet},
    words,
};

const MAP: f32 = 236.0;
const SEEN_AS: (f32, f32) = (860.0, MAP);
const NEAR: i32 = 80;

#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub(crate) here: ScreenHere,
    pub(crate) takes_hdr: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    at: usize,
    from: (f32, f32),
    moved: Point,
}

#[derive(Debug, Default)]
pub struct Screens {
    pub here: Vec<Known>,
    picked: Option<String>,
    held: Option<Held>,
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

struct Map {
    screens: Vec<(Area, String, String, bool)>,
    picked: Option<usize>,
    whole: Area,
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
        let is_as_it_was = here.len() == self.here.len()
            && here
                .iter()
                .zip(&self.here)
                .all(|(now, before)| now.name() == before.name());

        if !is_as_it_was {
            self.held = None;
        }

        self.here = here;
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

    fn map(&self, settings: &Settings) -> Option<Map> {
        let picked = self.picked()?;
        let main = self.main(settings);
        let standing = self.standing(settings);
        let whole = standing
            .iter()
            .map(|at| self.here[*at].here.area())
            .reduce(joined)?;
        let picked = self
            .repeated(self.here[picked].name(), settings)
            .and_then(|name| self.here.iter().position(|known| known.name() == name))
            .unwrap_or(picked);

        let screens = standing
            .iter()
            .map(|at| (*at, &self.here[*at]))
            .map(|(at, known)| {
                let area = known.here.area();
                let mode = known.here.current.unwrap_or_default();
                let area = match self.held {
                    Some(held) if held.at == at => moved(area, held.moved),
                    _ => area,
                };

                (
                    area,
                    self.numbers_shown_on(at, settings),
                    format!("{} · {} × {}", known.name(), mode.width, mode.height),
                    main == Some(at),
                )
            })
            .collect();

        Some(Map {
            screens,
            picked: standing.iter().position(|at| *at == picked),
            whole,
        })
    }

    pub fn stroke(&mut self, stroke: Stroke, settings: &Settings) -> Option<Change> {
        let map = self.map(settings)?;

        match stroke {
            Stroke::Begins { across, down } => {
                let at = map.at(across, down)?;
                let at = self.standing(settings).get(at).copied()?;

                self.picked = Some(self.here[at].here.name.clone());
                self.held = Some(Held {
                    at,
                    from: (across, down),
                    moved: Point::default(),
                });
                None
            }

            Stroke::Goes { across, down } => {
                let held = self.held.as_mut()?;
                let (from, to) = (map.put(held.from), map.put((across, down)));

                held.moved = Point {
                    x: to.x - from.x,
                    y: to.y - from.y,
                };
                None
            }

            Stroke::Ends => {
                let held = self.held.take()?;

                (held.moved != Point::default() && map.screens.len() > 1)
                    .then(|| self.put(held, settings))
            }

            Stroke::Over { .. } => None,
        }
    }

    pub fn steer(&mut self, steer: Steer, settings: &Settings) -> Option<Change> {
        match steer {
            Steer::Moves(towards) => {
                let (at, others) = self.picked_among(settings)?;
                let area = self.here[at].here.area();
                let moved_already = match self.held {
                    Some(held) if held.at == at => held.moved,
                    _ => Point::default(),
                };

                let next = next_beside(moved(area, moved_already), &others, towards)?;

                self.held = Some(Held {
                    at,
                    from: (0.0, 0.0),
                    moved: Point {
                        x: next.x - area.origin.x,
                        y: next.y - area.origin.y,
                    },
                });
                None
            }

            Steer::Takes => {
                let held = self.held.take()?;

                (held.moved != Point::default()).then(|| self.put(held, settings))
            }

            Steer::Back => {
                self.held = None;
                None
            }

            Steer::Sizes(_) => None,
        }
    }

    fn picked_among(&self, settings: &Settings) -> Option<(usize, Vec<Area>)> {
        let standing = self.standing(settings);
        let picked = *standing.get(self.map(settings)?.picked?)?;

        let others: Vec<Area> = standing
            .into_iter()
            .filter(|at| *at != picked)
            .map(|at| self.here[at].here.area())
            .collect();

        (!others.is_empty()).then_some((picked, others))
    }

    fn told(&self, settings: &Settings) -> String {
        let Some((at, others)) = self.picked_among(settings) else {
            return String::new();
        };
        let held = self.held.filter(|held| held.at == at);
        let area = held.map_or_else(
            || self.here[at].here.area(),
            |held| moved(self.here[at].here.area(), held.moved),
        );

        let nearest = self
            .standing(settings)
            .into_iter()
            .filter(|other| *other != at)
            .zip(others)
            .min_by_key(|(_, other)| apart(area, *other));

        let Some((other, against)) = nearest else {
            return String::new();
        };

        let stands = stands_to(
            (area, self.here[at].name()),
            (against, self.here[other].name()),
        );

        match held {
            Some(_) => words::screens_steer_pending(stands),
            None => stands,
        }
    }

    fn put(&self, held: Held, settings: &Settings) -> Change {
        let others: Vec<(String, Area)> = self
            .standing(settings)
            .into_iter()
            .filter(|at| *at != held.at)
            .map(|at| (self.here[at].name().to_owned(), self.here[at].here.area()))
            .collect();
        let around: Vec<Area> = others.iter().map(|(_, area)| *area).collect();

        let known = &self.here[held.at];
        let at = beside(moved(known.here.area(), held.moved), &around);

        let stands: Vec<(String, Point)> = others
            .into_iter()
            .map(|(name, area)| (name, area.origin))
            .chain([(known.name().to_owned(), at)])
            .collect();

        Change::by(move |settings| {
            for (name, at) in &stands {
                settings.screens.entry(name.clone()).or_default().stands = Some(Stands::At(*at));
            }
        })
    }
}

impl Map {
    fn scale(&self, within: (f32, f32)) -> f32 {
        const FILLS: f32 = 0.66;

        let share = |room: f32, length: i32| room * FILLS / length.max(1) as f32;

        share(within.0, self.whole.size.width).min(share(within.1, self.whole.size.height))
    }

    fn put(&self, (across, down): (f32, f32)) -> Point {
        let (wide, tall) = SEEN_AS;
        let scale = self.scale(SEEN_AS);

        Point {
            x: (across * wide / scale) as i32,
            y: (down * tall / scale) as i32,
        }
    }

    fn shown(&self, area: Area, within: Rect) -> Rect {
        let across = within.width / SEEN_AS.0;
        let scale = self.scale(SEEN_AS) * across;
        let down = within.height / SEEN_AS.1 / across;
        let middle = |from: i32, length: i32| from as f32 + length as f32 / 2.0;
        let (middle_x, middle_y) = (
            middle(self.whole.origin.x, self.whole.size.width),
            middle(self.whole.origin.y, self.whole.size.height),
        );

        let scale_down = scale * down;

        Rect::new(
            (within.x + within.width / 2.0 + (area.origin.x as f32 - middle_x) * scale).round(),
            (within.y + within.height / 2.0 + (area.origin.y as f32 - middle_y) * scale_down)
                .round(),
            (area.size.width as f32 * scale).round(),
            (area.size.height as f32 * scale_down).round(),
        )
    }

    fn at(&self, across: f32, down: f32) -> Option<usize> {
        let within = Rect::new(0.0, 0.0, 1.0, 1.0);

        self.screens
            .iter()
            .rposition(|(area, ..)| self.shown_in_shares(*area, within).holds(across, down))
    }

    fn shown_in_shares(&self, area: Area, _: Rect) -> Rect {
        let within = Rect::new(0.0, 0.0, SEEN_AS.0, SEEN_AS.1);
        let shown = self.shown(area, within);

        Rect::new(
            shown.x / SEEN_AS.0,
            shown.y / SEEN_AS.1,
            shown.width / SEEN_AS.0,
            shown.height / SEEN_AS.1,
        )
    }

    fn draw(&self, within: Rect, on: &mut Sketch<'_>) {
        const APART: f32 = 18.0;

        let wear = *on.wear;
        let radius = on.of(11.0);
        let thin = on.thin();
        let ground = mixed(wear.ground, wear.floor, 0.6);
        let dot = on.of(1.5);
        let apart = on.of(APART);

        on.fill(within, ground, radius);

        for row in 1..(within.height / apart) as usize {
            for column in 1..(within.width / apart) as usize {
                let at = Rect::new(
                    within.x + column as f32 * apart,
                    within.y + row as f32 * apart,
                    dot,
                    dot,
                );

                on.fill(at, wear.line, 0.0);
            }
        }

        on.border(within, wear.line, radius, thin);

        let outer = on.clip_within(within);

        for (place, screen) in self.screens.iter().enumerate() {
            if Some(place) != self.picked {
                self.draw_a_screen(screen, false, within, on);
            }
        }

        if let Some(screen) = self.picked.and_then(|picked| self.screens.get(picked)) {
            self.draw_a_screen(screen, true, within, on);
        }

        on.clip_to(outer);
    }

    fn draw_a_screen(
        &self,
        (area, number, about, is_main): &(Area, String, String, bool),
        is_picked: bool,
        within: Rect,
        on: &mut Sketch<'_>,
    ) {
        const BAR: f32 = 8.0;

        let wear = *on.wear;
        let rect = self.shown(*area, within).inset(on.of(1.0));
        let radius = on.of(7.0);
        let thick = on.of(2.0);
        let (ground, edge) = if is_picked {
            (mixed(wear.ground, wear.accent, 0.2), wear.accent)
        } else {
            (wear.lifted, wear.off)
        };
        let half = (rect.height / 2.0).round();
        let height = on.of(26.0);

        let above = Rect {
            y: rect.y + half - height,
            height,
            ..rect
        };
        let aside = on.of(8.0);
        let below = Rect {
            x: rect.x + aside,
            y: rect.y + half,
            width: rect.width - 2.0 * aside,
            height,
        };

        on.fill(rect, ground, radius);

        if *is_main {
            let bar = on.of(BAR);

            on.fill(
                Rect {
                    x: rect.x + thick,
                    y: rect.bottom() - bar,
                    width: rect.width - 2.0 * thick,
                    height: bar - thick,
                },
                mixed(ground, wear.accent, 0.7),
                0.0,
            );
        }

        on.border(rect, edge, radius, thick);
        on.middle(
            above,
            number,
            Ink::of(wear.text, ground).sized(Size::Large).bold(),
        );
        on.middle(below, about, Ink::of(wear.faint, ground).small());
    }
}

fn joined(first: Area, second: Area) -> Area {
    let origin = Point {
        x: first.origin.x.min(second.origin.x),
        y: first.origin.y.min(second.origin.y),
    };

    Area {
        origin,
        size: Covered {
            width: first.right().max(second.right()) - origin.x,
            height: first.bottom().max(second.bottom()) - origin.y,
        },
    }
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

fn beside(area: Area, others: &[Area]) -> Point {
    let Covered { width, height } = area.size;
    let along = |at: i32, length: i32, from: i32, until: i32| {
        let inner = at.clamp(from - length + NEAR, until - NEAR);
        let ends = [from, until - length];

        ends.into_iter()
            .find(|end| (end - inner).abs() < NEAR)
            .unwrap_or(inner)
    };

    let overlaps = |at: Point| {
        others.iter().any(|other| {
            at.x < other.right()
                && other.origin.x < at.x + width
                && at.y < other.bottom()
                && other.origin.y < at.y + height
        })
    };

    others
        .iter()
        .flat_map(|other| {
            let y = along(area.origin.y, height, other.origin.y, other.bottom());
            let x = along(area.origin.x, width, other.origin.x, other.right());

            [
                Point {
                    x: other.origin.x - width,
                    y,
                },
                Point {
                    x: other.right(),
                    y,
                },
                Point {
                    x,
                    y: other.origin.y - height,
                },
                Point {
                    x,
                    y: other.bottom(),
                },
            ]
        })
        .filter(|at| !overlaps(*at))
        .min_by_key(|at| {
            let (x, y) = (
                i64::from(at.x - area.origin.x),
                i64::from(at.y - area.origin.y),
            );

            x * x + y * y
        })
        .unwrap_or(area.origin)
}

fn apart(one: Area, two: Area) -> i64 {
    let across = i64::from(
        (two.origin.x - one.right())
            .max(one.origin.x - two.right())
            .max(0),
    );
    let down = i64::from(
        (two.origin.y - one.bottom())
            .max(one.origin.y - two.bottom())
            .max(0),
    );

    across * across + down * down
}

fn next_beside(area: Area, others: &[Area], towards: Towards) -> Option<Point> {
    const ASIDE_COUNTS: i64 = 3;

    let Covered { width, height } = area.size;
    let lined_up = |from: i32, until: i32, length: i32| {
        [from, from + (until - from - length) / 2, until - length]
    };

    let overlaps = |at: Point| {
        others.iter().any(|other| {
            at.x < other.right()
                && other.origin.x < at.x + width
                && at.y < other.bottom()
                && other.origin.y < at.y + height
        })
    };

    others
        .iter()
        .flat_map(|other| {
            let beside = lined_up(other.origin.y, other.bottom(), height)
                .into_iter()
                .flat_map(|y| [other.origin.x - width, other.right()].map(|x| Point { x, y }));
            let above_or_below = lined_up(other.origin.x, other.right(), width)
                .into_iter()
                .flat_map(|x| [other.origin.y - height, other.bottom()].map(|y| Point { x, y }));

            beside.chain(above_or_below)
        })
        .filter(|at| !overlaps(*at))
        .filter_map(|at| {
            let (x, y) = (at.x - area.origin.x, at.y - area.origin.y);

            let (along, aside) = match towards {
                Towards::Left => (-x, y),
                Towards::Right => (x, y),
                Towards::Up => (-y, x),
                Towards::Down => (y, x),
            };

            (along > 0).then(|| (i64::from(along) + ASIDE_COUNTS * i64::from(aside.abs()), at))
        })
        .min_by_key(|(far, at)| (*far, at.x, at.y))
        .map(|(_, at)| at)
}

fn stands_to((area, screen): (Area, &str), (other, name): (Area, &str)) -> String {
    let level = |from: i32, length: i32| 2 * from + length;
    let tops = area.origin.y == other.origin.y;
    let middles =
        level(area.origin.y, area.size.height) == level(other.origin.y, other.size.height);
    let bottoms = area.bottom() == other.bottom();

    if area.right() <= other.origin.x || area.origin.x >= other.right() {
        let is_left = area.right() <= other.origin.x;

        match (is_left, tops, middles, bottoms) {
            (true, true, ..) => words::screens_left_tops_level(name, screen),
            (true, _, true, _) => words::screens_left_middles_level(name, screen),
            (true, .., true) => words::screens_left_bottoms_level(name, screen),
            (true, ..) => words::screens_left(name, screen),
            (false, true, ..) => words::screens_right_tops_level(name, screen),
            (false, _, true, _) => words::screens_right_middles_level(name, screen),
            (false, .., true) => words::screens_right_bottoms_level(name, screen),
            (false, ..) => words::screens_right(name, screen),
        }
    } else if area.bottom() <= other.origin.y {
        words::screens_above(name, screen)
    } else {
        words::screens_below(name, screen)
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

    let of_x11 = sheet.choice(
        words::screens_x11(),
        words::screens_x11_about(),
        &[
            (words::screens_x11_sharp(), X11Scale::Sharp),
            (words::screens_x11_stretched(), X11Scale::Stretched),
        ],
        |settings| &mut settings.windows.x11_scale,
    );

    sheet.group("", vec![of_x11]);
}

pub fn turned_by_the_tabs(app: &SettingsApp) -> Option<Turned> {
    const THE_MAP_AND_THE_TABS: usize = 2;
    const OF_ONE_SCREEN: usize = 2;

    let screens = &app.screens;
    let place = screens.picked().filter(|_| screens.here.len() > 1)?;

    screens.map(&app.settings)?;
    Some(Turned {
        groups: THE_MAP_AND_THE_TABS..THE_MAP_AND_THE_TABS + OF_ONE_SCREEN,
        place,
        name: screens.here[place].name().to_owned(),
    })
}

fn of_the_screens(sheet: &mut Sheet, app: &SettingsApp) {
    let screens = &app.screens;
    let (Some(picked), Some(map)) = (screens.picked(), screens.map(&app.settings)) else {
        return;
    };
    let several = screens.here.len() > 1;
    let map = Element::Drawn(Drawn {
        wide: None,
        tall: MAP,
        draw: Rc::new(move |within, on| map.draw(within, on)),
    })
    .stroked(Message::Stroke);

    let map = if several {
        map.steered(Steered {
            key: "screens".to_owned(),
            name: words::screens_arrange().to_owned(),
            told: screens.told(&app.settings),
            is_holding: screens.held.is_some(),
            said: Rc::new(Message::Steer),
        })
    } else {
        map
    };
    let hint = if screens.held.is_some() {
        words::screens_steer_keys()
    } else if several {
        words::screens_main_strip_hint()
    } else {
        words::screens_another_hint()
    };

    sheet.free(
        "",
        Element::column(vec![
            map,
            Element::row(vec![
                Element::toned(hint, Tone::Faint),
                Element::Spread,
                Element::button(words::screens_show_numbers(), Message::ShowTheNumbers),
            ]),
        ]),
    );

    if several {
        sheet.free("", tabs(screens, picked));
    }

    let known = &screens.here[picked];
    let rows = of_the_picture(sheet, app, picked, known);
    let title = words::screens_tab_title(known.label(), picked + 1);
    let games = of_games(sheet, screens, known);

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
    ];
    let turns = [
        (words::turn_upright(), Turn::Upright),
        (words::edge_left(), Turn::ThreeQuarters),
        (words::edge_right(), Turn::Quarter),
        (words::turn_upside_down(), Turn::Half),
    ];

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
        rows.push(sheet.choice(
            words::screens_size_of_everything(),
            "",
            &scales,
            of_the_screen(name, |screen| &mut screen.scale),
        ));
    }

    rows.push(sheet.choice(
        words::screens_rotation(),
        words::screens_rotation_about(),
        &turns,
        of_the_screen(name, |screen| &mut screen.turned),
    ));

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

    sheet.drops(
        words::screens_shows(),
        words::screens_shows_about(),
        options,
        shown,
    )
}

fn of_games(sheet: &mut Sheet, screens: &Screens, known: &Known) -> Vec<Row> {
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

    rows.push(sheet.switch(
        words::screens_tearing(),
        words::screens_tearing_about(),
        of_the_screen(name, |screen| &mut screen.tears),
    ));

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

    if known.takes_range() {
        let ranges = [
            (words::screens_range_automatic(), ColourRange::Automatic),
            (words::screens_range_full(), ColourRange::Full),
            (words::screens_range_limited(), ColourRange::Limited),
        ];

        rows.push(sheet.choice(
            words::screens_range(),
            words::screens_range_about(),
            &ranges,
            of_the_screen(name, |screen| &mut screen.range),
        ));
    }

    rows.push(sheet.switch(
        words::screens_correct_colours(),
        words::screens_correct_colours_about(),
        of_the_screen(name, |screen| &mut screen.is_corrected),
    ));

    if sheet.now(of_the_screen(name, |screen| &mut screen.is_corrected)) {
        rows.push(colour_profile(sheet, screens, known));
    }

    rows.push(colour_of_white(sheet, name));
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
    };

    use super::{Known, Light, Screens, beside, mode_of, of_games};
    use crate::{
        Message,
        colour_profiles::tests::{Folder, profile},
        sheet::{Row, Sheet},
        words,
    };

    fn screens() -> Screens {
        let known = |name: &str, x, width, height| Known {
            here: ScreenHere {
                name: name.to_owned(),
                is_on: true,
                scale: 1.0,
                at: Point { x, y: 0 },
                current: Some(ModeHere {
                    width,
                    height,
                    millihertz: 60_000,
                }),
                ..ScreenHere::default()
            },
            takes_hdr: false,
        };

        Screens {
            here: vec![
                known("DP-1", 0, 2560, 1440),
                known("DP-2", 2560, 1920, 1080),
            ],
            ..Screens::default()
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
    fn a_screen_let_go_of_lies_against_the_nearest_edge_of_another() {
        let first = Area::new(0, 0, 2560, 1440);

        for (dropped, at) in [
            (Area::new(2700, 330, 1920, 1080), (2560, 360)),
            (Area::new(-2300, 20, 1920, 1080), (-1920, 0)),
            (Area::new(300, 1300, 1920, 1080), (300, 1440)),
            (Area::new(700, -900, 1920, 1080), (640, -1080)),
        ] {
            let put = beside(dropped, &[first]);

            assert_eq!((put.x, put.y), at);
        }
    }

    #[test]
    fn a_screen_is_picked_and_dragged_to_the_other_side() {
        let mut screens = screens();
        let mut settings = Settings::default();

        assert!(
            screens
                .stroke(
                    Stroke::Begins {
                        across: 0.65,
                        down: 0.4
                    },
                    &settings
                )
                .is_none()
        );
        assert_eq!(screens.picked(), Some(1));

        screens.stroke(
            Stroke::Goes {
                across: 0.2,
                down: 0.4,
            },
            &settings,
        );
        screens
            .stroke(Stroke::Ends, &settings)
            .unwrap()
            .make(&mut settings);

        let Some(Stands::At(at)) = settings.screens["DP-2"].stands else {
            panic!("it stands nowhere");
        };

        assert!(at.x < 0, "{at:?}");
        assert_eq!(
            settings.screens["DP-1"].stands,
            Some(Stands::At(Point { x: 0, y: 0 }))
        );
    }

    #[test]
    fn a_screen_is_arranged_by_the_arrows_and_stands_there_once_enter_takes_it() {
        let mut screens = screens();
        let mut settings = Settings::default();

        screens.pick("DP-2".to_owned());

        assert_eq!(
            screens.told(&settings),
            "DP-2 is right of DP-1, aligned at the top"
        );

        assert!(
            screens
                .steer(Steer::Moves(Towards::Left), &settings)
                .is_none()
        );
        assert_eq!(
            screens.told(&settings),
            "DP-2 is left of DP-1, aligned at the top. Press Enter to apply, Esc to cancel."
        );

        screens.steer(Steer::Moves(Towards::Down), &settings);

        assert!(screens.told(&settings).contains("centered"));

        screens.steer(Steer::Back, &settings);

        assert_eq!(
            screens.told(&settings),
            "DP-2 is right of DP-1, aligned at the top"
        );
        assert!(screens.steer(Steer::Takes, &settings).is_none());

        screens.steer(Steer::Moves(Towards::Up), &settings);
        screens
            .steer(Steer::Takes, &settings)
            .unwrap()
            .make(&mut settings);

        let Some(Stands::At(at)) = settings.screens["DP-2"].stands else {
            panic!("it stands nowhere");
        };

        assert_eq!(at.y, -1080, "{at:?}");
    }

    #[test]
    fn a_held_screen_is_let_go_of_where_the_screens_change() {
        let mut screens = screens();
        let settings = Settings::default();

        screens.steer(Steer::Moves(Towards::Down), &settings);

        assert!(screens.held.is_some());

        screens.become_here(vec![screens.here[1].clone()]);

        assert!(screens.held.is_none());
        assert!(
            screens
                .steer(Steer::Moves(Towards::Down), &settings)
                .is_none()
        );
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
        assert_eq!(map.screens[0].1, "1 · 2");
        assert_eq!(map.picked, Some(0));
        assert_eq!(map.whole, Area::new(0, 0, 2560, 1440));
        assert_eq!(screens.main(&settings), Some(0));

        screens.here[0].here.is_on = false;

        assert_eq!(screens.map(&settings).unwrap().screens[0].1, "2");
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
            of_games(&mut sheet, &Screens::default(), &known("DP-1"))
                .iter()
                .all(|row| row.name != words::screens_range())
        );

        let rows = of_games(&mut sheet, &Screens::default(), &known("HDMI-A-1"));
        let row = rows
            .into_iter()
            .find(|row| row.name == words::screens_range())
            .expect("colour range row is shown for HDMI");

        let Element::Setting {
            control: Setting::Choice { options, chosen },
            ..
        } = row.element
        else {
            panic!("colour range is not a choice");
        };

        assert_eq!(chosen, Some(0));
        assert_eq!(options.len(), 3);

        for (at, expected) in [(1, ColourRange::Full), (2, ColourRange::Limited)] {
            let Message::Change(change) = &options[at].1 else {
                panic!("choice option does not change settings");
            };

            change.make(&mut settings);

            assert_eq!(settings.screens["HDMI-A-1"].range, expected);
        }
    }

    fn rows_of(screens: &Screens, settings: &Settings, takes_hdr: bool) -> Vec<Row> {
        let known = Known {
            takes_hdr,
            ..Known::made_up("DP-1", "Panel")
        };
        let mut sheet = Sheet::of(settings);

        of_games(&mut sheet, screens, &known)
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

            let rows = of_games(&mut Sheet::of(&settings), &Screens::default(), &known);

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
