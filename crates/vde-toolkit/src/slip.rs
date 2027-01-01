use vde_core::{Edge, Picture, Pixels, Size};
use vde_render::Renderer;
use vde_widgets::{Ink, Measure, Rect, Shape, Size as Letters, Sketch, Tiles, Wear};

use crate::{
    error::Result,
    mirror::Mirror,
    offscreen::{drawn, unmixed},
};

const FINER: f32 = 2.0;
const AROUND: f32 = 12.0;
const BESIDE_THE_POINTER: (i32, i32) = (12, 14);

pub struct Slip {
    line: String,
}

pub struct Bundle<'a> {
    pub first: &'a Picture,
    pub count: usize,
}

impl Bundle<'_> {
    const BEYOND: f32 = 8.0;

    fn drawn(&self, wear: &Wear, measure: &Measure) -> Vec<Shape> {
        const TALL: f32 = 20.0;
        const ASIDE: f32 = 6.0;

        let mut on = Sketch::new(wear, measure);

        let count = vde_words::numbers().whole(self.count as u64);
        let tall = on.of(TALL);

        let wide = (measure.width_in(Letters::Small, &count) + on.of(ASIDE) * 2.0).max(tall);
        let picture = Rect::new(
            0.0,
            0.0,
            self.first.size.width as f32,
            self.first.size.height as f32,
        );
        let (right, bottom) = (
            picture.right() + on.of(Self::BEYOND),
            picture.bottom() + on.of(Self::BEYOND),
        );

        let badge = Rect::new((right - wide).max(0.0), bottom - tall, wide, tall);

        on.picture(picture, self.first);
        on.fill(badge, wear.accent, tall / 2.0);
        on.middle(badge, &count, Ink::of(wear.on_accent, wear.accent).small());
        on.shapes
    }

    pub fn pictured(&self, renderer: &Renderer, wear: &Wear) -> Result<Pixels> {
        let measure = renderer.letters().measure(FINER);
        let beyond = measure.of(Self::BEYOND);
        let size = (
            even(self.first.size.width as f32 + beyond),
            even(self.first.size.height as f32 + beyond),
        );

        let pixels = drawn(
            renderer,
            (&self.drawn(wear, &measure), &[]),
            &Tiles::NONE,
            (0.0, 0.0),
            size,
            FINER,
        )?;

        Ok(unmixed(pixels))
    }
}

impl Slip {
    pub fn of(text: &str) -> Self {
        const MOST_LETTERS: usize = 60;

        let line = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default();

        Self {
            line: line
                .chars()
                .filter(|letter| !letter.is_control())
                .take(MOST_LETTERS)
                .collect(),
        }
    }

    fn size(&self, measure: &Measure) -> (f32, f32) {
        const WIDEST: f32 = 240.0;
        const ASIDE: f32 = 9.0;
        const TALL: f32 = 26.0;

        let wide = measure.width_as(Letters::Plain, false, &self.line);

        (
            wide.min(measure.of(WIDEST)) + measure.of(ASIDE) * 2.0,
            measure.of(TALL).max(measure.plain.height + measure.of(6.0)),
        )
    }

    fn drawn(&self, wear: &Wear, measure: &Measure) -> Vec<Shape> {
        const CORNER: f32 = 7.0;
        const ASIDE: f32 = 9.0;

        let mut on = Sketch::new(wear, measure);

        let around = on.of(AROUND);
        let (width, height) = self.size(measure);

        let slip = Rect::new(around, around, width, height);
        let line = Rect {
            x: slip.x + on.of(ASIDE),
            width: slip.width - on.of(ASIDE) * 2.0 + 1.0,
            ..slip
        };

        on.shade(slip, around, 0.3);
        on.fill(slip, wear.raised, on.of(CORNER));
        on.border(slip, wear.line, on.of(CORNER), on.thin());
        on.left(line, &self.line, Ink::of(wear.text, wear.raised));
        on.shapes
    }

    pub fn pictured(
        &self,
        renderer: &Renderer,
        wear: &Wear,
        is_leftward: bool,
    ) -> Result<(Pixels, (i32, i32))> {
        let pixels = self.drawn_out(renderer, wear, is_leftward)?;
        let across = beside(BESIDE_THE_POINTER.0, pixels.size.width, is_leftward);

        Ok((pixels, (across, BESIDE_THE_POINTER.1 - AROUND as i32)))
    }

    pub fn pictured_before(
        &self,
        edge: Edge,
        renderer: &Renderer,
        wear: &Wear,
        is_leftward: bool,
    ) -> Result<(Pixels, (i32, i32))> {
        const ABOVE_THE_POINTER: i32 = 6;

        let pixels = self.drawn_out(renderer, wear, is_leftward)?;
        let Size { width, height } = pixels.size;
        let grows_leftward = match edge {
            Edge::Left => false,
            Edge::Right => true,
            Edge::Top | Edge::Bottom => !is_leftward,
        };
        let down = if edge == Edge::Top {
            BESIDE_THE_POINTER.1 - AROUND as i32
        } else {
            AROUND as i32 - ABOVE_THE_POINTER - height / FINER as i32
        };

        Ok((pixels, (beside(0, width, grows_leftward), down)))
    }

    fn drawn_out(&self, renderer: &Renderer, wear: &Wear, is_leftward: bool) -> Result<Pixels> {
        let measure = renderer.letters().measure(FINER);
        let (width, height) = self.size(&measure);
        let around = measure.of(AROUND) * 2.0;

        let size = Size {
            width: even(width + around),
            height: even(height + around),
        };
        let mut shapes = self.drawn(wear, &measure);

        if is_leftward {
            shapes = Mirror::for_window(true, size.width as f32).shapes(&shapes, &measure);
        }

        let pixels = drawn(
            renderer,
            (&shapes, &[]),
            &Tiles::NONE,
            (0.0, 0.0),
            (size.width, size.height),
            FINER,
        )?;

        Ok(unmixed(pixels))
    }
}

const fn beside(across: i32, width: i32, is_leftward: bool) -> i32 {
    let around = AROUND as i32;

    if is_leftward {
        around - across - width / FINER as i32
    } else {
        across - around
    }
}

fn even(length: f32) -> i32 {
    (length / FINER).ceil() as i32 * FINER as i32
}

#[cfg(test)]
mod tests {
    use super::Slip;

    #[test]
    fn a_slip_says_the_first_line_that_says_something_and_no_more_than_fits() {
        assert_eq!(Slip::of("\n   \n\tfirst\tone  \nsecond").line, "firstone");
        assert_eq!(Slip::of(&"a".repeat(900)).line.len(), 60);
        assert_eq!(Slip::of("\n").line, "");
    }
}
