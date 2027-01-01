use std::rc::Rc;

use vde_core::{Rect, Rgb, Size};
use vde_toolkit::{
    Element, Lettered, Written,
    widgets::{self, Sketch},
};

use crate::{
    drawing::{Drawing, Shown},
    marks::At,
    things::Area,
};

#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub picture: Rect,
    pub on_the_screen: widgets::Rect,
}

impl Scene {
    fn point(&self, at: At) -> (f32, f32) {
        let Size { width, height } = self.picture.size;
        let across = self.on_the_screen.width / width.max(1) as f32;
        let down = self.on_the_screen.height / height.max(1) as f32;

        (
            self.on_the_screen.x + (at.x - self.picture.origin.x as f32) * across,
            self.on_the_screen.y + (at.y - self.picture.origin.y as f32) * down,
        )
    }

    pub fn area(&self, area: Area) -> widgets::Rect {
        let (left, top) = self.point(area.from);
        let (right, bottom) = self.point(area.to);

        widgets::Rect::new(
            left.round(),
            top.round(),
            (right - left).round(),
            (bottom - top).round(),
        )
    }
}

pub fn draw(shown: &Shown, scene: Scene, on: &mut Sketch<'_>) {
    const GRIP: f32 = 4.0;
    const SEEN_THROUGH: f32 = 0.35;

    let accent = on.wear.accent;

    for area in &shown.selected {
        on.faded(scene.area(*area), accent, SEEN_THROUGH, 0.0);
    }

    if let Some(around) = shown.around {
        dashed_around(scene.area(around), on);
    }

    for grip in &shown.grips {
        handle(scene.point(*grip), GRIP, on);
    }

    if let Some(caret) = shown.caret {
        on.fill(caret_of(caret, scene, on.of(2.0).max(1.0)), accent, 0.0);
    }
}

pub fn handle((x, y): (f32, f32), radius: f32, on: &mut Sketch<'_>) {
    const RING: f32 = 1.75;
    const HALO: f32 = 1.5;
    const SHADE: f32 = 0.3;

    let wear = *on.wear;
    let around = |radius: f32| {
        let side = (2.0 * radius).round();

        widgets::Rect::new(
            (x - side / 2.0).round(),
            (y - side / 2.0).round(),
            side,
            side,
        )
    };
    let outer = around(on.of(radius + RING / 2.0));
    let inner = around(on.of(radius - RING / 2.0));
    let halo = around(on.of(radius + HALO));

    on.faded(halo, Rgb::new(0, 0, 0), SHADE, halo.width / 2.0);
    on.fill(outer, light_of(wear.text, wear.ground), outer.width / 2.0);
    on.fill(inner, wear.accent, inner.width / 2.0);
}

fn light_of(one: Rgb, other: Rgb) -> Rgb {
    let brightness = |colour: Rgb| {
        299 * u32::from(colour.red) + 587 * u32::from(colour.green) + 114 * u32::from(colour.blue)
    };

    if brightness(one) > brightness(other) {
        one
    } else {
        other
    }
}

fn dashed_around(around: widgets::Rect, on: &mut Sketch<'_>) {
    const DASH: f32 = 5.0;

    let wear = *on.wear;
    let light = light_of(wear.text, wear.ground);
    let thin = on.of(1.5).max(1.0).round();
    let dash = on.of(DASH).round().max(1.0);
    let sides = [
        (
            widgets::Rect::new(around.x, around.y, around.width, thin),
            true,
        ),
        (
            widgets::Rect::new(around.x, around.bottom() - thin, around.width, thin),
            true,
        ),
        (
            widgets::Rect::new(around.x, around.y, thin, around.height),
            false,
        ),
        (
            widgets::Rect::new(around.right() - thin, around.y, thin, around.height),
            false,
        ),
    ];

    for (side, is_across) in sides {
        on.fill(side, light, 0.0);

        let length = if is_across { side.width } else { side.height };
        let mut from = 0.0;

        while from < length {
            let long = dash.min(length - from);
            let part = if is_across {
                widgets::Rect::new(side.x + from, side.y, long, thin)
            } else {
                widgets::Rect::new(side.x, side.y + from, thin, long)
            };

            on.fill(part, wear.accent, 0.0);
            from += 2.0 * dash;
        }
    }
}

pub fn typed_on<M: Clone + 'static>(
    drawing: &Drawing,
    below: Element<M>,
    scene: impl Fn(widgets::Rect) -> Scene + 'static,
    written: impl Fn(Written) -> M + 'static,
    entered: M,
) -> Element<M> {
    let (Some(writing), Some(caret)) = (&drawing.writing, drawing.shown().caret) else {
        return below;
    };

    Element::Lettered(
        Lettered {
            key: format!("words-{}", writing.turn),
            field: writing.field.clone(),
            caret: Rc::new(move |rect| caret_of(caret, scene(rect), 1.0)),
            typed: drawing.typing(),
            written: Rc::new(written),
            entered,
        },
        Box::new(below),
    )
}

fn caret_of(caret: Area, scene: Scene, width: f32) -> widgets::Rect {
    widgets::Rect {
        width,
        ..scene.area(caret)
    }
}
