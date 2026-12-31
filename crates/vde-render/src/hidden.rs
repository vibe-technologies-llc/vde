use vde_core::{Rect, Size};
use vde_vk::{Stroke, kept_within_in_a_blur, pixels_around, read_by_a_blur};

use crate::{
    canvas::{shadow_of, sides_of},
    scene::{Image, Item, Quad, Round, Scene},
};

#[derive(Clone, Copy, Debug)]
struct Reach {
    on_screen: Rect,
    in_a_blur: Rect,
}

#[derive(Clone, Copy, Debug, Default)]
struct Laid {
    reaches: Option<Reach>,
    hides: [Option<Rect>; 2],
    reads: Option<Rect>,
}

struct BlurAbove {
    reads: Rect,
    covers_above_it: usize,
}

#[derive(Default)]
struct Above {
    covers: Vec<Rect>,
    blurs: Vec<BlurAbove>,
}

impl Above {
    fn hides(&self, reach: Reach) -> bool {
        let is_within_one =
            |covers: &[Rect], part: Rect| covers.iter().any(|cover| cover.contains(&part));

        is_within_one(&self.covers, reach.on_screen)
            && self.blurs.iter().all(|blur| {
                reach
                    .in_a_blur
                    .shared_with(&blur.reads)
                    .is_none_or(|read| is_within_one(&self.covers[blur.covers_above_it..], read))
            })
    }

    fn add(&mut self, laid: &Laid) {
        if let Some(reads) = laid.reads {
            self.blurs.push(BlurAbove {
                reads,
                covers_above_it: self.covers.len(),
            });
        }

        self.covers.extend(laid.hides.into_iter().flatten());
    }
}

impl Scene {
    pub fn leave_out_what_is_hidden(&mut self, on: Size) {
        if self.framed.is_some_and(|framed| framed.corner > 0.0) {
            return;
        }

        let screen = Rect {
            size: on,
            ..Rect::default()
        };
        let laid = laid_of(self.items());
        let mut above = Above::default();
        let mut is_kept = vec![true; laid.len()];

        for (laid, is_kept) in laid.iter().zip(&mut is_kept).rev() {
            *is_kept = laid
                .reaches
                .is_none_or(|reach| reach.in_a_blur.meets(&screen) && !above.hides(reach));

            if *is_kept {
                above.add(laid);
            }
        }

        self.keep_the_items(&is_kept);
    }
}

fn laid_of(items: &[Item]) -> Vec<Laid> {
    let mut round = None;
    let mut within = None;

    items
        .iter()
        .map(|item| {
            let reach_of = |area: Rect| {
                let cut = |within: Rect| area.shared_with(&within).unwrap_or_default();

                Reach {
                    on_screen: within.map_or(area, cut),
                    in_a_blur: within.map_or(area, |within| cut(kept_within_in_a_blur(within))),
                }
            };

            match item {
                Item::Quad(quad) => {
                    let reach = reach_of(quad.area);

                    Laid {
                        reaches: Some(reach),
                        hides: hidden_by_a_quad(quad, round, reach.on_screen),
                        reads: None,
                    }
                }

                Item::Image(image) => {
                    let reach = reach_of(image.area);

                    Laid {
                        reaches: Some(reach),
                        hides: hidden_by_an_image(image, round, reach.on_screen),
                        reads: None,
                    }
                }

                Item::Blurred(blurred) => Laid {
                    reaches: Some(reach_of(blurred.area)),
                    hides: [None; 2],
                    reads: Some(read_by_a_blur(sides_of(&blurred.around), blurred.spread)),
                },

                Item::Shadow(reach) => Laid {
                    reaches: round
                        .and_then(|round: Round| shadow_of(round.window, round.corner, *reach))
                        .and_then(|shadow| match shadow {
                            Stroke::Quad(quad) => Some(reach_of(pixels_around(quad.area))),
                            _ => None,
                        }),
                    ..Laid::default()
                },

                Item::Sketched(_) => {
                    within = None;
                    Laid::default()
                }

                Item::Round(now) => {
                    round = *now;
                    Laid::default()
                }

                Item::Within(now) => {
                    within = *now;
                    Laid::default()
                }
            }
        })
        .collect()
}

fn hidden_by_a_quad(quad: &Quad, round: Option<Round>, lies: Rect) -> [Option<Rect>; 2] {
    if quad.colour.alpha < u8::MAX || quad.corner > 0 {
        return [None; 2];
    }

    hidden_within(round, lies)
}

fn hidden_by_an_image(image: &Image, round: Option<Round>, lies: Rect) -> [Option<Rect>; 2] {
    if !image.is_opaque || image.opacity < 1.0 {
        return [None; 2];
    }

    hidden_within(round, lies)
}

fn hidden_within(round: Option<Round>, lies: Rect) -> [Option<Rect>; 2] {
    const TO_THE_MIDDLE_OF_A_PIXEL: f32 = 0.5;

    let Some(round) = round else {
        return [Some(lies), None];
    };

    if round.opacity < 1.0 {
        return [None; 2];
    }

    if round.corner <= 0.0 {
        return [Some(lies), None];
    }

    let window = round.window;

    if 2.0 * round.corner > window.width.min(window.height) {
        return [None; 2];
    }

    let past_the_corner = round.corner.max(TO_THE_MIDDLE_OF_A_PIXEL);
    let inside = |across: f32, down: f32| {
        let (left, top) = (
            (window.x + across).ceil() as i32,
            (window.y + down).ceil() as i32,
        );
        let right = (window.x + window.width - across).floor() as i32;
        let bottom = (window.y + window.height - down).floor() as i32;

        Rect::new(left, top, right - left, bottom - top).shared_with(&lies)
    };

    [
        inside(past_the_corner, TO_THE_MIDDLE_OF_A_PIXEL),
        inside(TO_THE_MIDDLE_OF_A_PIXEL, past_the_corner),
    ]
}

#[cfg(test)]
mod tests;
