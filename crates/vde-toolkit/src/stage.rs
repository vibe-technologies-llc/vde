use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    time::Instant,
};

use vde_core::Size;
use vde_render::{Framed, PlacedCells, Renderer, Scene, Sketched};
use vde_wayland::{Brightness, Canvas, Shown, is_ready};
use vde_widgets::{GrowsFrom, Moment, Mover, Shape, Stand, Tiles};

use crate::{
    app::own_name,
    error::{Error, Result},
    glazing::{Glazed, Pane, glazed},
    sheets::{Asked, Sheets},
    want::Want,
};

struct Drawing {
    at: usize,
    done: Option<OwnedFd>,
    shown: Shown,
    serial: Option<u32>,
    behind: Vec<(vde_core::Rect, u32)>,
}

struct Showing {
    takes_linear_light: bool,
    shows_more_than_srgb: bool,
    light: Brightness,
}

pub struct Picture<'a> {
    pub shapes: &'a [Shape],
    pub cells: &'a [PlacedCells],
    pub tiles: &'a Tiles,
    pub from: (f32, f32),
    pub framed: Option<Framed>,
    pub size: Size,
    pub stand: Stand,
    pub grows_from: Option<GrowsFrom>,
    pub is_still: bool,
    pub only_fades: bool,
    pub pace: f32,
    pub shown: Shown,
    pub seen_through: Option<f32>,
}

pub struct Stage {
    pub serial: Option<u32>,
    pub moves_at: Option<Instant>,
    format: u32,
    awaits_a_frame: bool,
    mover: Mover,
    drawing: Option<Drawing>,
    sheets: Option<Sheets>,
    former: Vec<Sheets>,
    want: Want,
    canvas: Canvas,
}

impl Stage {
    pub fn on(canvas: Canvas, format: u32) -> Self {
        Self {
            serial: None,
            moves_at: None,
            format,
            awaits_a_frame: false,
            mover: Mover::default(),
            drawing: None,
            sheets: None,
            former: Vec::new(),
            want: Want::default(),
            canvas,
        }
    }

    pub const fn is_unseen_yet(&self) -> bool {
        self.sheets.is_none() && self.drawing.is_none()
    }

    pub const fn can_draw(&self) -> bool {
        self.serial.is_some()
            && !self.awaits_a_frame
            && self.drawing.is_none()
            && self.want.tries_at().is_none()
    }

    pub fn may_try_again(&mut self, now: Instant) {
        self.want.may_try_again(now);
    }

    pub fn goes_on_at(&self, now: Instant) -> Option<Instant> {
        self.moves_at
            .filter(|until| *until > now || self.can_draw())
            .into_iter()
            .chain(self.want.tries_at())
            .min()
    }

    pub fn goes_without_a_frame(&mut self, error: &Error, now: Instant) {
        if self.want.is_felt(now) {
            eprintln!(
                "{}: nothing new can be drawn now, and what was drawn last stays: {error}{}",
                own_name(),
                std::error::Error::source(error)
                    .map_or_else(String::new, |why| format!(", because {why}"))
            );
        }
    }

    pub fn forget_what_is_drawn(&mut self) {
        self.drawing = None;
        self.sheets = None;
        self.former.clear();
    }

    pub fn takes_input_at(&mut self, parts: Option<&[vde_core::Rect]>) {
        self.canvas.takes_input_at(parts.map(<[_]>::to_vec));
    }

    pub fn moves_by(&self, now: Instant) -> bool {
        self.moves_at.is_some_and(|at| at <= now)
    }

    pub fn done(&self) -> Option<BorrowedFd<'_>> {
        self.drawing.as_ref()?.done.as_ref().map(AsFd::as_fd)
    }

    pub const fn is_seen(&mut self) {
        self.awaits_a_frame = false;
    }

    pub fn was_freed(&mut self, buffer: u64) {
        for sheets in self.former.iter_mut().chain(&mut self.sheets) {
            sheets.was_freed(buffer);
        }

        self.former.retain(|sheets| !sheets.are_all_free());
    }

    pub fn draw(
        &mut self,
        picture: &Picture<'_>,
        renderer: &Renderer,
        wire: &mut vde_wayland::Window,
        now: Instant,
    ) -> Result<bool> {
        match self.drawn(picture, renderer, wire, now) {
            Err(error) if error.may_pass() => {
                self.goes_without_a_frame(&error, now);
                renderer.lets_go_of_what_it_can_spare();
                Ok(false)
            }

            Ok(true) => {
                self.want.is_met();
                Ok(true)
            }

            otherwise => otherwise,
        }
    }

    fn drawn(
        &mut self,
        picture: &Picture<'_>,
        renderer: &Renderer,
        wire: &mut vde_wayland::Window,
        now: Instant,
    ) -> Result<bool> {
        let &Picture {
            shapes,
            size,
            shown,
            ..
        } = picture;

        let asked = asked_for(
            shapes,
            &Showing {
                takes_linear_light: wire.takes_linear_light(),
                shows_more_than_srgb: wire.shows_more_than_srgb(),
                light: wire.light_shown(),
            },
        );

        let fits = self
            .sheets
            .as_ref()
            .is_some_and(|sheets| sheets.size == size && sheets.asked == asked);

        if !fits {
            let made = Sheets::new(renderer, wire, size, self.format, asked)?;

            self.former.extend(self.sheets.replace(made));
        }

        let Some(sheets) = &mut self.sheets else {
            return Ok(false);
        };

        if !sheets.has_a_free_one() {
            return Ok(false);
        }

        let Staged {
            scene,
            behind,
            moves_at,
        } = staged(&mut self.mover, picture, now);

        self.moves_at = moves_at;
        self.drawing = sheets.draw(&scene)?.map(|(at, done)| Drawing {
            at,
            done,
            shown,
            serial: self.serial,
            behind,
        });
        Ok(true)
    }

    pub fn show(&mut self) {
        let is_done = |drawing: &mut Drawing| {
            drawing
                .done
                .as_ref()
                .is_none_or(|done| is_ready(done.as_fd()))
        };

        if let (
            Some(Drawing {
                at,
                shown,
                serial,
                behind,
                ..
            }),
            Some(sheets),
        ) = (self.drawing.take_if(is_done), &self.sheets)
        {
            self.canvas.blurs_behind(behind);
            self.canvas.prepare(&Shown { serial, ..shown }, false);
            self.canvas
                .show_changed(sheets.buffer(at), sheets.changed());
            self.awaits_a_frame = true;
        }
    }
}

pub struct Staged {
    pub scene: Scene,
    pub behind: Vec<(vde_core::Rect, u32)>,
    pub moves_at: Option<Instant>,
}

pub fn staged(mover: &mut Mover, picture: &Picture<'_>, now: Instant) -> Staged {
    let &Picture {
        shapes,
        cells,
        tiles,
        from,
        framed,
        stand,
        grows_from,
        is_still,
        only_fades,
        pace,
        seen_through,
        ..
    } = picture;

    let moment = Moment {
        now,
        is_still,
        stand,
    };

    mover.goes_at(pace);
    mover.only_fades(only_fades);
    mover.grows_from(grows_from);
    mover.begin(tiles, moment);

    let moves_at = mover.place(shapes.iter(), moment);
    let Glazed { shapes, panes } = match seen_through {
        Some(seen_through) => glazed(mover.placed(), seen_through),

        None => Glazed {
            shapes: mover.placed().to_vec(),
            panes: Vec::new(),
        },
    };
    let behind = panes
        .iter()
        .map(|pane| on_the_surface(pane, from, stand.scale))
        .collect();
    let mut scene = Scene::default();

    scene.framed = framed;

    for placed in cells {
        scene.cells(placed.clone());
    }

    scene.sketched(Sketched {
        shapes,
        from,
        scale: stand.scale,
        stretched: (1.0, 1.0),
    });

    Staged {
        scene,
        behind,
        moves_at,
    }
}

fn on_the_surface(pane: &Pane, from: (f32, f32), scale: f32) -> (vde_core::Rect, u32) {
    let whole = |length: f32| (length / scale).round() as i32;
    let rect = pane.rect.moved(from.0, from.1);

    let (left, top) = (whole(rect.x), whole(rect.y));

    (
        vde_core::Rect::new(
            left,
            top,
            whole(rect.right()) - left,
            whole(rect.bottom()) - top,
        ),
        whole(pane.radius).unsigned_abs(),
    )
}

fn asked_for(shapes: &[Shape], showing: &Showing) -> Asked {
    let needs_more = |shape: &Shape| match shape {
        Shape::Picture { picture, .. } if picture.is_deep() => showing.takes_linear_light,

        Shape::Picture { picture, .. } => {
            showing.shows_more_than_srgb && picture.colours().is_some()
        }

        _ => false,
    };

    if shapes.iter().any(needs_more) {
        Asked::InLight(showing.light)
    } else {
        Asked::Plain
    }
}

#[cfg(test)]
mod tests {
    use vde_color::{Colours, Primaries, Signal};
    use vde_core::{Bytes, Deep, Lit, Picture, Pixels, Size, Written};
    use vde_wayland::Brightness;
    use vde_widgets::{Rect, Shape};

    use super::{Asked, Showing, asked_for};

    fn shown(written: impl Into<Written>) -> Shape {
        let written = written.into();
        let pixels = Pixels {
            size: Size {
                width: 1,
                height: 1,
            },
            bytes: Bytes::from(vec![0; written.bytes_of_one()]),
        };

        Shape::Picture {
            rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            picture: Picture::written_in(pixels, written),
            opacity: 1.0,
        }
    }

    fn on_a_screen(takes_linear_light: bool, shows_more_than_srgb: bool) -> Showing {
        Showing {
            takes_linear_light,
            shows_more_than_srgb,
            light: Brightness::UP_TO_WHITE,
        }
    }

    #[test]
    fn a_window_is_in_half_floats_only_while_a_wide_picture_is_in_it_on_a_screen_that_shows_more() {
        let in_display_p3 = Colours {
            primaries: Primaries::DISPLAY_P3,
            signal: Signal::Srgb,
        };
        let wide = [shown(None), shown(Some(in_display_p3))];
        let usual = [shown(None)];

        let in_light = Asked::InLight(Brightness::UP_TO_WHITE);

        assert_eq!(asked_for(&wide, &on_a_screen(true, true)), in_light);
        assert_eq!(asked_for(&wide, &on_a_screen(true, false)), Asked::Plain);
        assert_eq!(asked_for(&usual, &on_a_screen(true, true)), Asked::Plain);
        assert_eq!(asked_for(&[], &on_a_screen(true, true)), Asked::Plain);
    }

    #[test]
    fn a_deep_picture_is_in_half_floats_wherever_the_compositor_takes_them() {
        let in_ten_bits = Written::InTenBits(Deep {
            colours: Colours {
                primaries: Primaries::BT709,
                signal: Signal::REFERENCE,
            },
            most_light: 1.0,
        });
        let see_through = Written::InHalfFloats(Lit {
            primaries: Primaries::BT709,
            most_light: 1.0,
        });
        let in_light = Asked::InLight(Brightness::UP_TO_WHITE);

        for written in [in_ten_bits, see_through] {
            let deep = [shown(written)];

            assert_eq!(asked_for(&deep, &on_a_screen(true, false)), in_light);
            assert_eq!(asked_for(&deep, &on_a_screen(false, false)), Asked::Plain);
        }
    }
}
