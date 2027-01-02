use std::time::Duration;

use vde_config::{Magnifier, MagnifierShape};
use vde_core::{Rect, Scale};
use vde_render::{Glass, Rimmed};

const MOST: f64 = 16.0;
const LENS_AT_MOST: [f64; 2] = [480.0, 320.0];
const CORNER_OF_THE_LENS: f64 = 12.0;
const LINE: f64 = 2.0;
const LASTS: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, Default)]
struct Glide {
    from: f64,
    to: f64,
    began: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Looked {
    pub enlarges: f64,
    pub at: (f64, f64),
    pub toward: (f64, f64),
    pub magnifier: Magnifier,
    pub lies_below: bool,
    pub line: [f32; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Followed {
    #[default]
    Pointer,
    Caret,
    Focus,
}

#[derive(Debug, Default)]
pub struct Lens {
    doublings: Glide,
    is_at_once: bool,
    pointer: Option<(f64, f64)>,
    caret: Option<(f64, f64)>,
    focus: Option<(Rect, u64)>,
    focus_toward: Option<(f64, f64)>,
    followed: Followed,
    is_looked_through: bool,
    away: [Glide; 2],
    magnifier: Magnifier,
    line: [f32; 3],
    lies_below: bool,
}

impl Looked {
    pub fn glass_on(self, screen: Rect, scale: Scale) -> Option<Glass> {
        let start = [screen.origin.x, screen.origin.y].map(f64::from);
        let size = [screen.size.width, screen.size.height].map(f64::from);
        let toward = [self.toward.0 - start[0], self.toward.1 - start[1]];
        let is_on_it = toward
            .into_iter()
            .zip(size)
            .all(|(place, size)| (0.0..size).contains(&place));

        is_on_it.then(|| {
            let factor = scale.factor();
            let at = [
                (self.at.0 - start[0]).clamp(0.0, size[0]),
                (self.at.1 - start[1]).clamp(0.0, size[1]),
            ];
            let keeps = 1.0 - self.enlarges.recip();

            let kept_in_place = at.map(|place| (place * keeps * factor) as f32);
            let pixel = |place: f64| (place * factor).round() as f32;
            let rim = |[left, top, right, bottom]: [f64; 4], corner: f64| Rimmed {
                area: [
                    pixel(left),
                    pixel(top),
                    pixel(right) - pixel(left),
                    pixel(bottom) - pixel(top),
                ],
                corner: pixel(corner),
                line: pixel(LINE).max(1.0),
                colour: self.line,
            };

            let (from, within) = match self.magnifier.shape {
                MagnifierShape::WholeScreen => (kept_in_place, None),

                MagnifierShape::Lens => {
                    let lens = [
                        LENS_AT_MOST[0].min(size[0] / 2.0),
                        LENS_AT_MOST[1].min(size[1] / 2.0),
                    ];
                    let left = (at[0] - lens[0] / 2.0).clamp(0.0, size[0] - lens[0]);
                    let top = (at[1] - lens[1] / 2.0).clamp(0.0, size[1] - lens[1]);

                    let around = [left, top, left + lens[0], top + lens[1]];

                    (kept_in_place, Some(rim(around, CORNER_OF_THE_LENS)))
                }

                MagnifierShape::PartOfTheScreen => {
                    let [width, height] = size;
                    let part = height / 3.0;

                    let top = if self.lies_below { height - part } else { 0.0 };
                    let across = (at[0] - width / 2.0 / self.enlarges).clamp(0.0, width * keeps);
                    let down = (at[1] - (top + part / 2.0) / self.enlarges)
                        .clamp(-top / self.enlarges, height - (top + part) / self.enlarges);
                    let above = if self.lies_below { top } else { -LINE };
                    let around = [-LINE, above, width + LINE, above + part + LINE];

                    (
                        [across, down].map(|place| (place * factor) as f32),
                        Some(rim(around, 0.0)),
                    )
                }
            };

            Glass {
                enlarges: self.enlarges as f32,
                from,
                within,
                turns_light_to_dark: self.magnifier.turns_light_to_dark && self.enlarges > 1.0,
            }
        })
    }
}

impl Glide {
    fn at(self, now: Duration) -> f64 {
        let share = now.saturating_sub(self.began).as_secs_f64() / LASTS.as_secs_f64();
        let left = (1.0 - share.min(1.0)).powi(3);

        self.to + (self.from - self.to) * left
    }

    fn turns_to(&mut self, to: f64, now: Duration, is_at_once: bool) {
        *self = Self {
            from: if is_at_once { to } else { self.at(now) },
            to,
            began: now,
        };
    }

    fn is_over(self, now: Duration) -> bool {
        self.from == self.to || self.began + LASTS <= now
    }
}

impl Lens {
    pub const fn moves_at_once(&mut self, is_at_once: bool) {
        self.is_at_once = is_at_once;
    }

    pub const fn is_made_as(&mut self, magnifier: Magnifier, line: [f32; 3]) {
        self.magnifier = magnifier;
        self.line = line;
    }

    pub fn enlarges_by(&mut self, times: f64, now: Duration) {
        self.enlarges_to(self.doublings.to + times.log2(), now, self.is_at_once);
    }

    pub fn follows_a_finger(&mut self, times: f64, now: Duration) {
        self.enlarges_to(self.doublings.to + times.log2(), now, true);
    }

    pub fn shows_the_usual_size(&mut self, now: Duration) {
        self.enlarges_to(0.0, now, self.is_at_once);
    }

    fn enlarges_to(&mut self, doublings: f64, now: Duration, is_at_once: bool) {
        const HARDLY_ANY: f64 = 0.02;

        let doublings = doublings.min(MOST.log2());
        let doublings = if doublings < HARDLY_ANY {
            0.0
        } else {
            doublings
        };

        self.doublings.turns_to(doublings, now, is_at_once);
    }

    pub fn is_needed(&self, now: Duration) -> bool {
        self.doublings.to > 0.0 || !self.doublings.is_over(now)
    }

    pub fn is_gliding(&self, now: Duration) -> bool {
        let glides = [self.doublings, self.away[0], self.away[1]];

        self.is_needed(now) && glides.into_iter().any(|glide| !glide.is_over(now))
    }

    pub fn looks(
        &mut self,
        pointer: Option<(f64, f64)>,
        caret: Option<(f64, f64)>,
        focus: Option<(Rect, u64)>,
        screen_at: impl Fn((f64, f64)) -> Option<Rect>,
        now: Duration,
    ) -> Option<Looked> {
        let was_at = self.looks_toward();
        let was_followed = self.followed;

        let has_the_pointer_moved = self.pointer != pointer;
        let has_the_caret_moved = self.is_looked_through && caret.is_some() && self.caret != caret;
        let has_the_focus_moved = self.is_looked_through
            && self.magnifier.follows_the_focus
            && focus.is_some()
            && self.focus != focus;

        self.pointer = pointer;
        self.caret = caret;
        self.focus = focus;
        self.is_looked_through = self.is_needed(now);

        if !self.is_looked_through {
            self.followed = Followed::Pointer;
            self.focus_toward = None;
            self.away = [Glide::default(); 2];
            self.lies_below = false;
            return None;
        }

        if self.followed == Followed::Caret && caret.is_none() {
            self.followed = Followed::Pointer;
        }

        if self.followed == Followed::Focus && !self.magnifier.follows_the_focus {
            self.followed = Followed::Pointer;
            self.focus_toward = None;
        }

        let mut focus_moved_the_view = false;

        if has_the_pointer_moved {
            self.followed = Followed::Pointer;
        } else if has_the_caret_moved {
            self.followed = Followed::Caret;
        } else if has_the_focus_moved
            && let Some((area, _)) = focus
            && let Some(target) = self.aim_at_focus(area, was_at, &screen_at, now)
        {
            self.followed = Followed::Focus;
            self.focus_toward = Some(target);
            focus_moved_the_view = true;
        }

        let jumps = (self.followed == Followed::Caret && has_the_caret_moved)
            || focus_moved_the_view
            || self.followed != was_followed;

        let toward = self.looks_toward()?;

        self.parts_the_screen(toward, screen_at);

        if let Some(was_at) = was_at.filter(|_| jumps && !self.is_at_once) {
            let gone = [was_at.0 - toward.0, was_at.1 - toward.1];

            for (away, gone) in self.away.iter_mut().zip(gone) {
                *away = Glide {
                    from: away.at(now) + gone,
                    to: 0.0,
                    began: now,
                };
            }
        }

        let [across, down] = self.away.map(|away| away.at(now));

        Some(Looked {
            enlarges: self.doublings.at(now).exp2(),
            at: (toward.0 + across, toward.1 + down),
            toward,
            magnifier: self.magnifier,
            lies_below: self.lies_below,
            line: self.line,
        })
    }

    fn aim_at_focus(
        &self,
        area: Rect,
        was_at: Option<(f64, f64)>,
        screen_at: &impl Fn((f64, f64)) -> Option<Rect>,
        now: Duration,
    ) -> Option<(f64, f64)> {
        let centre = (
            f64::from(area.origin.x) + f64::from(area.size.width) / 2.0,
            f64::from(area.origin.y) + f64::from(area.size.height) / 2.0,
        );
        let Some(screen) = screen_at(centre)
            .or_else(|| screen_at((f64::from(area.origin.x), f64::from(area.origin.y))))
        else {
            return Some(centre);
        };

        let enlarges = self.doublings.to.max(self.doublings.at(now)).exp2();
        let origin = [f64::from(screen.origin.x), f64::from(screen.origin.y)];
        let size = [f64::from(screen.size.width), f64::from(screen.size.height)];
        let local = [
            f64::from(area.origin.x) - origin[0],
            f64::from(area.origin.y) - origin[1],
            f64::from(area.size.width),
            f64::from(area.size.height),
        ];

        if let Some(was_at) = was_at
            && screen_at(was_at) == Some(screen)
        {
            let view = view_on(screen, was_at, enlarges, self.magnifier.shape);
            let fits_in_view = local[0] >= view[0] - 0.5
                && local[0] + local[2] <= view[2] + 0.5
                && local[1] >= view[1] - 0.5
                && local[1] + local[3] <= view[3] + 0.5;

            if fits_in_view {
                return None;
            }
        }

        let [vw, vh] = view_size_on(size, enlarges, self.magnifier.shape);
        let desired_x = if local[2] > vw {
            local[0].clamp(0.0, (size[0] - vw).max(0.0))
        } else {
            (local[0] + local[2] / 2.0 - vw / 2.0).clamp(0.0, (size[0] - vw).max(0.0))
        };
        let desired_y = if local[3] > vh {
            local[1].clamp(0.0, (size[1] - vh).max(0.0))
        } else {
            (local[1] + local[3] / 2.0 - vh / 2.0).clamp(0.0, (size[1] - vh).max(0.0))
        };

        Some(toward_for_view(
            screen,
            [desired_x, desired_y],
            enlarges,
            self.magnifier.shape,
        ))
    }

    fn parts_the_screen(
        &mut self,
        toward: (f64, f64),
        screen_at: impl Fn((f64, f64)) -> Option<Rect>,
    ) {
        if self.magnifier.shape != MagnifierShape::PartOfTheScreen {
            self.lies_below = false;
            return;
        }

        let Some(screen) = screen_at(toward) else {
            return;
        };

        let height = f64::from(screen.size.height);
        let part = height / 3.0;
        let down = toward.1 - f64::from(screen.origin.y);

        if down < part {
            self.lies_below = true;
        } else if down >= height - part {
            self.lies_below = false;
        }
    }

    fn looks_toward(&self) -> Option<(f64, f64)> {
        match self.followed {
            Followed::Pointer => self.pointer,
            Followed::Caret => self.caret.or(self.pointer),
            Followed::Focus => self.focus_toward.or(self.pointer),
        }
    }
}

fn view_size_on(size: [f64; 2], enlarges: f64, shape: MagnifierShape) -> [f64; 2] {
    match shape {
        MagnifierShape::WholeScreen => [size[0] / enlarges, size[1] / enlarges],

        MagnifierShape::Lens => [
            LENS_AT_MOST[0].min(size[0] / 2.0) / enlarges,
            LENS_AT_MOST[1].min(size[1] / 2.0) / enlarges,
        ],

        MagnifierShape::PartOfTheScreen => [size[0] / enlarges, (size[1] / 3.0) / enlarges],
    }
}

fn view_on(screen: Rect, toward: (f64, f64), enlarges: f64, shape: MagnifierShape) -> [f64; 4] {
    let origin = [f64::from(screen.origin.x), f64::from(screen.origin.y)];
    let size = [f64::from(screen.size.width), f64::from(screen.size.height)];

    let at = [
        (toward.0 - origin[0]).clamp(0.0, size[0]),
        (toward.1 - origin[1]).clamp(0.0, size[1]),
    ];
    let keeps = 1.0 - enlarges.recip();
    let [vw, vh] = view_size_on(size, enlarges, shape);

    let [vx0, vy0] = match shape {
        MagnifierShape::WholeScreen => [at[0] * keeps, at[1] * keeps],

        MagnifierShape::Lens => {
            let lens = [
                LENS_AT_MOST[0].min(size[0] / 2.0),
                LENS_AT_MOST[1].min(size[1] / 2.0),
            ];
            let left = (at[0] - lens[0] / 2.0).clamp(0.0, size[0] - lens[0]);
            let top = (at[1] - lens[1] / 2.0).clamp(0.0, size[1] - lens[1]);

            [
                at[0] * keeps + left / enlarges,
                at[1] * keeps + top / enlarges,
            ]
        }

        MagnifierShape::PartOfTheScreen => [
            (at[0] - vw / 2.0).clamp(0.0, (size[0] - vw).max(0.0)),
            (at[1] - vh / 2.0).clamp(0.0, (size[1] - vh).max(0.0)),
        ],
    };

    [vx0, vy0, vx0 + vw, vy0 + vh]
}

fn toward_for_view(
    screen: Rect,
    view_origin: [f64; 2],
    enlarges: f64,
    shape: MagnifierShape,
) -> (f64, f64) {
    let origin = [f64::from(screen.origin.x), f64::from(screen.origin.y)];
    let size = [f64::from(screen.size.width), f64::from(screen.size.height)];
    let keeps = 1.0 - enlarges.recip();

    if keeps <= 1e-9 {
        return (origin[0] + view_origin[0], origin[1] + view_origin[1]);
    }

    let [vw, vh] = view_size_on(size, enlarges, shape);

    let [at_x, at_y] = match shape {
        MagnifierShape::WholeScreen => [
            (view_origin[0] / keeps).clamp(0.0, size[0]),
            (view_origin[1] / keeps).clamp(0.0, size[1]),
        ],

        MagnifierShape::Lens => {
            let axis = |v: f64, s: f64, cap: f64| {
                let lens = cap.min(s / 2.0);
                let low = (lens / 2.0) * keeps;
                let high = s - lens / 2.0 - lens / (2.0 * enlarges);

                let at = if v <= low {
                    v / keeps
                } else if v >= high {
                    (v - (s - lens) / enlarges) / keeps
                } else {
                    v + lens / (2.0 * enlarges)
                };

                at.clamp(0.0, s)
            };

            [
                axis(view_origin[0], size[0], LENS_AT_MOST[0]),
                axis(view_origin[1], size[1], LENS_AT_MOST[1]),
            ]
        }

        MagnifierShape::PartOfTheScreen => [
            (view_origin[0] + vw / 2.0).clamp(0.0, size[0]),
            (view_origin[1] + vh / 2.0).clamp(0.0, size[1]),
        ],
    };

    (origin[0] + at_x, origin[1] + at_y)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_config::{Magnifier, MagnifierShape};
    use vde_core::{Rect, Scale};
    use vde_render::Glass;

    use super::{LASTS, Lens, Looked, MOST};

    const POINTER: Option<(f64, f64)> = Some((100.0, 50.0));

    const fn nowhere(_: (f64, f64)) -> Option<Rect> {
        None
    }

    fn after(share: u32) -> Duration {
        LASTS * share
    }

    #[test]
    fn it_grows_smoothly_to_a_limit_and_is_gone_at_the_usual_size() {
        let mut lens = Lens::default();

        assert_eq!(lens.looks(POINTER, None, None, nowhere, after(0)), None);

        lens.enlarges_by(2.0, after(0));

        let halfway = lens
            .looks(POINTER, None, None, nowhere, LASTS / 2)
            .unwrap()
            .enlarges;

        assert!(halfway > 1.0 && halfway < 2.0, "{halfway}");
        assert!(lens.is_gliding(LASTS / 2));
        assert!(!lens.is_gliding(after(1)));
        assert_eq!(
            lens.looks(POINTER, None, None, nowhere, after(1))
                .unwrap()
                .enlarges,
            2.0
        );

        lens.enlarges_by(100.0, after(1));

        let largest = lens
            .looks(POINTER, None, None, nowhere, after(2))
            .unwrap()
            .enlarges;

        assert!((largest - MOST).abs() < 1e-9, "{largest}");

        lens.shows_the_usual_size(after(2));

        assert!(lens.looks(POINTER, None, None, nowhere, after(2)).is_some());
        assert_eq!(lens.looks(POINTER, None, None, nowhere, after(3)), None);
        assert!(!lens.is_gliding(after(3)));
    }

    #[test]
    fn it_stands_where_the_pointer_is_without_delay() {
        let mut lens = Lens::default();

        lens.enlarges_by(2.0, after(0));

        assert_eq!(
            lens.looks(POINTER, None, None, nowhere, after(1))
                .unwrap()
                .at,
            (100.0, 50.0)
        );
        assert_eq!(
            lens.looks(Some((300.0, 80.0)), None, None, nowhere, after(1))
                .unwrap()
                .at,
            (300.0, 80.0)
        );
    }

    #[test]
    fn what_it_stands_over_is_seen_where_it_lies_and_the_edges_are_reached() {
        let screen = Rect::new(1000, 0, 800, 600);
        let over = |at| Looked {
            enlarges: 4.0,
            at,
            toward: at,
            ..Looked::default()
        };

        let glass = |at| over(at).glass_on(screen, Scale::nearest(1.0).unwrap());

        assert_eq!(glass((1000.0, 0.0)).unwrap().from, [0.0, 0.0]);
        assert_eq!(glass((1400.0, 300.0)).unwrap().from, [300.0, 225.0]);
        assert!(glass((900.0, 300.0)).is_none());
        assert!(glass((1800.0, 300.0)).is_none());
    }

    #[test]
    fn it_goes_over_to_what_is_written_and_back_when_the_pointer_moves() {
        let mut lens = Lens::default();
        let caret = Some((500.0, 400.0));

        lens.enlarges_by(2.0, after(0));
        lens.looks(POINTER, None, None, nowhere, after(1));

        let first = lens.looks(POINTER, caret, None, nowhere, after(1)).unwrap();

        assert_eq!(first.at, (100.0, 50.0));
        assert_eq!(first.toward, (500.0, 400.0));
        assert_eq!(
            lens.looks(POINTER, caret, None, nowhere, after(2))
                .unwrap()
                .at,
            (500.0, 400.0)
        );

        let back = lens
            .looks(Some((110.0, 50.0)), caret, None, nowhere, after(2))
            .unwrap();

        assert_eq!(back.toward, (110.0, 50.0));
        assert_eq!(back.at, (500.0, 400.0));
        assert_eq!(
            lens.looks(Some((110.0, 50.0)), caret, None, nowhere, after(3))
                .unwrap()
                .at,
            (110.0, 50.0)
        );
    }

    #[test]
    fn who_wants_nothing_to_move_sees_it_at_once() {
        let mut lens = Lens::default();

        lens.moves_at_once(true);
        lens.enlarges_by(2.0, after(0));

        assert!(!lens.is_gliding(after(0)));
        assert_eq!(
            lens.looks(POINTER, None, None, nowhere, after(0))
                .unwrap()
                .enlarges,
            2.0
        );
    }

    fn shaped(shape: MagnifierShape) -> Lens {
        let mut lens = Lens::default();

        lens.is_made_as(
            Magnifier {
                shape,
                turns_light_to_dark: false,
                follows_the_focus: true,
            },
            [0.5; 3],
        );
        lens.moves_at_once(true);
        lens.enlarges_by(4.0, after(0));
        lens
    }

    fn screens_of<'a>(screens: &'a [Rect]) -> impl Fn((f64, f64)) -> Option<Rect> + 'a {
        |(x, y)| {
            screens.iter().copied().find(|screen| {
                let Rect { origin, size } = *screen;

                (f64::from(origin.x)..f64::from(origin.x + size.width)).contains(&x)
                    && (f64::from(origin.y)..f64::from(origin.y + size.height)).contains(&y)
            })
        }
    }

    fn glass_at(lens: &mut Lens, screens: &[Rect], screen: Rect, at: (f64, f64)) -> Option<Glass> {
        let scale = Scale::nearest(1.0).unwrap();

        lens.looks(Some(at), None, None, screens_of(screens), after(1))?
            .glass_on(screen, scale)
    }

    fn points_of(screen: Rect) -> Vec<(f64, f64)> {
        let Rect { origin, size } = screen;
        let along = |start: i32, length: i32| {
            (0..=16)
                .map(move |step| f64::from(start) + f64::from(length - 1) * f64::from(step) / 16.0)
                .chain([f64::from(start) + 1.0, f64::from(start + length) - 0.5])
        };

        along(origin.x, size.width)
            .flat_map(|x| along(origin.y, size.height).map(move |y| (x, y)))
            .collect()
    }

    #[test]
    fn what_lies_under_the_pointer_is_at_its_place_in_the_lens_at_every_point_of_every_screen() {
        for (screen, factor) in [
            (Rect::new(0, 0, 1920, 1080), 1.0),
            (Rect::new(1920, 40, 1280, 720), 1.5),
            (Rect::new(-1080, 0, 1080, 1920), 1.0),
            (Rect::new(0, 0, 800, 500), 2.0),
        ] {
            let scale = Scale::nearest(factor).unwrap();
            let [width, height] =
                [screen.size.width, screen.size.height].map(|length| f64::from(length) * factor);

            for at in points_of(screen) {
                let mut lens = shaped(MagnifierShape::Lens);

                let glass = lens
                    .looks(Some(at), None, None, nowhere, after(1))
                    .unwrap()
                    .glass_on(screen, scale)
                    .unwrap();

                let [left, top, across, down] = glass.within.unwrap().area.map(f64::from);
                let under = [
                    (at.0 - f64::from(screen.origin.x)) * factor,
                    (at.1 - f64::from(screen.origin.y)) * factor,
                ];

                for (place, from) in under.into_iter().zip(glass.from) {
                    let seen = f64::from(from) + place / f64::from(glass.enlarges);

                    assert!((seen - place).abs() < 0.01, "{at:?} {seen} {place}");
                }

                assert!((left..=left + across).contains(&under[0]), "{at:?} {left}");
                assert!((top..=top + down).contains(&under[1]), "{at:?} {top}");
                assert!(left >= 0.0 && left + across <= width, "{at:?}");
                assert!(top >= 0.0 && top + down <= height, "{at:?}");
                assert_eq!(across, (480.0_f64 * factor).min(width / 2.0).round());
                assert_eq!(down, (320.0_f64 * factor).min(height / 2.0).round());
            }
        }
    }

    #[test]
    fn the_middle_of_the_lens_is_at_the_pointer_and_goes_to_the_caret_while_one_writes() {
        let screen = Rect::new(0, 0, 1920, 1080);
        let mut lens = shaped(MagnifierShape::Lens);

        lens.moves_at_once(false);

        let middle = |looked: Looked| {
            let [left, top, across, down] = looked
                .glass_on(screen, Scale::nearest(1.0).unwrap())
                .unwrap()
                .within
                .unwrap()
                .area;

            [left + across / 2.0, top + down / 2.0]
        };
        let pointer = Some((600.0, 500.0));
        let caret = Some((1300.0, 700.0));

        let first = lens.looks(pointer, None, None, nowhere, after(2)).unwrap();

        assert_eq!(middle(first), [600.0, 500.0]);

        let writing = lens.looks(pointer, caret, None, nowhere, after(2)).unwrap();

        assert_eq!(middle(writing), [600.0, 500.0]);

        let halfway = lens.looks(pointer, caret, None, nowhere, after(2) + LASTS / 2);
        let [across, _] = middle(halfway.unwrap());

        assert!(across > 600.0 && across < 1300.0, "{across}");

        let there = lens.looks(pointer, caret, None, nowhere, after(4)).unwrap();

        assert_eq!(middle(there), [1300.0, 700.0]);
    }

    #[test]
    fn the_part_goes_to_the_other_end_when_the_pointer_comes_into_it_and_does_not_flicker() {
        let screens = [Rect::new(0, 0, 1200, 900)];
        let mut lens = shaped(MagnifierShape::PartOfTheScreen);

        let is_below = |lens: &mut Lens, down: f64| {
            let glass = glass_at(lens, &screens, screens[0], (600.0, down)).unwrap();

            glass.within.unwrap().area[1] > 0.0
        };

        let passed = [
            450.0, 320.0, 300.0, 299.0, 300.0, 301.0, 299.0, 450.0, 599.0, 600.0, 599.0, 601.0,
            450.0, 300.0, 299.0,
        ]
        .map(|down| is_below(&mut lens, down));

        assert_eq!(
            passed,
            [
                false, false, false, true, true, true, true, true, true, false, false, false,
                false, false, true
            ]
        );
    }

    #[test]
    fn the_part_never_lies_over_the_pointer_and_shows_what_is_around_it_in_its_middle() {
        let screen = Rect::new(0, 0, 1200, 900);

        for at in points_of(screen) {
            let mut lens = shaped(MagnifierShape::PartOfTheScreen);

            let glass = glass_at(&mut lens, &[screen], screen, at).unwrap();
            let [_, top, _, down] = glass.within.unwrap().area.map(f64::from);
            let enlarges = f64::from(glass.enlarges);
            let [across_from, down_from] = glass.from.map(f64::from);

            assert!(at.1 < top || at.1 >= top + down, "{at:?} {top} {down}");

            let visible = [top.max(0.0), (top + down).min(900.0)];
            let shown_from = [across_from, down_from + visible[0] / enlarges];
            let shown_to = [
                across_from + 1200.0 / enlarges,
                down_from + visible[1] / enlarges,
            ];

            for (axis, (length, place)) in [(1200.0, at.0), (900.0, at.1)].into_iter().enumerate() {
                assert!(shown_from[axis] >= -0.01, "{at:?} {shown_from:?}");
                assert!(shown_to[axis] <= length + 1.5, "{at:?} {shown_to:?}");
                assert!(
                    (shown_from[axis] - 1.5..=shown_to[axis] + 1.5).contains(&place),
                    "{at:?} {axis} {shown_from:?} {shown_to:?}"
                );
            }
        }
    }

    #[test]
    fn the_part_follows_the_caret_to_the_other_end_as_well_and_back_with_the_pointer() {
        let screens = [Rect::new(0, 0, 1200, 900)];
        let mut lens = shaped(MagnifierShape::PartOfTheScreen);
        let pointer = Some((600.0, 800.0));

        let below = |lens: &mut Lens, pointer, caret| {
            lens.looks(pointer, caret, None, screens_of(&screens), after(1))
                .unwrap()
                .lies_below
        };

        assert!(!below(&mut lens, pointer, None));
        assert!(below(&mut lens, pointer, Some((600.0, 100.0))));
        assert!(below(&mut lens, pointer, Some((610.0, 250.0))));
        assert!(below(&mut lens, pointer, Some((620.0, 450.0))));
        assert!(!below(&mut lens, pointer, Some((630.0, 700.0))));
        assert!(below(&mut lens, pointer, Some((640.0, 200.0))));
        assert!(!below(
            &mut lens,
            Some((600.0, 801.0)),
            Some((640.0, 200.0))
        ));
    }

    #[test]
    fn only_the_screen_looked_at_has_a_lens_or_a_part_and_each_is_measured_by_itself() {
        let screens = [Rect::new(0, 0, 1200, 900), Rect::new(1200, 300, 800, 600)];
        let scale = Scale::nearest(1.0).unwrap();

        for shape in [MagnifierShape::Lens, MagnifierShape::PartOfTheScreen] {
            let mut lens = shaped(shape);

            let looked = lens
                .looks(
                    Some((1600.0, 400.0)),
                    None,
                    None,
                    screens_of(&screens),
                    after(1),
                )
                .unwrap();

            assert!(looked.glass_on(screens[0], scale).is_none());
            assert!(looked.glass_on(screens[1], scale).is_some());
        }

        let mut lens = shaped(MagnifierShape::PartOfTheScreen);

        let mut below = |at| {
            lens.looks(Some(at), None, None, screens_of(&screens), after(1))
                .unwrap()
                .lies_below
        };

        assert!(below((1600.0, 350.0)));
        assert!(below((600.0, 350.0)));
        assert!(!below((600.0, 800.0)));
        assert!(!below((1600.0, 600.0)));
    }

    #[test]
    fn the_whole_screen_has_no_part_and_turns_dark_only_while_it_enlarges() {
        let screen = Rect::new(0, 0, 800, 600);
        let scale = Scale::nearest(1.0).unwrap();
        let mut lens = Lens::default();

        lens.is_made_as(
            Magnifier {
                shape: MagnifierShape::WholeScreen,
                turns_light_to_dark: true,
                follows_the_focus: true,
            },
            [0.5; 3],
        );
        lens.enlarges_by(2.0, after(0));

        let begins = lens.looks(POINTER, None, None, nowhere, after(0)).unwrap();
        let grown = lens.looks(POINTER, None, None, nowhere, after(1)).unwrap();

        assert!(!begins.glass_on(screen, scale).unwrap().turns_light_to_dark);
        assert!(grown.glass_on(screen, scale).unwrap().turns_light_to_dark);
        assert_eq!(grown.glass_on(screen, scale).unwrap().within, None);
    }

    #[test]
    fn the_newest_of_pointer_caret_and_focus_wins() {
        let screens = [Rect::new(0, 0, 1600, 900)];
        let mut lens = shaped(MagnifierShape::WholeScreen);
        let pointer = Some((100.0, 100.0));
        let focus_one = Some((Rect::new(1100, 600, 80, 30), 1));
        let caret = Some((500.0, 300.0));
        let focus_two = Some((Rect::new(1300, 700, 80, 30), 2));

        let start = lens
            .looks(pointer, None, None, screens_of(&screens), after(1))
            .unwrap();

        assert_eq!(start.toward, (100.0, 100.0));

        let on_focus = lens
            .looks(pointer, None, focus_one, screens_of(&screens), after(1))
            .unwrap();

        assert!(on_focus.toward.0 > 1000.0 && on_focus.toward.1 > 500.0);

        let on_caret = lens
            .looks(pointer, caret, focus_one, screens_of(&screens), after(1))
            .unwrap();

        assert_eq!(on_caret.toward, (500.0, 300.0));

        let back_to_focus = lens
            .looks(pointer, caret, focus_two, screens_of(&screens), after(1))
            .unwrap();

        assert!(back_to_focus.toward.0 > 1200.0 && back_to_focus.toward.1 > 600.0);

        let back_to_pointer = lens
            .looks(
                Some((120.0, 100.0)),
                caret,
                focus_two,
                screens_of(&screens),
                after(1),
            )
            .unwrap();

        assert_eq!(back_to_pointer.toward, (120.0, 100.0));
    }

    #[test]
    fn a_focus_already_in_sight_whole_moves_nothing_in_every_shape() {
        let screen = Rect::new(0, 0, 1600, 900);
        let screens = [screen];

        for shape in [
            MagnifierShape::WholeScreen,
            MagnifierShape::Lens,
            MagnifierShape::PartOfTheScreen,
        ] {
            let mut lens = shaped(shape);
            let pointer = Some((800.0, 450.0));

            let before = lens
                .looks(pointer, None, None, screens_of(&screens), after(1))
                .unwrap();

            let inside = Rect::new(790, 440, 20, 20);
            let after_inside = lens
                .looks(
                    pointer,
                    None,
                    Some((inside, 1)),
                    screens_of(&screens),
                    after(1),
                )
                .unwrap();

            assert_eq!(after_inside.toward, before.toward, "{shape:?}");
            assert_eq!(after_inside.at, before.at, "{shape:?}");

            let outside = Rect::new(1400, 750, 40, 30);
            let after_outside = lens
                .looks(
                    pointer,
                    None,
                    Some((outside, 2)),
                    screens_of(&screens),
                    after(1),
                )
                .unwrap();

            assert_ne!(after_outside.toward, before.toward, "{shape:?}");
        }
    }

    #[test]
    fn a_focus_larger_than_the_view_shows_its_beginning_in_every_shape() {
        let screen = Rect::new(0, 0, 1600, 900);
        let screens = [screen];

        for shape in [
            MagnifierShape::WholeScreen,
            MagnifierShape::Lens,
            MagnifierShape::PartOfTheScreen,
        ] {
            let mut lens = shaped(shape);
            let pointer = Some((50.0, 50.0));

            lens.looks(pointer, None, None, screens_of(&screens), after(1));

            let large = Rect::new(400, 250, 900, 500);
            let looked = lens
                .looks(
                    pointer,
                    None,
                    Some((large, 1)),
                    screens_of(&screens),
                    after(1),
                )
                .unwrap();
            let view = super::view_on(screen, looked.toward, looked.enlarges, shape);

            assert!((view[0] - 400.0).abs() < 1.0, "{shape:?} {view:?}");
            assert!((view[1] - 250.0).abs() < 1.0, "{shape:?} {view:?}");
        }
    }

    #[test]
    fn focus_glides_when_animations_are_on_and_jumps_when_they_are_off() {
        let screens = [Rect::new(0, 0, 1600, 900)];
        let pointer = Some((100.0, 100.0));
        let focus = Some((Rect::new(1200, 700, 80, 30), 1));

        let mut gliding = shaped(MagnifierShape::WholeScreen);

        gliding.moves_at_once(false);
        gliding.looks(pointer, None, None, screens_of(&screens), after(2));

        let starts = gliding
            .looks(pointer, None, focus, screens_of(&screens), after(2))
            .unwrap();
        let mid = gliding
            .looks(
                pointer,
                None,
                focus,
                screens_of(&screens),
                after(2) + LASTS / 2,
            )
            .unwrap();
        let ends = gliding
            .looks(pointer, None, focus, screens_of(&screens), after(4))
            .unwrap();

        assert_eq!(starts.at, (100.0, 100.0));
        assert!(mid.at.0 > 100.0 && mid.at.0 < ends.toward.0);
        assert_eq!(ends.at, ends.toward);

        let mut instant = shaped(MagnifierShape::WholeScreen);

        instant.moves_at_once(true);
        instant.looks(pointer, None, None, screens_of(&screens), after(2));

        let jumped = instant
            .looks(pointer, None, focus, screens_of(&screens), after(2))
            .unwrap();

        assert_eq!(jumped.at, jumped.toward);
    }

    #[test]
    fn turning_off_follow_the_focus_ignores_focus_reports() {
        let screens = [Rect::new(0, 0, 1600, 900)];
        let mut lens = shaped(MagnifierShape::WholeScreen);

        lens.is_made_as(
            Magnifier {
                shape: MagnifierShape::WholeScreen,
                turns_light_to_dark: false,
                follows_the_focus: false,
            },
            [0.5; 3],
        );

        let pointer = Some((100.0, 100.0));

        lens.looks(pointer, None, None, screens_of(&screens), after(1));

        let stayed = lens
            .looks(
                pointer,
                None,
                Some((Rect::new(1200, 700, 80, 30), 1)),
                screens_of(&screens),
                after(1),
            )
            .unwrap();

        assert_eq!(stayed.toward, (100.0, 100.0));
    }
}
