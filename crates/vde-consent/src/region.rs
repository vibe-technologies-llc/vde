use std::{collections::HashMap, rc::Rc};

use vde_core::{
    Chord, Key, Modifiers, Picture, Rect, Size,
    frame::{Sides, Spot, moved, sized, spot_of},
};
use vde_toolkit::{
    Canvas, Command, Drops, Element, Hand, Piece, Setting, Stroke, Tone, draw_a_frame_over,
    widgets::{Entry, Icon},
};
use vde_work::SharedRegion;

use crate::words;

const TALLEST: f32 = 330.0;
const WIDEST: f32 = 728.0;
const LAST_CORNER: Sides = Sides {
    left: false,
    top: false,
    right: true,
    bottom: true,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    Stroke(Stroke),
    Moves(i32, i32),
    Grows(i32, i32),
    LiesOn(usize),
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub name: String,
    pub size: Size,
    pub pictures: Rc<[Piece]>,
}

#[derive(Clone, Copy, Debug)]
struct Taken {
    by: Spot,
    at: (f32, f32),
    from: Rect,
}

#[derive(Debug)]
pub struct Region {
    screens: HashMap<usize, Seen>,
    screen: usize,
    part: Rect,
    taken: Option<Taken>,
    over: Spot,
}

impl Seen {
    pub fn of(name: String, size: Size, halvings: Vec<Picture>) -> Self {
        let whole = Rect {
            size,
            ..Rect::default()
        };

        Self {
            name,
            size,
            pictures: [Piece {
                at: whole,
                halvings: halvings.into(),
            }]
            .into(),
        }
    }

    fn scale(&self) -> f32 {
        let (width, height) = (
            self.size.width.max(1) as f32,
            self.size.height.max(1) as f32,
        );

        (WIDEST / width).min(TALLEST / height).min(1.0)
    }
}

impl Region {
    pub fn among(screens: HashMap<usize, Seen>) -> Option<Self> {
        let screen = screens.keys().min().copied()?;

        let mut region = Self {
            screens,
            screen,
            part: Rect::default(),
            taken: None,
            over: Spot::Outside,
        };

        region.lies_on(screen);
        Some(region)
    }

    fn lies_on(&mut self, screen: usize) {
        let Some(Seen { size, .. }) = self.screens.get(&screen) else {
            return;
        };
        let (across, down) = (size.width / 4, size.height / 4);

        let middle = Rect::new(
            across,
            down,
            size.width - 2 * across,
            size.height - 2 * down,
        );

        self.screen = screen;
        self.taken = None;
        self.part = large_enough(middle, (false, false), *size);
    }

    fn whole(&self) -> Size {
        self.screens
            .get(&self.screen)
            .map_or(Size::default(), |seen| seen.size)
    }

    pub fn hears(&mut self, told: &Told) {
        match *told {
            Told::Stroke(stroke) => self.stroked(stroke),

            Told::Moves(across, down) => {
                self.part = moved(self.part, (across, down), self.whole());
            }

            Told::Grows(across, down) => self.grows((across, down)),
            Told::LiesOn(screen) => self.lies_on(screen),
        }
    }

    fn grows(&mut self, (across, down): (i32, i32)) {
        let Size { width, height } = self.part.size;

        let by = (across.max(1 - width), down.max(1 - height));

        self.part = drawn(self.part, LAST_CORNER, by, self.whole());
    }

    fn stroked(&mut self, stroke: Stroke) {
        const REACH: f32 = 12.0;
        const BEGINS_AFTER: f32 = 4.0;

        let whole = self.whole();
        let scale = self.screens.get(&self.screen).map_or(1.0, Seen::scale);
        let pixel =
            |across: f32, down: f32| (across * whole.width as f32, down * whole.height as f32);
        let spot = |part, at| spot_of(part, at, REACH / scale);

        match stroke {
            Stroke::Over { across, down } => self.over = spot(self.part, pixel(across, down)),

            Stroke::Begins { across, down } => {
                let at = pixel(across, down);

                self.over = spot(self.part, at);
                self.taken = Some(Taken {
                    by: self.over,
                    at,
                    from: self.part,
                });
            }

            Stroke::Goes { across, down } => {
                let Some(Taken { by, at, from }) = self.taken else {
                    return;
                };
                let (x, y) = pixel(across, down);

                let away = ((x - at.0).round() as i32, (y - at.1).round() as i32);
                let is_still = away.0.abs().max(away.1.abs()) as f32 * scale < BEGINS_AFTER;

                self.part = match by {
                    Spot::Edge(sides) => drawn(from, sides, away, whole),
                    Spot::Inside => moved(from, away, whole),
                    Spot::Outside if is_still => from,

                    Spot::Outside => {
                        let begun = Rect::new(at.0.round() as i32, at.1.round() as i32, 0, 0);

                        drawn(begun, LAST_CORNER, away, whole)
                    }
                };
            }

            Stroke::Ends => self.taken = None,
        }
    }

    pub const fn pointer(&self) -> &'static str {
        match self.over {
            Spot::Edge(sides) => sides.shape(),
            Spot::Inside | Spot::Outside => "default",
        }
    }

    pub fn shared(&self) -> SharedRegion {
        let (of, Rect { origin, size }) = (self.whole(), self.part);

        SharedRegion {
            screen: self.screen,
            of: (of.width, of.height),
            at: (origin.x, origin.y),
            size: (size.width, size.height),
        }
    }

    pub fn view<M: Clone + 'static>(
        &self,
        means: impl Fn(Told) -> M + Copy + 'static,
    ) -> Vec<Element<M>> {
        let Some(seen) = self.screens.get(&self.screen) else {
            return Vec::new();
        };
        let (part, whole) = (self.part, seen.size);

        let canvas = Element::Canvas(Canvas {
            key: format!("region of {}", self.screen),
            size: whole,
            tall: (whole.height as f32 * seen.scale()).round(),
            pieces: Rc::clone(&seen.pictures),
            closer: None,
            under: None,
            over: Some(Rc::new(move |picture, on| {
                draw_a_frame_over(picture, part, whole, on);
            })),
            hand: Hand::Draws(Rc::new(move |stroke| means(Told::Stroke(stroke)))),
            gives: None,
            lies_in: None,
        });
        let Size { width, height } = part.size;

        let size = Element::row(vec![
            Element::text(words::region_is_as_large_as(height, width)),
            Element::Spread,
            Element::toned(words::region_is_dragged(), Tone::Faint),
        ]);

        self.which_screen(means)
            .into_iter()
            .chain([canvas, size])
            .collect()
    }

    fn which_screen<M: Clone + 'static>(
        &self,
        means: impl Fn(Told) -> M + Copy + 'static,
    ) -> Option<Element<M>> {
        let mut all: Vec<(usize, String)> = self
            .screens
            .iter()
            .map(|(at, seen)| (*at, seen.name.clone()))
            .collect();

        all.sort_unstable();

        let text = self.screens.get(&self.screen)?.name.clone();
        let chosen = self.screen;
        let entries: Vec<Entry<M>> = all
            .into_iter()
            .map(|(at, text)| Entry {
                means: means(Told::LiesOn(at)),
                icon: if at == chosen {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text,
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        (entries.len() > 1).then(|| {
            Element::setting(
                words::region_lies_on(),
                "",
                Setting::Drops {
                    text,
                    drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
                },
                None,
            )
        })
    }
}

pub fn steered<M>(means: impl Fn(Told) -> M) -> Vec<Command<M>> {
    const FAR: i32 = 10;
    const EVEN: i32 = 2;
    const WAYS: [(Key, Icon, (i32, i32)); 4] = [
        (Key::Left, Icon::Back, (-1, 0)),
        (Key::Right, Icon::Forward, (1, 0)),
        (Key::Up, Icon::Up, (0, -1)),
        (Key::Down, Icon::Down, (0, 1)),
    ];

    let mut all = Vec::new();

    for (key, icon, (across, down)) in WAYS {
        for (held, steps) in [(Modifiers::NONE, 1), (Modifiers::CONTROL, FAR)] {
            let (right, lower) = (across * steps, down * steps);

            all.extend([
                Command::new(icon, words::move_region(), means(Told::Moves(right, lower)))
                    .on(Chord::new(held, key)),
                Command::new(
                    icon,
                    words::resize_region(),
                    means(Told::Grows(right * EVEN, lower * EVEN)),
                )
                .on(Chord::new(held | Modifiers::SHIFT, key)),
            ]);
        }
    }

    all
}

fn drawn(from: Rect, sides: Sides, by: (i32, i32), whole: Size) -> Rect {
    let sized = sized(from, sides, by, whole);
    let keeps_its_end = |starts: bool, before: (i32, i32), after: (i32, i32)| {
        if starts {
            after.1 == before.1
        } else {
            after.0 < before.0
        }
    };

    let right = keeps_its_end(
        sides.left,
        (from.origin.x, from.right()),
        (sized.origin.x, sized.right()),
    );
    let bottom = keeps_its_end(
        sides.top,
        (from.origin.y, from.bottom()),
        (sized.origin.y, sized.bottom()),
    );

    large_enough(sized, (right, bottom), whole)
}

fn large_enough(part: Rect, (keeps_right, keeps_bottom): (bool, bool), whole: Size) -> Rect {
    const LEAST: i32 = 128;
    const EVEN: i32 = 2;

    let along = |from: i32, length: i32, keeps_its_end: bool, whole: i32| {
        let even = length.max(LEAST.min(whole)) / EVEN * EVEN;
        let from = if keeps_its_end {
            from + length - even
        } else {
            from
        };

        (from.clamp(0, (whole - even).max(0)), even)
    };
    let Rect { origin, size } = part;

    let (left, width) = along(origin.x, size.width, keeps_right, whole.width);
    let (top, height) = along(origin.y, size.height, keeps_bottom, whole.height);

    Rect::new(left, top, width, height)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use vde_core::{Rect, Size};
    use vde_toolkit::Stroke;
    use vde_work::SharedRegion;

    use super::{Region, Seen, Told};

    fn region() -> Region {
        let seen = |name: &str, width, height| {
            Seen::of(name.to_owned(), Size { width, height }, Vec::new())
        };

        Region::among(HashMap::from([
            (0, seen("one", 2000, 1000)),
            (3, seen("two", 1365, 767)),
        ]))
        .unwrap()
    }

    fn dragged(region: &mut Region, from: (f32, f32), to: (f32, f32)) {
        for stroke in [
            Stroke::Begins {
                across: from.0,
                down: from.1,
            },
            Stroke::Goes {
                across: to.0,
                down: to.1,
            },
            Stroke::Ends,
        ] {
            region.hears(&Told::Stroke(stroke));
        }
    }

    #[test]
    fn a_region_begins_in_the_middle_and_is_moved_sized_and_drawn_anew_by_hand() {
        let mut region = region();

        assert_eq!(region.part, Rect::new(500, 250, 1000, 500));

        dragged(&mut region, (0.5, 0.5), (0.6, 0.5));

        assert_eq!(region.part, Rect::new(700, 250, 1000, 500));

        dragged(&mut region, (0.35, 0.5), (0.25, 0.5));

        assert_eq!(region.part, Rect::new(500, 250, 1200, 500));

        dragged(&mut region, (0.9, 0.9), (0.6, 0.5));

        assert_eq!(region.part, Rect::new(1200, 500, 600, 400));

        dragged(&mut region, (0.1, 0.1), (0.1005, 0.1));

        assert_eq!(region.part, Rect::new(1200, 500, 600, 400));
    }

    #[test]
    fn a_region_is_even_never_too_small_and_never_past_the_screen_however_it_is_drawn() {
        let mut region = region();
        let places = [0.0, 0.07, 0.31, 0.5, 0.77, 1.0];

        for screen in [0, 3] {
            region.hears(&Told::LiesOn(screen));

            let whole = Rect {
                size: region.whole(),
                ..Rect::default()
            };

            for from in places {
                for to in places {
                    dragged(&mut region, (from, to), (to, from));
                    region.hears(&Told::Grows(7, -900));
                    region.hears(&Told::Moves(-3, 5));

                    let Size { width, height } = region.part.size;

                    assert!(whole.contains(&region.part), "{:?}", region.part);
                    assert!(width >= 128 && height >= 128, "{:?}", region.part);
                    assert_eq!((width % 2, height % 2), (0, 0));
                }
            }
        }
    }

    #[test]
    fn an_edge_dragged_past_the_other_keeps_the_one_that_was_not_held() {
        let mut region = region();

        dragged(&mut region, (0.25, 0.5), (0.74, 0.5));

        assert_eq!(region.part, Rect::new(1372, 250, 128, 500));

        dragged(&mut region, (0.686, 0.5), (0.9, 0.5));

        assert_eq!(region.part, Rect::new(1500, 250, 300, 500));
    }

    #[test]
    fn what_is_shared_names_the_screen_and_the_size_it_had() {
        let mut region = region();

        region.hears(&Told::LiesOn(3));

        assert_eq!(
            region.shared(),
            SharedRegion {
                screen: 3,
                of: (1365, 767),
                at: (341, 191),
                size: (682, 384),
            }
        );
    }
}
