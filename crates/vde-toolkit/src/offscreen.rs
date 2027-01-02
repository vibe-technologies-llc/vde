mod check;
mod film;
mod walk;

use std::{
    env,
    time::{Duration, Instant},
};

use vde_color::Display;
use vde_config::Settings;
use vde_core::{KeyEvent, Pixels, Size};
use vde_render::{Framed, Onto, PlacedCells, Renderer, Scene, Sketched};
use vde_wayland::{Pointed, SCALE_ONE, Touched};
use vde_widgets::{Entry, Measure, Moment, Mover, Rect, Shape, Stand, Tiles};

pub use self::{
    check::{
        Checked, Exception, ExceptionKind, Finding, FindingKind, TextSize, ThemeChecked,
        target_meets_size,
    },
    film::Film,
    walk::Walked,
};
use crate::{
    app::App,
    desk::{Desk, Wish},
    error::{Error, Result},
    face::Face,
    mirror::{self, Mirror},
    touch::{Surface, Touch},
    window::writing_of,
};

pub const BESIDE_WHAT_IS_RAISED: i32 = 32;
const SCALE: &str = "VDE_PICTURED_AT";

pub struct Offscreen<A: App> {
    face: Face<A>,
    touch: Touch,
}

impl<A: App> Offscreen<A> {
    pub fn of(app: A, settings: &Settings, measure: Measure) -> Self {
        let scale = (measure.scale * SCALE_ONE as f32).round() as u32;
        let mut face = Face::new(app, settings, Desk::default(), measure);

        face.extent.scale = scale;
        face.is_still = true;
        face.extent.states.is_full_screen = !face.is_a_window();
        face.fits(face.extent, None);
        face.is_settled(settings, Instant::now());
        face.settle(Instant::now());
        Self {
            face,
            touch: Touch::default(),
        }
    }

    pub fn measure_of(renderer: &Renderer, settings: &Settings) -> Measure {
        Self::measure_at(renderer, settings, scale_of_the_pictures())
    }

    pub fn measure_at(renderer: &Renderer, settings: &Settings, scale: f32) -> Measure {
        renderer.letters().write_with(&writing_of(settings));
        renderer.letters().measure(scale)
    }

    pub const fn app(&self) -> &A {
        &self.face.app
    }

    pub const fn app_mut(&mut self) -> &mut A {
        &mut self.face.app
    }

    pub fn stands_its_dialogs_apart(&mut self) {
        self.face.stands_its_dialogs_apart();
    }

    pub fn turns_to_its_dialog(&mut self) {
        if self.face.wants_a_window_for_its_dialog() {
            self.face.dialog_stands_apart();
            self.face.settle(Instant::now());
        }
    }

    pub fn says(&mut self, message: A::Message) {
        self.face.say(message, Instant::now());
        self.face.settle(Instant::now());
    }

    pub fn points(&mut self, pointed: Pointed) {
        self.face.point(pointed, Instant::now());
        self.face.settle(Instant::now());
    }

    pub fn feels(&mut self, touched: Touched) {
        let factor = self.face.extent.factor();

        self.touch.hear(
            Surface::Window,
            touched,
            &mut self.face,
            |x, y| (x, y),
            factor,
            Instant::now(),
        );
        self.face.settle(Instant::now());
    }

    pub fn hangs_a_card(&mut self, at: (f64, f64)) -> bool {
        let takes = self.face.card_hangs(Some(at), Instant::now());

        self.face.settle(Instant::now());
        takes
    }

    pub fn lies_at(&self, told: &str) -> Option<Rect> {
        self.face
            .page
            .targets
            .iter()
            .find(|target| target.told.as_deref() == Some(told))
            .map(|target| self.in_logical_units(target.rect))
            .or_else(|| {
                self.face
                    .page
                    .hints
                    .iter()
                    .find(|hint| hint.words == told)
                    .map(|hint| self.in_logical_units(hint.place))
            })
            .or_else(|| {
                self.face
                    .page
                    .brought
                    .iter()
                    .find(|(name, _)| name == told)
                    .map(|(_, rect)| self.in_logical_units(*rect))
            })
    }

    fn in_logical_units(&self, rect: Rect) -> Rect {
        let factor = self.face.extent.factor();

        Rect::new(
            rect.x / factor,
            rect.y / factor,
            rect.width / factor,
            rect.height / factor,
        )
    }

    #[cfg(test)]
    pub(crate) fn lies_at_target(&self, place: usize) -> Rect {
        self.face.page.targets[place].rect
    }

    #[cfg(test)]
    pub(crate) fn opens_beside(&self) -> Option<(Rect, vde_core::Edge)> {
        self.face.to_raise()?.beside
    }

    #[cfg(test)]
    pub(crate) fn surface(&self) -> (i32, i32) {
        let window = self.face.extent.window();

        (window.width as i32, window.height as i32)
    }

    pub fn on_the_surface(&self, (x, y): (f32, f32)) -> (f64, f64) {
        let margins = self.face.extent.margins();

        (
            f64::from(x) + f64::from(margins.left),
            f64::from(y) + f64::from(margins.top),
        )
    }

    pub fn lies_where(&self, area: &str) -> Option<Rect> {
        let page = &self.face.page;

        page.areas
            .iter()
            .find(|placed| placed.key == area)
            .map(|placed| self.in_logical_units(placed.rect))
    }

    pub fn hears_what_is_posted(&mut self) {
        self.face.take_what_is_posted(Instant::now());
        self.face.lets_the_app_catch_up(Instant::now());
        self.face.settle(Instant::now());
    }

    pub const fn moves(&mut self) {
        self.face.is_still = false;
    }

    pub fn waits(&mut self, time: Duration) {
        self.face.go_on(Instant::now() + time);
        self.face.settle(Instant::now());
    }

    pub const fn raises_what_opens(&mut self) {
        self.face.raises_menus = true;
    }

    pub fn raised(&self) -> Option<Rect> {
        let card = self.face.to_raise()?.card;
        let width = self.face.extent.window().width;

        let card = if mirror::is_leftward_now() {
            Rect {
                x: width - card.right(),
                ..card
            }
        } else {
            card
        };

        Some(self.in_logical_units(card))
    }

    pub fn types(&mut self, event: &KeyEvent) {
        self.face.typed(event, Instant::now());
        self.face.settle(Instant::now());
    }

    pub fn offers(&mut self, menu: Vec<Vec<Entry<A::Message>>>) {
        self.face.desk.offer(menu);
        self.face.take_back(Instant::now());
        self.face.settle(Instant::now());
    }

    pub fn raises(&mut self, leaf: &'static str) {
        self.face.desk.raise(leaf);
        self.face.take_back(Instant::now());
        self.face.settle(Instant::now());
    }

    pub fn is_sized(&mut self, width: u32, height: u32) {
        let mut extent = self.face.extent;

        extent.width = width;
        extent.height = height;
        self.face.fits(extent, None);
        self.face.settle(Instant::now());
    }

    pub fn fills_the_screen(&mut self, fills: bool) {
        let mut extent = self.face.extent;

        extent.states.is_full_screen = fills;
        self.face.fits(extent, None);
        self.face.settle(Instant::now());
    }

    pub fn loses_the_keys(&mut self) {
        self.face.left_the_keys(Instant::now());
        self.face.settle(Instant::now());
    }

    pub fn is_asked_to_close(&mut self) {
        self.face.asks_to_close(Instant::now());
    }

    pub fn wishes(&mut self) -> Vec<Wish> {
        self.face.wishes()
    }

    pub fn shapes(&self) -> Vec<Shape> {
        if !mirror::is_leftward_now() {
            return self.face.shapes.clone();
        }

        Mirror::for_window(true, self.face.extent.window().width)
            .shapes(&self.face.shapes, &self.face.measure)
    }

    pub fn heard(&mut self) -> vde_aloud::Node {
        let was_heard = self.face.is_heard;

        self.face.is_told_of_the_screen_reader(true);
        self.face.settle(Instant::now());

        let window = self.face.heard(true).window;

        if !was_heard {
            self.face.is_told_of_the_screen_reader(false);
        }

        window
    }

    pub fn pictured(&mut self, renderer: &Renderer) -> Result<Pixels> {
        let window = self.face.extent.window();

        drawn(
            renderer,
            (&self.shapes(), &self.face.cells),
            &self.face.tiles(),
            (0.0, 0.0),
            (window.width as i32, window.height as i32),
            self.face.extent.factor(),
        )
    }

    pub fn pictured_raised(&mut self, renderer: &Renderer) -> Result<Option<Pixels>> {
        let Some(rise) = self.face.to_raise() else {
            return Ok(None);
        };
        let card = rise.card;
        let shapes = if mirror::is_leftward_now() {
            let mut mirror = Mirror::for_window(true, card.width);

            mirror.set(true, card.x, card.width);
            mirror.shapes(&self.face.risen, &self.face.measure)
        } else {
            self.face.risen.clone()
        };

        let around = BESIDE_WHAT_IS_RAISED;

        drawn(
            renderer,
            (&shapes, &[]),
            &Tiles::NONE,
            (
                around as f32 - card.x.round(),
                around as f32 - card.y.round(),
            ),
            (
                card.width.ceil() as i32 + 2 * around,
                card.height.ceil() as i32 + 2 * around,
            ),
            self.face.extent.factor(),
        )
        .map(Some)
    }
}

fn scale_of_the_pictures() -> f32 {
    env::var(SCALE)
        .ok()
        .and_then(|scale| scale.parse().ok())
        .filter(|scale| (1.0..=3.0).contains(scale))
        .unwrap_or(1.0)
}

pub(crate) fn unmixed(mut pixels: Pixels) -> Pixels {
    for pixel in pixels.bytes.as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>().0 {
        let whole = u16::from(pixel[3]);

        if whole > 0 && whole < 255 {
            for part in &mut pixel[..3] {
                *part = (u16::from(*part) * 255 / whole).min(255) as u8;
            }
        }
    }

    pixels
}

pub(crate) fn drawn(
    renderer: &Renderer,
    (shapes, cells): (&[Shape], &[PlacedCells]),
    tiles: &Tiles,
    from: (f32, f32),
    (width, height): (i32, i32),
    scale: f32,
) -> Result<Pixels> {
    let size = Size { width, height };
    let moment = Moment {
        now: Instant::now(),
        is_still: false,
        stand: Stand {
            size: (width.unsigned_abs(), height.unsigned_abs()),
            scale,
        },
    };
    let mut mover = Mover::default();

    mover.begin(tiles, moment);
    mover.place(shapes.iter(), moment);
    painted(
        renderer,
        (mover.placed().to_vec(), cells),
        from,
        size,
        scale,
    )
}

fn painted(
    renderer: &Renderer,
    (shapes, cells): (Vec<Shape>, &[PlacedCells]),
    from: (f32, f32),
    size: Size,
    scale: f32,
) -> Result<Pixels> {
    let mut canvas = renderer.canvas_to_read(Onto::plain(size), &Display::SRGB)?;
    let mut scene = Scene::default();

    scene.framed = Some(Framed::see_through(size));

    for placed in cells {
        scene.cells(placed.clone());
    }

    scene.sketched(Sketched {
        shapes,
        from,
        scale,
        stretched: (1.0, 1.0),
    });
    canvas.draw_to_read(&scene)?;

    let bytes = canvas.read()?.ok_or(Error::NothingWasDrawn)?.to_vec();

    Ok(Pixels { size, bytes })
}
