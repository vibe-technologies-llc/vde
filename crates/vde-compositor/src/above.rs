use std::os::fd::{AsFd, OwnedFd};

use vde_color::{Described, Display, Filter, Stored};
use vde_core::{DmaBuf, Point, Rect, Seen, Size, Turn};
use vde_render::{Canvas, Framed, Half, Image, Onto, Picture as Drawn, Renderer, Scene};

use crate::{
    error::{Error, Result},
    outside::kms::{Laid, Output, Picture, Pointing},
};

#[derive(Clone)]
pub struct Pointed {
    pub number: u64,
    pub area: Rect,
    pub tip: Point,
    pub seen: Seen,
    pub picture: Drawn,
    pub colours: Described,
    pub stored: Stored,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Kind {
    number: u64,
    size: Size,
    seen: Seen,
    stored: Stored,
}

pub struct Above {
    canvas: Canvas,
    first: Picture,
    second: Picture,
    front: Half,
    turn: Turn,
    whole: Size,
    largest: Size,
    drawn: Option<Kind>,
    at: Option<Point>,
}

pub struct Next {
    drawn: Option<Kind>,
    at: Option<Point>,
    front: Half,
    ready: Option<OwnedFd>,
    has_changed: bool,
}

impl Pointed {
    fn kind(&self) -> Kind {
        Kind {
            number: self.number,
            size: self.area.size,
            seen: self.seen,
            stored: self.stored,
        }
    }

    pub fn image(&self) -> Image {
        Image {
            area: self.area,
            seen: self.seen,
            picture: self.picture.clone(),
            opacity: 1.0,
            colours: self.colours,
            stored: self.stored,
            is_opaque: false,
        }
    }
}

impl Above {
    pub fn on(
        output: &Output,
        renderer: &Renderer,
        display: &Display,
        turn: Turn,
    ) -> Result<Option<Self>> {
        let Some(largest) = output.largest_pointer() else {
            return Ok(None);
        };
        let onto = Onto {
            turn,
            ..Onto::plain(largest)
        };
        let canvas = renderer.canvas_onto(onto, &output.modifiers_of_a_pointer(), display)?;
        let picture = |half| {
            let exported = canvas.exported(half)?;

            Ok::<_, Error>(output.picture_of_a_pointer(&DmaBuf {
                format: DmaBuf::ARGB8888,
                ..exported
            })?)
        };

        Ok(Some(Self {
            first: picture(Half::First)?,
            second: picture(Half::Second)?,
            canvas,
            front: Half::default(),
            turn,
            whole: turn.size(output.size()),
            largest: turn.size(largest),
            drawn: None,
            at: None,
        }))
    }

    pub fn corrects_for(&mut self, display: &Display, filter: Filter) -> Result<()> {
        self.canvas.corrects_for(display, filter)?;
        self.drawn = None;
        Ok(())
    }

    pub const fn has_room_for(&self, pointed: &Pointed) -> bool {
        let size = pointed.area.size;

        size.width <= self.largest.width && size.height <= self.largest.height
    }

    pub const fn was_taken_away(&mut self) {
        self.at = None;
    }

    pub fn next(&mut self, pointed: Option<&Pointed>, is_told_anew: bool) -> Result<Next> {
        let mut next = Next {
            drawn: self.drawn,
            at: pointed.map(|pointed| pointed.area.origin),
            front: self.front,
            ready: None,
            has_changed: is_told_anew,
        };

        if let Some(pointed) = pointed
            && self.drawn != Some(pointed.kind())
        {
            next.front = self.front.other();
            next.drawn = Some(pointed.kind());
            next.ready = self.draw(pointed, next.front)?;
            next.has_changed = true;
        }

        next.has_changed |= next.at != self.at;
        Ok(next)
    }

    fn draw(&mut self, pointed: &Pointed, onto: Half) -> Result<Option<OwnedFd>> {
        let mut scene = Scene::default();

        scene.framed = Some(Framed::see_through(self.largest));
        scene.image(Image {
            area: Rect {
                size: pointed.area.size,
                ..Rect::default()
            },
            ..pointed.image()
        });

        Ok(self.canvas.draw(&scene, onto)?)
    }

    pub fn pointing<'a>(&'a self, next: &'a Next) -> Pointing<'a> {
        match next.at {
            _ if !next.has_changed => Pointing::AsBefore,
            None => Pointing::Nowhere,

            Some(origin) => Pointing::At {
                laid: Laid {
                    pipeline: None,
                    picture: match next.front {
                        Half::First => &self.first,
                        Half::Second => &self.second,
                    },
                    ready: next.ready.as_ref().map(AsFd::as_fd),
                    changed: &[],
                },
                origin: self
                    .turn
                    .area(
                        Rect {
                            origin,
                            size: self.largest,
                        },
                        self.whole,
                    )
                    .origin,
            },
        }
    }

    pub fn went_to(&mut self, next: &Next) {
        self.at = next.at;
        self.drawn = next.drawn;
        self.front = next.front;
    }
}

impl Next {
    pub fn awaited(self) -> Option<OwnedFd> {
        self.ready
    }

    pub const fn has_changed(&self) -> bool {
        self.has_changed
    }
}
