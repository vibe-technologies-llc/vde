use std::{collections::VecDeque, mem, time::Duration};

use vde_core::{DmaBuf, Rect, Size};

use crate::{monitor::Course, planned::Planned, shell::SurfaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub format: u32,
    pub modifier: u64,
    pub pixels: Size,
    pub area: Rect,
    pub recoloured: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    PixelForPixel,
    Scaled,
    Otherwise,
}

#[derive(Debug, Default)]
pub struct Refusals(VecDeque<Spot>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Covers {
    All,
    ItsEdge { thickness: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rounded {
    pub area: Rect,
    pub corner: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    pub area: Rect,
    pub covers: Covers,
    pub rounded: Option<Rounded>,
    pub raises: Option<SurfaceId>,
}

#[derive(Clone, Debug, Default)]
pub struct Pace {
    pictures: VecDeque<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settled {
    surface: SurfaceId,
    area: Rect,
    since: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Up<Lent> {
    pub surface: SurfaceId,
    pub spot: Spot,
    pub lent: Lent,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Raise<Lent> {
    #[default]
    AsBefore,
    Nothing,
    Picture(Up<Lent>),
}

#[derive(Debug)]
pub struct Raising<Lent> {
    settled: Option<Settled>,
    refused: Refusals,
    is_given_up: bool,
    shown: Option<Up<Lent>>,
    comes: Option<Option<Up<Lent>>>,
}

pub fn drawn_in_order<Lent, Error>(
    raised: Option<(Up<Lent>, bool)>,
    mut draw: impl FnMut(bool, Raise<Lent>) -> Result<Course, Error>,
) -> Result<(), Error> {
    if let Some((up, needs_the_whole)) = raised
        && draw(needs_the_whole, Raise::Picture(up))? == Course::Taken
    {
        return Ok(());
    }

    draw(true, Raise::Nothing).map(|_| ())
}

impl Spot {
    pub fn of(memory: &DmaBuf, area: Rect) -> Self {
        Self {
            format: DmaBuf::opaque(memory.format),
            modifier: memory.modifier,
            pixels: memory.size,
            area,
            recoloured: None,
        }
    }

    pub fn in_colours(self, recoloured: Option<&Planned>) -> Self {
        Self {
            recoloured: recoloured.map(|recoloured| recoloured.number),
            ..self
        }
    }
}

impl Fit {
    pub fn of(picture: Size, screen: Size) -> Self {
        let across = i64::from(picture.width) * i64::from(screen.height);
        let down = i64::from(picture.height) * i64::from(screen.width);
        let one_pixel = i64::from(screen.width.max(screen.height));

        if picture == screen {
            Self::PixelForPixel
        } else if picture.width.min(picture.height) > 0 && (across - down).abs() <= one_pixel {
            Self::Scaled
        } else {
            Self::Otherwise
        }
    }
}

impl Refusals {
    const MOST: usize = 16;

    pub const fn new() -> Self {
        Self(VecDeque::new())
    }

    pub fn contains(&self, spot: &Spot) -> bool {
        self.0.contains(spot)
    }

    pub fn remembers(&mut self, refused: Spot) {
        self.0.retain(|spot| *spot != refused);
        self.0.truncate(Self::MOST - 1);
        self.0.push_front(refused);
    }

    pub fn asks(&mut self, spot: Spot, is_taken: impl FnOnce() -> bool) -> bool {
        if self.contains(&spot) {
            return false;
        }

        let is_taken = is_taken();

        if !is_taken {
            self.remembers(spot);
        }

        is_taken
    }

    pub fn may_fill_with(&self, whole: &Spot, is_lit: bool) -> bool {
        match Fit::of(whole.pixels, whole.area.size) {
            Fit::PixelForPixel if whole.recoloured.is_none() => true,
            Fit::PixelForPixel | Fit::Scaled => is_lit && !self.contains(whole),
            Fit::Otherwise => false,
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl Covers {
    fn meets(self, own: Rect, other: Rect) -> bool {
        own.meets(&other)
            && match self {
                Self::All => true,
                Self::ItsEdge { thickness } => !own.inset(thickness).contains(&other),
            }
    }
}

impl Rounded {
    fn cuts(self, other: Rect) -> bool {
        let Self { area, corner } = self;

        let (left, top) = (area.origin.x, area.origin.y);
        let (right, bottom) = (area.right() - corner, area.bottom() - corner);

        let corners = [(left, top), (right, top), (left, bottom), (right, bottom)];

        !area.contains(&other)
            || corners
                .into_iter()
                .any(|(x, y)| Rect::new(x, y, corner, corner).meets(&other))
    }
}

pub fn in_the_open(
    layers: &[Layer],
    screen: Size,
    pointed: Option<Rect>,
) -> Vec<(SurfaceId, Rect)> {
    let screen = Rect {
        size: screen,
        ..Rect::default()
    };

    layers
        .iter()
        .enumerate()
        .filter_map(|(at, layer)| Some((at, layer, layer.raises?)))
        .filter(|(at, layer, _)| {
            let area = layer.area;

            let is_whole = !area.is_empty()
                && screen.contains(&area)
                && !layer.rounded.is_some_and(|rounded| rounded.cuts(area));
            let is_covered = layers[at + 1..]
                .iter()
                .any(|above| above.covers.meets(above.area, area));

            is_whole && !is_covered && !pointed.is_some_and(|pointed| pointed.meets(&area))
        })
        .map(|(_, layer, surface)| (surface, layer.area))
        .collect()
}

impl Pace {
    const PICTURES: usize = 4;

    pub fn had_a_picture(&mut self, now: Duration) {
        if self.pictures.len() == Self::PICTURES {
            self.pictures.pop_front();
        }

        self.pictures.push_back(now);
    }

    pub fn is_lively(&self, now: Duration) -> bool {
        const WITHIN: Duration = Duration::from_millis(500);

        self.has_been_since(now.saturating_sub(WITHIN))
    }

    fn has_been_since(&self, since: Duration) -> bool {
        self.pictures.len() == Self::PICTURES
            && self.pictures.front().is_some_and(|first| *first >= since)
    }

    pub fn is_still(&self, now: Duration) -> bool {
        const AFTER: Duration = Duration::from_secs(2);

        self.pictures.back().is_none_or(|last| *last + AFTER < now)
    }
}

impl<Lent: Clone> Raising<Lent> {
    pub const fn new() -> Self {
        Self {
            settled: None,
            refused: Refusals::new(),
            is_given_up: false,
            shown: None,
            comes: None,
        }
    }

    pub const fn is_given_up(&self) -> bool {
        self.is_given_up
    }

    pub fn latest(&self) -> Option<&Up<Lent>> {
        self.comes.as_ref().unwrap_or(&self.shown).as_ref()
    }

    pub const fn shown(&self) -> Option<&Up<Lent>> {
        self.shown.as_ref()
    }

    pub fn all_up(&self) -> impl Iterator<Item = &Up<Lent>> {
        self.shown.iter().chain(self.comes.iter().flatten())
    }

    pub fn surface(&self) -> Option<SurfaceId> {
        self.latest().map(|up| up.surface)
    }

    pub fn chosen<'a>(
        &self,
        open: &[(SurfaceId, Rect)],
        pace_of: impl Fn(SurfaceId) -> Option<&'a Pace>,
        now: Duration,
    ) -> Option<(SurfaceId, Rect)> {
        let stays = open.iter().find(|(surface, _)| {
            self.surface() == Some(*surface)
                && pace_of(*surface).is_some_and(|pace| !pace.is_still(now))
        });
        let pixels = |area: &Rect| i64::from(area.size.width) * i64::from(area.size.height);

        stays
            .or_else(|| {
                open.iter()
                    .filter(|(surface, _)| {
                        pace_of(*surface).is_some_and(|pace| pace.is_lively(now))
                    })
                    .max_by_key(|(_, area)| pixels(area))
            })
            .copied()
    }

    pub fn may_raise(
        &mut self,
        surface: SurfaceId,
        spot: Spot,
        (pace, now): (&Pace, Duration),
        is_taken: impl FnOnce() -> bool,
    ) -> bool {
        let settled = Settled {
            surface,
            area: spot.area,
            since: now,
        };
        let since = match self.settled {
            Some(before) if (before.surface, before.area) == (surface, spot.area) => before.since,
            _ => self.settled.insert(settled).since,
        };
        let up = self
            .latest()
            .filter(|up| (up.surface, up.spot.area) == (surface, spot.area));

        if self.is_given_up || self.refused.contains(&spot) {
            return false;
        }

        if up.is_some_and(|up| up.spot == spot) {
            return true;
        }

        if up.is_none() && !pace.has_been_since(since) {
            return false;
        }

        self.refused.asks(spot, is_taken)
    }

    pub fn has_refused(&self, spot: &Spot) -> bool {
        self.refused.contains(spot)
    }

    pub fn needs_no_drawing(&self, next: &Up<Lent>) -> bool {
        self.latest()
            .is_some_and(|up| (up.surface, up.spot.area) == (next.surface, next.spot.area))
    }

    pub fn is_up_with(&self, raise: &Raise<Lent>) -> bool {
        match raise {
            Raise::AsBefore => self.latest().is_some(),
            Raise::Nothing => false,
            Raise::Picture(_) => true,
        }
    }

    pub fn step(&self, raise: Raise<Lent>) -> Raise<Lent> {
        match raise {
            Raise::Nothing if self.latest().is_none() => Raise::AsBefore,
            raise => raise,
        }
    }

    pub fn was_taken(&mut self, raise: Raise<Lent>) {
        self.comes = match raise {
            Raise::AsBefore => None,
            Raise::Nothing => Some(None),
            Raise::Picture(up) => Some(Some(up)),
        };
    }

    pub fn was_refused(&mut self, raise: &Raise<Lent>) {
        let spot = match raise {
            Raise::Picture(up) => Some(up.spot),
            Raise::AsBefore | Raise::Nothing => self.latest().map(|up| up.spot),
        };

        if let Some(spot) = spot {
            self.refused.remembers(spot);
        }
    }

    pub fn is_lit_anew(&mut self) {
        self.refused.clear();
        self.is_given_up = false;
    }

    pub const fn gives_up(&mut self) {
        self.is_given_up = true;
    }

    pub fn was_shown(&mut self) -> bool {
        let comes = self.comes.take();
        let has_changed = comes.is_some();

        if let Some(comes) = comes {
            self.shown = comes;
        }

        has_changed
    }

    pub fn was_taken_away(&mut self) {
        drop(mem::replace(self, Self::new()));
    }
}

#[cfg(test)]
mod tests {
    use std::{rc::Rc, time::Duration};

    use vde_core::{DmaBuf, Rect, Size};
    use vde_pace::{Refresh, Tally};

    use super::{
        Covers, Fit, Layer, Pace, Raise, Raising, Refusals, Rounded, Spot, Up, drawn_in_order,
        in_the_open,
    };
    use crate::{
        monitor::Course,
        rhythm::Rhythm,
        shell::{Haste, SurfaceId},
    };

    const FILM: SurfaceId = SurfaceId(1);
    const OTHER: SurfaceId = SurfaceId(2);
    const PLACE: Rect = Rect::new(100, 100, 640, 360);
    const ELSEWHERE: Rect = Rect::new(200, 100, 640, 360);
    const SCREEN: Size = Size {
        width: 1920,
        height: 1080,
    };

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    const fn spot(area: Rect) -> Spot {
        Spot {
            format: DmaBuf::XRGB8888,
            modifier: DmaBuf::LINEAR,
            pixels: area.size,
            area,
            recoloured: None,
        }
    }

    const fn film(area: Rect) -> Layer {
        Layer {
            raises: Some(FILM),
            ..plain(area)
        }
    }

    const fn plain(area: Rect) -> Layer {
        Layer {
            area,
            covers: Covers::All,
            rounded: None,
            raises: None,
        }
    }

    fn is_open(layers: &[Layer], pointed: Option<Rect>) -> bool {
        in_the_open(layers, SCREEN, pointed)
            .iter()
            .any(|(surface, _)| *surface == FILM)
    }

    fn pace_of(pictures: &[u64]) -> Pace {
        let mut pace = Pace::default();

        for at in pictures {
            pace.had_a_picture(ms(*at));
        }

        pace
    }

    #[test]
    fn what_lies_below_a_picture_or_beside_it_leaves_it_in_the_open() {
        let below = plain(Rect::new(0, 0, 1920, 1080));
        let beside = plain(Rect::new(740, 100, 50, 50));

        assert!(is_open(&[below, film(PLACE), beside], None));
    }

    #[test]
    fn anything_over_a_picture_covers_it() {
        let corner = plain(Rect::new(739, 459, 50, 50));

        assert!(!is_open(&[film(PLACE), corner], None));
    }

    #[test]
    fn a_pointer_drawn_with_the_rest_covers_only_what_it_lies_on() {
        let on_it = Rect::new(90, 90, 24, 24);
        let beside_it = Rect::new(60, 60, 24, 24);

        assert!(!is_open(&[film(PLACE)], Some(on_it)));
        assert!(is_open(&[film(PLACE)], Some(beside_it)));
    }

    #[test]
    fn a_picture_that_leaves_the_screen_is_not_raised() {
        for area in [
            Rect::new(-1, 0, 640, 360),
            Rect::new(1281, 0, 640, 360),
            Rect::new(0, 721, 640, 360),
            Rect::new(0, 0, 0, 0),
        ] {
            assert!(!is_open(&[film(area)], None), "{area:?}");
        }

        assert!(is_open(&[film(Rect::new(0, 0, 1920, 1080))], None));
    }

    #[test]
    fn a_picture_that_reaches_a_round_corner_or_the_line_around_a_window_is_not_raised() {
        let window = Rect::new(80, 80, 800, 600);
        let rounded = |area| Layer {
            rounded: Some(Rounded {
                area: window,
                corner: 12,
            }),
            ..film(area)
        };
        let line = Layer {
            covers: Covers::ItsEdge { thickness: 2 },
            ..plain(window)
        };

        assert!(is_open(&[rounded(PLACE), line], None));
        assert!(!is_open(&[rounded(window)], None));
        assert!(!is_open(&[rounded(Rect::new(85, 85, 100, 100))], None));
        assert!(is_open(&[rounded(Rect::new(80, 92, 800, 576))], None));
        assert!(!is_open(
            &[rounded(Rect::new(80, 92, 800, 576)), line],
            None
        ));
        assert!(!is_open(&[rounded(Rect::new(70, 92, 100, 100))], None));
    }

    #[test]
    fn a_picture_is_worth_it_only_after_several_within_half_a_second() {
        assert!(!pace_of(&[0, 40, 80]).is_lively(ms(80)));
        assert!(pace_of(&[0, 40, 80, 120]).is_lively(ms(120)));
        assert!(!pace_of(&[0, 200, 400, 600]).is_lively(ms(600)));
        assert!(!pace_of(&[0, 40, 80, 120]).is_lively(ms(600)));
    }

    #[test]
    fn one_that_is_up_stays_up_until_it_was_still_for_long() {
        let up = raised_at(PLACE);
        let open = [(FILM, PLACE)];
        let slow = pace_of(&[0, 40, 80, 120]);

        let chosen = |raising: &Raising<u8>, now| raising.chosen(&open, |_| Some(&slow), now);

        assert_eq!(chosen(&up, ms(1900)), Some((FILM, PLACE)));
        assert_eq!(chosen(&up, ms(2200)), None);
        assert_eq!(chosen(&Raising::new(), ms(1900)), None);
        assert_eq!(chosen(&Raising::new(), ms(300)), Some((FILM, PLACE)));
    }

    #[test]
    fn of_several_the_one_that_is_up_is_kept_and_else_the_largest_goes_up() {
        let small = Rect::new(0, 0, 100, 100);
        let open = [(FILM, small), (OTHER, ELSEWHERE)];
        let lively = pace_of(&[0, 40, 80, 120]);
        let still = pace_of(&[0]);

        let pace = |_| Some(&lively);

        assert_eq!(
            Raising::<u8>::new().chosen(&open, pace, ms(130)),
            Some((OTHER, ELSEWHERE))
        );
        assert_eq!(
            raised_at(small).chosen(&open, pace, ms(130)),
            Some((FILM, small))
        );
        assert_eq!(
            Raising::<u8>::new().chosen(
                &open,
                |surface| Some(if surface == OTHER { &still } else { &lively }),
                ms(130)
            ),
            Some((FILM, small))
        );
    }

    fn raised_at(area: Rect) -> Raising<u8> {
        let mut raising = Raising::new();

        raising.was_taken(Raise::Picture(Up {
            surface: FILM,
            spot: spot(area),
            lent: 0,
        }));
        raising.was_shown();
        raising
    }

    #[test]
    fn a_window_that_is_moved_is_raised_only_once_it_rests() {
        let mut raising = Raising::<u8>::new();
        let mut pace = pace_of(&[0, 10, 20, 30]);

        let mut asks =
            |pace: &Pace, area, now| raising.may_raise(FILM, spot(area), (pace, ms(now)), || true);

        for step in 0..10_u64 {
            let area = Rect::new(i32::try_from(step).unwrap(), 0, 640, 360);

            pace.had_a_picture(ms(40 + step * 10));

            assert!(!asks(&pace, area, 40 + step * 10));
        }

        for at in [140, 150, 160] {
            pace.had_a_picture(ms(at));

            assert!(!asks(&pace, PLACE, at));
        }

        pace.had_a_picture(ms(170));

        assert!(asks(&pace, PLACE, 170));
    }

    #[test]
    fn what_was_refused_is_asked_again_only_with_another_layout_size_or_place() {
        let mut raising = Raising::<u8>::new();
        let pace = pace_of(&[100, 110, 120, 130]);

        let mut is_asked = |spot: Spot| {
            let mut was_asked = false;
            let mut asks = |now, was_asked: &mut bool| {
                raising.may_raise(FILM, spot, (&pace, ms(now)), || {
                    *was_asked = true;
                    false
                })
            };

            asks(0, &mut was_asked);
            asks(140, &mut was_asked);
            was_asked
        };
        let refused = spot(PLACE);

        assert!(is_asked(refused));
        assert!(!is_asked(refused));
        assert!(is_asked(Spot {
            modifier: 7,
            ..refused
        }));
        assert!(is_asked(Spot {
            format: DmaBuf::XBGR8888,
            ..refused
        }));
        assert!(is_asked(Spot {
            pixels: SCREEN,
            ..refused
        }));
        assert!(is_asked(Spot {
            recoloured: Some(1),
            ..refused
        }));
        assert!(!is_asked(refused));

        raising.is_lit_anew();

        assert!(raising.may_raise(FILM, refused, (&pace, ms(150)), || true));
    }

    #[test]
    fn only_so_much_of_what_was_refused_is_remembered() {
        let mut raising = Raising::<u8>::new();

        for x in 0..100 {
            raising.refused.remembers(spot(Rect::new(x, 0, 640, 360)));
            raising.refused.remembers(spot(Rect::new(x, 0, 640, 360)));
        }

        assert_eq!(raising.refused.0.len(), 16);
        assert!(raising.refused.contains(&spot(Rect::new(99, 0, 640, 360))));
        assert!(raising.refused.contains(&spot(Rect::new(84, 0, 640, 360))));
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Plane {
        AsBefore,
        Off,
        Shows(u32),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Commit {
        is_drawn: bool,
        plane: Plane,
        is_taken: bool,
    }

    const fn taken(is_drawn: bool, plane: Plane) -> Commit {
        Commit {
            is_drawn,
            plane,
            is_taken: true,
        }
    }

    const fn refused(is_drawn: bool, plane: Plane) -> Commit {
        Commit {
            is_taken: false,
            ..taken(is_drawn, plane)
        }
    }

    struct Table {
        raising: Raising<Rc<u32>>,
        pace: Pace,
        now: Duration,
        passes_the_test: bool,
        takes_the_plane: bool,
        tests: usize,
        commits: Vec<Commit>,
    }

    impl Table {
        fn with_a_lively_film() -> Self {
            let mut raising = Raising::new();

            raising.may_raise(FILM, spot(PLACE), (&Pace::default(), ms(0)), || false);

            Self {
                raising,
                pace: pace_of(&[960, 970, 980, 990]),
                now: ms(1000),
                passes_the_test: true,
                takes_the_plane: true,
                tests: 0,
                commits: Vec::new(),
            }
        }

        fn draws(&mut self, is_stale: bool, film: Option<(Rect, &Rc<u32>)>) -> Vec<Commit> {
            self.now += ms(10);
            self.pace.had_a_picture(self.now);

            let raised = film.and_then(|(area, picture)| {
                let is_raised =
                    self.raising
                        .may_raise(FILM, spot(area), (&self.pace, self.now), || {
                            self.tests += 1;
                            self.passes_the_test
                        });
                let up = Up {
                    surface: FILM,
                    spot: spot(area),
                    lent: Rc::clone(picture),
                };
                let is_drawn = is_stale || !self.raising.needs_no_drawing(&up);

                is_raised.then_some((up, is_drawn))
            });

            drawn_in_order(raised, |is_drawn, raise| {
                Ok::<_, ()>(self.commits(is_drawn, raise))
            })
            .unwrap();
            std::mem::take(&mut self.commits)
        }

        fn commits(&mut self, is_drawn: bool, raise: Raise<Rc<u32>>) -> Course {
            let raise = self.raising.step(raise);
            let is_taken = self.takes_the_plane || !self.raising.is_up_with(&raise);

            self.commits.push(Commit {
                is_drawn,
                is_taken,
                plane: match &raise {
                    Raise::AsBefore => Plane::AsBefore,
                    Raise::Nothing => Plane::Off,
                    Raise::Picture(up) => Plane::Shows(*up.lent),
                },
            });

            if is_taken {
                self.raising.was_taken(raise);
                Course::Taken
            } else {
                self.raising.was_refused(&raise);
                Course::Refused
            }
        }
    }

    fn is_held(picture: &Rc<u32>) -> bool {
        Rc::strong_count(picture) > 1
    }

    #[test]
    fn a_film_goes_up_with_the_scene_beneath_then_only_its_pictures_change_and_it_comes_down_with_the_scene()
     {
        let mut table = Table::with_a_lively_film();
        let [first, second, third] = [1, 2, 3].map(Rc::new);

        assert_eq!(
            table.draws(true, Some((PLACE, &first))),
            [taken(true, Plane::Shows(1))]
        );

        table.raising.was_shown();

        assert_eq!(
            table.draws(false, Some((PLACE, &second))),
            [taken(false, Plane::Shows(2))]
        );
        assert!(is_held(&first) && is_held(&second));

        table.raising.was_shown();

        assert!(!is_held(&first) && is_held(&second));
        assert_eq!(
            table.draws(true, Some((PLACE, &third))),
            [taken(true, Plane::Shows(3))]
        );

        table.raising.was_shown();

        assert!(!is_held(&second) && is_held(&third));
        assert_eq!(table.draws(true, None), [taken(true, Plane::Off)]);
        assert!(is_held(&third));

        table.raising.was_shown();

        assert!(!is_held(&third));
        assert_eq!(table.draws(true, None), [taken(true, Plane::AsBefore)]);
        assert_eq!(table.tests, 1);
    }

    #[test]
    fn frames_in_which_only_the_plane_changes_count_in_what_is_measured() {
        let mut table = Table::with_a_lively_film();
        let mut rhythm = Rhythm::new(Refresh::Fixed { period: ms(10) }, Duration::ZERO);
        let mut tally = Tally::default();
        let film = Rc::new(1);

        for at in [2000, 2010, 2020] {
            rhythm.has_changed();
            rhythm.starts(ms(at));
            tally.heard(ms(at - 1), ms(at - 1));
            table.draws(false, Some((PLACE, &film)));
            rhythm.begins(ms(at), Haste::AtTheBeat);

            let frame = rhythm.under_way().unwrap();

            rhythm.was_shown(ms(at + 9)).unwrap();

            assert!(table.raising.was_shown());

            tally.was_shown(frame, ms(at + 9));
        }

        let summary = tally.summed().unwrap();

        assert_eq!((summary.frames, summary.answered), (3, 3));
        assert_eq!(summary.latency.unwrap().most, ms(10));
    }

    #[test]
    fn a_frame_in_which_only_the_pointer_moved_leaves_the_picture_up_and_held() {
        let mut table = Table::with_a_lively_film();
        let film = Rc::new(1);

        table.draws(true, Some((PLACE, &film)));
        table.raising.was_shown();

        assert_eq!(table.commits(false, Raise::AsBefore), Course::Taken);
        assert!(!table.raising.was_shown());
        assert!(is_held(&film));
    }

    #[test]
    fn what_the_card_refuses_in_the_test_is_drawn_and_not_asked_for_again() {
        let mut table = Table::with_a_lively_film();
        let film = Rc::new(1);

        table.passes_the_test = false;

        for _ in 0..3 {
            assert_eq!(
                table.draws(true, Some((PLACE, &film))),
                [taken(true, Plane::AsBefore)]
            );
            assert!(!is_held(&film));
        }

        assert_eq!(table.tests, 1);
    }

    #[test]
    fn what_the_card_refuses_in_earnest_is_drawn_in_the_same_frame() {
        let mut table = Table::with_a_lively_film();
        let [first, second] = [1, 2].map(Rc::new);

        table.takes_the_plane = false;

        assert_eq!(
            table.draws(true, Some((PLACE, &first))),
            [refused(true, Plane::Shows(1)), taken(true, Plane::AsBefore)]
        );
        assert!(!is_held(&first));

        table.raising.was_shown();
        table.takes_the_plane = true;

        assert_eq!(
            table.draws(true, Some((PLACE, &second))),
            [taken(true, Plane::AsBefore)]
        );
        assert_eq!(table.tests, 1);
    }

    #[test]
    fn a_picture_that_is_refused_while_another_is_up_brings_the_plane_down_with_the_scene() {
        let mut table = Table::with_a_lively_film();
        let [first, second] = [1, 2].map(Rc::new);

        table.draws(true, Some((PLACE, &first)));
        table.raising.was_shown();
        table.takes_the_plane = false;

        assert_eq!(
            table.draws(false, Some((PLACE, &second))),
            [refused(false, Plane::Shows(2)), taken(true, Plane::Off)]
        );
        assert!(is_held(&first) && !is_held(&second));

        table.raising.was_shown();

        assert!(!is_held(&first));
    }

    #[test]
    fn a_pointer_the_card_does_not_take_over_a_raised_picture_brings_the_picture_down() {
        let mut table = Table::with_a_lively_film();
        let film = Rc::new(1);

        table.draws(true, Some((PLACE, &film)));
        table.raising.was_shown();
        table.takes_the_plane = false;

        assert_eq!(table.commits(false, Raise::AsBefore), Course::Refused);

        table.commits.clear();

        assert_eq!(
            table.draws(false, Some((PLACE, &film))),
            [taken(true, Plane::Off)]
        );
    }

    #[test]
    fn a_picture_in_another_place_is_asked_for_anew_and_drawn_beneath() {
        let mut table = Table::with_a_lively_film();
        let film = Rc::new(1);

        table.draws(true, Some((PLACE, &film)));
        table.raising.was_shown();

        assert_eq!(
            table.draws(true, Some((ELSEWHERE, &film))),
            [taken(true, Plane::Off)]
        );

        table.raising.was_shown();

        for _ in 0..2 {
            assert_eq!(
                table.draws(false, Some((ELSEWHERE, &film))),
                [taken(true, Plane::AsBefore)]
            );
        }

        assert_eq!(
            table.draws(false, Some((ELSEWHERE, &film))),
            [taken(true, Plane::Shows(1))]
        );
        assert_eq!(table.tests, 2);
    }

    #[test]
    fn a_screen_taken_away_lets_go_of_all_and_one_lit_anew_is_asked_again() {
        let mut table = Table::with_a_lively_film();
        let [first, second] = [1, 2].map(Rc::new);

        table.draws(true, Some((PLACE, &first)));
        table.raising.was_shown();
        table.draws(false, Some((PLACE, &second)));

        assert!(is_held(&first) && is_held(&second));

        table.raising.was_taken_away();

        assert!(!is_held(&first) && !is_held(&second));
        assert!(!table.raising.was_shown());

        let first_frames: Vec<_> = (0..5)
            .flat_map(|_| table.draws(true, Some((PLACE, &first))))
            .map(|commit| commit.plane)
            .collect();

        assert_eq!(first_frames[..3], [Plane::AsBefore; 3]);
        assert_eq!(first_frames[3..], [Plane::Shows(1); 2]);
        assert_eq!(table.tests, 2);
    }

    #[test]
    fn a_card_that_refuses_again_and_again_is_asked_no_more_until_the_screen_is_lit_anew() {
        let mut raising = Raising::<u8>::new();
        let pace = pace_of(&[100, 110, 120, 130]);

        raising.may_raise(FILM, spot(PLACE), (&pace, ms(0)), || true);
        raising.gives_up();

        assert!(!raising.may_raise(FILM, spot(PLACE), (&pace, ms(140)), || true));

        raising.is_lit_anew();

        assert!(raising.may_raise(FILM, spot(PLACE), (&pace, ms(140)), || true));
    }

    const fn filling(width: i32, height: i32) -> Spot {
        Spot {
            pixels: Size { width, height },
            ..spot(Rect::new(0, 0, SCREEN.width, SCREEN.height))
        }
    }

    #[test]
    fn a_picture_of_the_screens_shape_within_a_pixel_is_scaled_and_no_other() {
        let fit = |width, height| Fit::of(Size { width, height }, SCREEN);

        assert_eq!(fit(1920, 1080), Fit::PixelForPixel);

        for (width, height) in [(1280, 720), (3840, 2160), (1366, 768), (854, 480)] {
            assert_eq!(fit(width, height), Fit::Scaled, "{width}x{height}");
        }

        for (width, height) in [(1280, 1024), (1024, 768), (1920, 800), (1360, 768), (0, 0)] {
            assert_eq!(fit(width, height), Fit::Otherwise, "{width}x{height}");
        }
    }

    #[test]
    fn a_scaled_picture_is_tried_only_on_a_lit_screen_that_has_not_refused_one_like_it() {
        let mut refusals = Refusals::new();
        let (same, scaled) = (filling(1920, 1080), filling(1280, 720));

        assert!(refusals.may_fill_with(&same, false));
        assert!(!refusals.may_fill_with(&scaled, false));
        assert!(refusals.may_fill_with(&scaled, true));
        assert!(!refusals.may_fill_with(&filling(1280, 1024), true));

        refusals.remembers(scaled);

        assert!(!refusals.may_fill_with(&scaled, true));
        assert!(refusals.may_fill_with(&filling(2560, 1440), true));
        assert!(refusals.may_fill_with(
            &Spot {
                modifier: 7,
                ..scaled
            },
            true
        ));
    }

    #[test]
    fn a_picture_in_other_colours_is_tried_only_on_a_lit_screen_that_has_not_refused_them() {
        let mut refusals = Refusals::new();
        let recoloured = Spot {
            recoloured: Some(1),
            ..filling(1920, 1080)
        };

        assert!(!refusals.may_fill_with(&recoloured, false));
        assert!(refusals.may_fill_with(&recoloured, true));

        refusals.remembers(recoloured);

        assert!(!refusals.may_fill_with(&recoloured, true));
        assert!(refusals.may_fill_with(&filling(1920, 1080), true));
        assert!(refusals.may_fill_with(
            &Spot {
                recoloured: Some(2),
                ..recoloured
            },
            true
        ));
    }

    #[test]
    fn what_the_screens_plane_refuses_is_asked_once_until_the_screen_is_lit_anew() {
        let mut refusals = Refusals::new();
        let mut tests = 0;

        let mut ask = |refusals: &mut Refusals| {
            refusals.asks(filling(1280, 720), || {
                tests += 1;
                false
            })
        };

        for _ in 0..3 {
            assert!(!ask(&mut refusals));
        }

        refusals.clear();

        assert!(!ask(&mut refusals));
        assert_eq!(tests, 2);
    }
}
