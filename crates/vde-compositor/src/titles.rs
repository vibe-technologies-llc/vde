mod from_above;

use std::{cell::RefCell, collections::HashMap, time::Instant};

use from_above::Below;
use vde_core::{Picture, Rect, Rgba, Scale};
use vde_render::{Letters, Quad, Round as Cut, Scene, Sketched, Writing};
use vde_theme::Wear;
use vde_widgets::{Chrome, Measure, Moment, Mover, Shape, Sketch, Stand, Tiles};

use crate::shell::{Frame, Order, Piece, Placed, Round, Shell, SurfaceId};

#[derive(Clone, Debug, PartialEq)]
pub struct Letterhead {
    pub wear: Wear,
    pub writing: Writing,
    pub order: Order,
}

struct Titled {
    frame: Frame,
    icon: Option<Picture>,
    shapes: Vec<Shape>,
}

pub struct Titles {
    head: Letterhead,
    seen_from_above: RefCell<HashMap<(SurfaceId, Scale), Below>>,
    measures: RefCell<HashMap<Scale, Measure>>,
    drawn: RefCell<HashMap<(SurfaceId, Scale, bool), Titled>>,
}

impl Titles {
    pub fn of(head: Letterhead, letters: &Letters) -> Self {
        letters.write_with(&head.writing);

        Self {
            head,
            seen_from_above: RefCell::default(),
            measures: RefCell::default(),
            drawn: RefCell::default(),
        }
    }

    #[must_use]
    pub fn written_with(&self, letters: &Letters) -> Self {
        Self::of(self.head.clone(), letters)
    }

    pub fn heed(&mut self, head: &Letterhead, letters: &Letters) {
        if self.head != *head {
            *self = Self::of(head.clone(), letters);
        }
    }

    pub fn forget(&self, frame: SurfaceId) {
        self.drawn
            .borrow_mut()
            .retain(|(known, ..), _| *known != frame);
        self.seen_from_above
            .borrow_mut()
            .retain(|(known, _), _| *known != frame);
    }

    pub fn draw(
        &self,
        placed: &Placed,
        (shell, letters): (&Shell, &Letters),
        (area, whole, scale): (Rect, Rect, Scale),
        scene: &mut Scene,
    ) {
        match placed.piece {
            Piece::Picture => {}

            Piece::Shadow => {
                scene.shadow((area.size.width - whole.size.width).max(0) as f32 / 4.0);
            }

            Piece::Shade => scene.quad(Quad {
                area,
                colour: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: u8::MAX,
                },
                corner: 0,
            }),

            Piece::Line | Piece::Seam | Piece::Ring | Piece::Crown | Piece::Handle => {
                self.draw_the_line(placed, whole, scale, scene);
            }

            Piece::Bar => {
                let mut drawn = self.drawn.borrow_mut();

                let key = (placed.surface, scale, placed.is_former);
                let known = drawn.get(&key);

                if let Some(frame) = shell.frame_of(placed.surface) {
                    let frame = match placed.round {
                        Some(round) if placed.is_former => Frame {
                            size: round.area.size,
                            ..frame
                        },
                        _ => frame,
                    };
                    let side = frame.look.side_of_an_icon(scale.factor() as f32);
                    let icon = shell.icon_of_frame(placed.surface, side as u32);

                    if known.is_none_or(|known| (&known.frame, &known.icon) != (&frame, &icon)) {
                        let shapes = self.shapes_of(&frame, icon.as_ref(), scale, letters);
                        let titled = Titled {
                            frame,
                            icon,
                            shapes,
                        };

                        drawn.insert(key, titled);
                    }
                }

                let Some(titled) = drawn.get(&key) else {
                    return;
                };
                let share = |now: i32, at_rest: i32| {
                    if now == at_rest {
                        1.0
                    } else {
                        now as f32 / at_rest.max(1) as f32
                    }
                };
                let at_rest = scale.area(Rect {
                    size: titled.frame.size,
                    ..Rect::default()
                });

                scene.within(Some(area));
                scene.sketched(Sketched {
                    shapes: titled.shapes.clone(),
                    from: (whole.origin.x as f32, whole.origin.y as f32),
                    scale: scale.factor() as f32,
                    stretched: (
                        share(whole.size.width, at_rest.size.width),
                        share(whole.size.height, at_rest.size.height),
                    ),
                });
            }
        }
    }

    fn draw_the_line(&self, placed: &Placed, whole: Rect, scale: Scale, scene: &mut Scene) {
        let measure = Measure::like(scale.factor() as f32, 1.0, 1.0);
        let mut on = Sketch::new(&self.head.wear, &measure);

        let thin = on.thin();
        let corner = placed.round.map_or(0.0, |round| round.corner) * scale.factor() as f32;

        let (line, accent) = (self.head.wear.line, self.head.wear.accent);
        let within = rect_of(whole);

        match placed.piece {
            Piece::Seam => {
                on.fill(
                    vde_widgets::Rect {
                        x: within.right() - thin,
                        width: thin,
                        ..within
                    },
                    line,
                    0.0,
                );
                on.fill(
                    vde_widgets::Rect {
                        y: within.bottom() - thin,
                        height: thin,
                        ..within
                    },
                    line,
                    0.0,
                );
            }

            Piece::Ring => {
                let beyond_the_cut = vde_widgets::Rect::new(
                    within.x - thin,
                    within.y - thin,
                    within.width + 2.0 * thin,
                    within.height + 2.0 * thin,
                );
                let width = on.of(2.0) + thin;

                on.border(beyond_the_cut, accent, corner + thin, width);
            }

            Piece::Crown => {
                let height = on.of(3.0);

                on.fill(vde_widgets::Rect { height, ..within }, accent, 0.0);
            }

            Piece::Handle => {
                let round = within.width.min(within.height) / 2.0;

                on.fill(within, accent, round);
            }

            _ => on.border(within, line, corner, thin),
        }

        scene.sketched(Sketched {
            shapes: on.shapes,
            from: (0.0, 0.0),
            scale: scale.factor() as f32,
            stretched: (1.0, 1.0),
        });
    }

    fn shapes_of(
        &self,
        frame: &Frame,
        icon: Option<&Picture>,
        scale: Scale,
        letters: &Letters,
    ) -> Vec<Shape> {
        let factor = scale.factor() as f32;
        let mut measures = self.measures.borrow_mut();

        let measure = measures
            .entry(scale)
            .or_insert_with(|| letters.measure(factor));
        let window = rect_of(scale.area(Rect {
            size: frame.size,
            ..Rect::default()
        }));

        let mut chrome = self
            .head
            .order
            .of_the_parts(Chrome::titled(window, measure, frame.look));
        let mut on = Sketch::new(&self.head.wear, measure);

        chrome.presses(frame.pressed);
        on.fill(
            vde_widgets::Rect {
                height: chrome.whole.height + 1.0,
                ..window
            },
            self.head.wear.bar,
            0.0,
        );
        chrome.draw_titled(&frame.title, frame.pointed, frame.look, &mut on);

        if let Some(icon) = icon {
            chrome.draw_the_icon(icon, &mut on);
        }

        at_rest(&on.shapes, window, factor)
    }
}

pub fn cut_of(round: Round, whole: Rect, scale: Scale, opacity: f32) -> Cut {
    Cut {
        window: rect_of(whole),
        corner: round.corner * scale.factor() as f32,
        opacity,
    }
}

fn at_rest(shapes: &[Shape], window: vde_widgets::Rect, scale: f32) -> Vec<Shape> {
    let mut mover = Mover::default();
    let moment = Moment {
        now: Instant::now(),
        is_still: true,
        stand: Stand {
            size: (window.width as u32, window.height as u32),
            scale,
        },
    };

    mover.begin(&Tiles::NONE, moment);
    mover.place(shapes.iter(), moment);
    mover.placed().to_vec()
}

const fn rect_of(area: Rect) -> vde_widgets::Rect {
    vde_widgets::Rect::new(
        area.origin.x as f32,
        area.origin.y as f32,
        area.size.width as f32,
        area.size.height as f32,
    )
}
