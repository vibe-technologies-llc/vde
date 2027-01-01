use std::os::fd::{AsFd, OwnedFd};

use vde_color::{Described, Display, Filter, Stored};
use vde_core::{DmaBuf, Point, Rect, Seen, Size, Turn};
use vde_render::{Canvas, Framed, Half, Image, Onto, Picture as Drawn, Renderer, Scene};

use crate::{
    error::{Error, Result},
    outside::kms::{Laid, Output, Picture, Pointing, Written},
};

#[derive(Clone)]
pub struct Pointed {
    pub number: u64,
    pub area: Rect,
    pub tip: Point,
    pub is_where_the_input_said: bool,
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
    tip: Option<Point>,
}

enum Halves {
    Exported([Picture; 2]),
    Written([Written; 2]),
}

pub struct Above {
    canvas: Canvas,
    halves: Halves,
    front: Half,
    turn: Turn,
    whole: Size,
    largest: Size,
    takes_a_tip: bool,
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
    fn kind(&self, takes_a_tip: bool) -> Kind {
        Kind {
            number: self.number,
            size: self.area.size,
            seen: self.seen,
            stored: self.stored,
            tip: takes_a_tip.then_some(self.tip),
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
        let takes_a_tip = output.pointer_takes_a_tip();

        let (canvas, halves) = if takes_a_tip {
            let picture = || output.picture_written_for_a_pointer(largest);

            (
                renderer.canvas_to_read(onto, display)?,
                Halves::Written([picture()?, picture()?]),
            )
        } else {
            let canvas = renderer.canvas_onto(onto, &output.modifiers_of_a_pointer(), display)?;
            let picture = |half| {
                let exported = canvas.exported(half)?;

                Ok::<_, Error>(output.picture_of_a_pointer(&DmaBuf {
                    format: DmaBuf::ARGB8888,
                    ..exported
                })?)
            };
            let halves = Halves::Exported([picture(Half::First)?, picture(Half::Second)?]);

            (canvas, halves)
        };

        Ok(Some(Self {
            canvas,
            halves,
            front: Half::default(),
            turn,
            whole: turn.size(output.size()),
            largest: turn.size(largest),
            takes_a_tip,
            drawn: None,
            at: None,
        }))
    }

    pub fn corrects_for(&mut self, display: &Display, filter: Filter) -> Result<()> {
        self.canvas.corrects_for(display, filter)?;
        self.drawn = None;
        Ok(())
    }

    pub const fn takes(&self, pointed: &Pointed) -> bool {
        let size = pointed.area.size;
        let has_room = size.width <= self.largest.width && size.height <= self.largest.height;

        has_room
            && (!self.takes_a_tip
                || pointed.is_where_the_input_said && lies_within(pointed.tip, self.largest))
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
            && self.drawn != Some(pointed.kind(self.takes_a_tip))
        {
            next.front = self.front.other();
            next.drawn = Some(pointed.kind(self.takes_a_tip));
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

        match &mut self.halves {
            Halves::Exported(_) => Ok(self.canvas.draw(&scene, onto)?),

            Halves::Written(written) => {
                self.canvas.draw_to_read(&scene)?;

                if let Some(pixels) = self.canvas.read()? {
                    written[index_of(onto)].write(pixels)?;
                }

                Ok(None)
            }
        }
    }

    pub fn pointing<'a>(&'a self, next: &'a Next) -> Pointing<'a> {
        match next.at {
            _ if !next.has_changed => Pointing::AsBefore,
            None => Pointing::Nowhere,

            Some(origin) => Pointing::At {
                laid: Laid {
                    pipeline: None,
                    picture: match &self.halves {
                        Halves::Exported(exported) => &exported[index_of(next.front)],
                        Halves::Written(written) => written[index_of(next.front)].picture(),
                    },
                    ready: next.ready.as_ref().map(AsFd::as_fd),
                    changed: &[],
                },
                origin: turned_place(self.turn, origin, self.largest, self.whole),
                tip: next
                    .drawn
                    .and_then(|drawn| drawn.tip)
                    .map_or_else(Point::default, |tip| {
                        turned_tip(self.turn, tip, self.largest)
                    }),
            },
        }
    }

    pub fn went_to(&mut self, next: &Next) {
        self.at = next.at;
        self.drawn = next.drawn;
        self.front = next.front;
    }
}

const fn index_of(half: Half) -> usize {
    match half {
        Half::First => 0,
        Half::Second => 1,
    }
}

const fn lies_within(tip: Point, room: Size) -> bool {
    tip.x >= 0 && tip.y >= 0 && tip.x < room.width && tip.y < room.height
}

const fn turned_place(turn: Turn, origin: Point, size: Size, whole: Size) -> Point {
    turn.area(Rect { origin, size }, whole).origin
}

const fn turned_tip(turn: Turn, tip: Point, largest: Size) -> Point {
    const ONE_PIXEL: Size = Size {
        width: 1,
        height: 1,
    };

    turned_place(turn, tip, ONE_PIXEL, largest)
}

impl Next {
    pub fn awaited(self) -> Option<OwnedFd> {
        self.ready
    }

    pub const fn has_changed(&self) -> bool {
        self.has_changed
    }
}

#[cfg(test)]
mod tests {
    use vde_color::{Display, Stored};
    use vde_core::{Point, Rect, Rgba, Scale, Seen, Size, Turn};
    use vde_render::{Framed, Onto, Quad, Renderer, Scene};

    use super::{Kind, lies_within, turned_place, turned_tip};
    use crate::arrow;

    const TURNS: [Turn; 4] = [
        Turn::Upright,
        Turn::Quarter,
        Turn::Half,
        Turn::ThreeQuarters,
    ];

    const ROOM: Size = Size {
        width: 64,
        height: 64,
    };

    const fn point(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    #[test]
    fn the_tip_turns_with_the_picture_in_the_plane() {
        let tip = point(2, 5);

        for (turn, turned) in [
            (Turn::Upright, point(2, 5)),
            (Turn::Quarter, point(5, 61)),
            (Turn::Half, point(61, 58)),
            (Turn::ThreeQuarters, point(58, 2)),
        ] {
            assert_eq!(turned_tip(turn, tip, ROOM), turned, "{turn:?}");
        }
    }

    #[test]
    fn the_place_and_the_tip_together_name_the_pixel_pointed_at_in_every_turn_and_scale() {
        let screen = Size {
            width: 1920,
            height: 1080,
        };
        let pointed_at = point(700, 300);

        for turn in TURNS {
            for factor in [1.0, 1.25, 1.5, 2.0, 3.0] {
                let scale = Scale::nearest(factor).unwrap();
                let tip = point(
                    scale.to_physical(arrow::TIP.x),
                    scale.to_physical(arrow::TIP.y),
                );
                let origin = point(pointed_at.x - tip.x, pointed_at.y - tip.y);
                let whole = turn.size(screen);

                let place = turned_place(turn, origin, ROOM, whole);
                let within = turned_tip(turn, tip, ROOM);

                assert_eq!(
                    point(place.x + within.x, place.y + within.y),
                    turned_tip(turn, pointed_at, whole),
                    "{turn:?} {factor}"
                );
            }
        }
    }

    #[test]
    fn a_tip_outside_the_room_of_the_plane_is_none_of_its_own() {
        for (tip, is_within) in [
            (point(0, 0), true),
            (point(63, 63), true),
            (point(-1, 0), false),
            (point(0, 64), false),
        ] {
            assert_eq!(lies_within(tip, ROOM), is_within, "{tip:?}");
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn the_pixel_at_the_tip_is_written_where_the_turned_tip_says() {
        const RED: [u8; 4] = [0, 0, 255, 255];

        let renderer = Renderer::open_to_draw().unwrap();
        let tip = point(2, 5);

        for turn in TURNS {
            let onto = Onto {
                turn,
                ..Onto::plain(ROOM)
            };
            let mut canvas = renderer.canvas_to_read(onto, &Display::SRGB).unwrap();
            let mut scene = Scene::default();

            scene.framed = Some(Framed::see_through(turn.size(ROOM)));
            scene.quad(Quad {
                area: Rect::new(tip.x, tip.y, 1, 1),
                colour: Rgba::opaque(255, 0, 0),
                corner: 0,
            });
            canvas.draw_to_read(&scene).unwrap();

            let pixels = canvas.read().unwrap().unwrap();
            let written: Vec<usize> = pixels
                .chunks(4)
                .enumerate()
                .filter_map(|(at, pixel)| (pixel == RED).then_some(at))
                .collect();
            let turned = turned_tip(turn, tip, turn.size(ROOM));

            assert_eq!(
                written,
                [(turned.y * ROOM.width + turned.x) as usize],
                "{turn:?}"
            );
        }
    }

    #[test]
    fn a_change_of_the_tip_alone_is_another_picture_where_the_plane_is_told_of_it() {
        let drawn = |tip| Kind {
            number: 7,
            size: ROOM,
            seen: Seen::WHOLE,
            stored: Stored::default(),
            tip,
        };

        assert_ne!(drawn(Some(point(1, 1))), drawn(Some(point(2, 1))));
        assert_eq!(drawn(None), drawn(None));
    }
}
