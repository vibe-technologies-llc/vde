use std::rc::Rc;

use ash::vk;
use vde_core::{Rect, Seen};

use crate::{
    changed::pixels_around,
    error::Result,
    painter::Stroke,
    pipelines::{Laid, Pipelines},
    texture::Texture,
};

const ONE_IN: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Asked {
    pub place: usize,
    pub drawn_before: usize,
    pub pieces: usize,
    lies: Rect,
    seen: Cells,
    spread: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cells {
    from: (i32, i32),
    to: (i32, i32),
}

#[derive(Clone, Copy)]
pub(crate) struct Sight {
    pub from: (i32, i32),
    pub one_in: i32,
}

#[derive(Default)]
pub(crate) struct Shared {
    begun: usize,
    last: Option<usize>,
}

pub(crate) struct Spoiled {
    pub on_the_screen: Rect,
    pub in_a_blur_above: Rect,
}

pub(crate) struct Blur {
    asked: Asked,
    pub is_made: bool,
    pub halves: [Texture; 2],
}

impl Shared {
    pub fn next(&mut self, stroke: &Stroke<'_>) -> usize {
        match stroke {
            Stroke::Within(_) | Stroke::Round(_) => {}

            Stroke::Blurred(pane) => {
                self.begun += usize::from(self.last != Some(pane.shape));
                self.last = Some(pane.shape);
            }

            _ => self.last = None,
        }

        self.begun.saturating_sub(1)
    }
}

impl Asked {
    pub fn all_of(strokes: &[Stroke<'_>], whole: Rect) -> Vec<Self> {
        let mut drawn_before = 0;
        let mut shared = Shared::default();
        let mut all: Vec<Self> = Vec::new();

        for (place, stroke) in strokes.iter().enumerate() {
            let blur = shared.next(stroke);

            if let Stroke::Blurred(pane) = stroke {
                match all.get_mut(blur) {
                    Some(asked) => asked.pieces += 1,
                    None => all.push(Self::of(
                        pane.around,
                        pane.spread,
                        whole,
                        (place, drawn_before),
                    )),
                }
            }

            drawn_before += usize::from(stroke.is_drawn());
        }

        all
    }

    fn of(area: [f32; 4], spread: f32, whole: Rect, (place, drawn_before): (usize, usize)) -> Self {
        let read = read_by_a_blur(area);
        let screen = kept_within_in_a_blur(whole);

        let (left, top) = (read.origin.x.max(0), read.origin.y.max(0));
        let right = read.right().min(screen.right()).max(left + ONE_IN);
        let bottom = read.bottom().min(screen.bottom()).max(top + ONE_IN);
        let [x, y, width, height] = area;

        let across = cells_within((x, (x + width).min(whole.right() as f32)), (left, right));
        let down = cells_within((y, (y + height).min(whole.bottom() as f32)), (top, bottom));

        Self {
            place,
            drawn_before,
            pieces: 1,
            lies: Rect::new(left, top, right - left, bottom - top),
            seen: Cells {
                from: (across.0, down.0),
                to: (across.1, down.1),
            },
            spread,
        }
    }

    const fn extent(&self) -> vk::Extent2D {
        vk::Extent2D {
            width: (self.lies.size.width / ONE_IN).unsigned_abs(),
            height: (self.lies.size.height / ONE_IN).unsigned_abs(),
        }
    }

    fn looks_like(&self, other: &Self) -> bool {
        (self.lies, self.seen, self.spread) == (other.lies, other.seen, other.spread)
    }
}

impl Sight {
    pub const PLAIN: Self = Self {
        from: (0, 0),
        one_in: 1,
    };

    pub const fn of(&self, area: Rect) -> Rect {
        let (left, top) = (area.origin.x - self.from.0, area.origin.y - self.from.1);

        let (right, bottom) = (left + area.size.width, top + area.size.height);
        let (from_left, from_top) = (left.div_euclid(self.one_in), top.div_euclid(self.one_in));

        Rect::new(
            from_left,
            from_top,
            -(-right).div_euclid(self.one_in) - from_left,
            -(-bottom).div_euclid(self.one_in) - from_top,
        )
    }

    pub const fn viewport(&self, extent: vk::Extent2D) -> vk::Viewport {
        let one_in = self.one_in as f32;

        vk::Viewport {
            x: -self.from.0 as f32 / one_in,
            y: -self.from.1 as f32 / one_in,
            width: extent.width as f32 / one_in,
            height: extent.height as f32 / one_in,
            min_depth: 0.0,
            max_depth: 1.0,
        }
    }
}

impl Blur {
    pub fn fitted(all: &mut Vec<Self>, asked: &[Asked], pipelines: &Rc<Pipelines>) -> Result<()> {
        all.truncate(asked.len());

        for (place, asked) in asked.iter().enumerate() {
            match all.get_mut(place) {
                Some(blur) if blur.has_room_for(asked) => {
                    blur.is_made &= blur.asked.looks_like(asked);
                    blur.asked = *asked;
                }

                Some(blur) => *blur = Self::of(asked, pipelines)?,
                None => all.push(Self::of(asked, pipelines)?),
            }
        }

        Ok(())
    }

    fn of(asked: &Asked, pipelines: &Rc<Pipelines>) -> Result<Self> {
        const ROOM_TO_GROW: u32 = 64;

        let vk::Extent2D { width, height } = asked.extent();

        let extent = vk::Extent2D {
            width: width.next_multiple_of(ROOM_TO_GROW),
            height: height.next_multiple_of(ROOM_TO_GROW),
        };

        Ok(Self {
            asked: *asked,
            is_made: false,
            halves: [
                Texture::of_light(pipelines, extent)?,
                Texture::of_light(pipelines, extent)?,
            ],
        })
    }

    const fn has_room_for(&self, asked: &Asked) -> bool {
        const MOST_WASTED: u32 = 4;

        let [first, _] = &self.halves;
        let (room, needed) = (first.extent(), asked.extent());

        room.width >= needed.width
            && room.height >= needed.height
            && room.width * room.height <= needed.width * needed.height * MOST_WASTED + (1 << 14)
    }

    pub const fn asked(&self) -> &Asked {
        &self.asked
    }

    pub const fn lies(&self) -> Rect {
        self.asked.lies
    }

    pub const fn sight(&self) -> Sight {
        Sight {
            from: (self.asked.lies.origin.x, self.asked.lies.origin.y),
            one_in: ONE_IN,
        }
    }

    pub fn spoiled_by(&self, changed: Rect) -> Spoiled {
        const BESIDE_WHEN_ENLARGED: i32 = ONE_IN / 2;
        const LEFT_OUT_AT_AN_EDGE: i32 = 1;

        let blurred_across =
            (texels_blurred_across(self.asked.spread) + LEFT_OUT_AT_AN_EDGE) * ONE_IN;
        let remade = kept_within_in_a_blur(changed).inset(-blurred_across);

        Spoiled {
            on_the_screen: remade.inset(-BESIDE_WHEN_ENLARGED),
            in_a_blur_above: remade,
        }
    }

    pub fn seen(&self, [x, y, width, height]: [f32; 4]) -> Seen {
        let [first, _] = &self.halves;
        let one_in = ONE_IN as f32;

        let (wide, tall) = (
            first.extent().width as f32 * one_in,
            first.extent().height as f32 * one_in,
        );
        let from = self.asked.lies.origin;

        Seen {
            origin: [(x - from.x as f32) / wide, (y - from.y as f32) / tall],
            across: [width / wide, 0.0],
            down: [0.0, height / tall],
        }
    }

    pub fn ends(&self) -> [f32; 2] {
        const MIDDLE: f32 = 0.5;

        let [first, _] = &self.halves;
        let (made, room) = (self.asked.extent(), first.extent());

        [(made.width, room.width), (made.height, room.height)]
            .map(|(made, room)| (made as f32 - MIDDLE) / room as f32)
    }

    pub fn laid(&self) -> [Laid; 2] {
        let Rect { origin, size } = self.asked.lies;

        let area = [origin.x, origin.y, size.width, size.height].map(|side| side as f32);
        let Cells { from, to } = self.asked.seen;

        let seen = [from, to].map(|(across, down)| [across as f32, down as f32]);
        let spread = self.asked.spread / ONE_IN as f32;
        let reach = reach_of(self.asked.spread) as f32;

        [[1.0, 0.0], [0.0, 1.0]].map(|along| Laid::blurred(area, along, (spread, reach), seen))
    }
}

pub fn read_by_a_blur(area: [f32; 4]) -> Rect {
    kept_within_in_a_blur(pixels_around(area))
}

fn cells_within((from, to): (f32, f32), (lies_from, lies_to): (i32, i32)) -> (i32, i32) {
    let cells = |length: f32| length / ONE_IN as f32;
    let all = (lies_to - lies_from) / ONE_IN;

    let first = (cells(from - lies_from as f32).ceil() as i32).max(0);
    let last = (cells(to - lies_from as f32).floor() as i32).min(all);

    if first < last {
        (first, last)
    } else {
        (0, all)
    }
}

pub fn kept_within_in_a_blur(area: Rect) -> Rect {
    let down = |side: i32| side.div_euclid(ONE_IN) * ONE_IN;
    let up = |side: i32| -(-side).div_euclid(ONE_IN) * ONE_IN;

    let (left, top) = (down(area.origin.x), down(area.origin.y));

    Rect::new(left, top, up(area.right()) - left, up(area.bottom()) - top)
}

fn reach_of(spread: f32) -> i32 {
    const SPREADS: f32 = 2.5;

    (spread * SPREADS / ONE_IN as f32).ceil() as i32
}

fn texels_blurred_across(spread: f32) -> i32 {
    const TEXELS_TAKEN_AT_ONCE: i32 = 2;

    let reach = reach_of(spread);

    reach + reach % TEXELS_TAKEN_AT_ONCE
}

#[cfg(test)]
mod tests {
    use vde_core::Rect;

    use super::{Asked, Cells, Sight, texels_blurred_across};
    use crate::{
        Paint, Quad,
        painter::{Pane, Stroke},
    };

    const WHOLE: Rect = Rect::new(0, 0, 1366, 768);

    fn asked(area: [f32; 4]) -> Asked {
        let strokes = [
            Stroke::Within(None),
            Stroke::Blurred(Pane {
                area,
                around: area,
                shape: 0,
                spread: 16.0,
                grain: 0.0,
                opacity: 1.0,
            }),
        ];

        Asked::all_of(&strokes, WHOLE)[0]
    }

    #[test]
    fn a_blur_reads_what_it_covers_and_nothing_beside_it() {
        let within = asked([401.0, 302.0, 100.0, 50.0]);

        assert_eq!((within.place, within.drawn_before), (1, 0));
        assert_eq!(within.lies, Rect::new(400, 300, 104, 52));
        assert_eq!(
            within.seen,
            Cells {
                from: (1, 1),
                to: (25, 13)
            }
        );

        let whole = asked([0.0, 0.0, 1366.0, 768.0]);

        assert_eq!(whole.lies, Rect::new(0, 0, 1368, 768));
        assert_eq!(
            whole.seen,
            Cells {
                from: (0, 0),
                to: (341, 192)
            }
        );
    }

    #[test]
    fn what_is_too_thin_to_hold_a_whole_block_is_blurred_out_of_those_it_touches() {
        let thin = asked([401.0, 302.0, 2.0, 50.0]);

        assert_eq!(thin.lies, Rect::new(400, 300, 4, 52));
        assert_eq!((thin.seen.from.0, thin.seen.to.0), (0, 1));
    }

    #[test]
    fn pieces_of_one_shape_share_a_blur_until_another_or_something_between_them() {
        let piece = |left: f32, shape| {
            Stroke::Blurred(Pane {
                area: [left, 0.0, 10.0, 10.0],
                around: [0.0, 0.0, 40.0, 10.0],
                shape,
                spread: 16.0,
                grain: 0.0,
                opacity: 1.0,
            })
        };
        let between = Stroke::Quad(Quad {
            area: [0.0; 4],
            colour: [0.0; 4],
            corner: 0.0,
            paint: Paint::Flat,
        });

        let strokes = [
            piece(0.0, 0),
            Stroke::Round(None),
            piece(20.0, 0),
            piece(20.0, 1),
            between,
            piece(30.0, 1),
        ];
        let asked = Asked::all_of(&strokes, WHOLE);
        let told: Vec<_> = asked
            .iter()
            .map(|asked| (asked.place, asked.drawn_before, asked.pieces))
            .collect();

        assert_eq!(told, [(0, 0, 2), (3, 2, 1), (5, 4, 1)]);
    }

    #[test]
    fn the_blur_takes_its_texels_two_at_a_time() {
        let across = [1.0, 2.0, 4.0, 5.0, 16.0].map(texels_blurred_across);

        assert_eq!(across, [2, 2, 4, 4, 10]);
    }

    #[test]
    fn a_place_seen_smaller_covers_all_it_touches() {
        let sight = Sight {
            from: (100, 40),
            one_in: 4,
        };

        assert_eq!(sight.of(Rect::new(101, 41, 8, 8)), Rect::new(0, 0, 3, 3));
        assert_eq!(
            Sight::PLAIN.of(Rect::new(3, 4, 5, 6)),
            Rect::new(3, 4, 5, 6)
        );
    }
}
