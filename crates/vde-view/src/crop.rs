use std::{path::PathBuf, rc::Rc};

use vde_core::{
    Rect, Size,
    frame::{Sides, Spot, largest_in_shape, moved, sized, sized_in_shape, spot_of},
};
use vde_picture::{Coding, Grid};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Menus, Pen, Room, Stroke, Text, Tone, Wide, draw_a_frame_over,
    widgets::{self, Entry, Icon},
};
use vde_words::common;

use crate::{seen_as::plain_button, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Free,
    OfThePicture,
    Square,
    FourToThree,
    ThreeToTwo,
    SixteenToNine,
    FiveToFour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeps {
    Both,
    TheNewOne,
}

#[derive(Clone, Debug)]
pub enum Told {
    Begins,
    Stroke(Stroke),
    Shape(Shape),
    TurnsTheShape,
    Moves(i32, i32),
    Grows(i32, i32),
    KeepsTheStored(bool),
    Saves(Keeps),
    GivesUp,
}

#[derive(Clone, Copy, Debug)]
struct Taken {
    by: Spot,
    at: (f32, f32),
    from: Rect,
}

#[derive(Debug)]
pub struct Crop {
    pub path: PathBuf,
    pub frame: Rect,
    pub is_being_saved: bool,
    whole: Size,
    grid: Option<Grid>,
    keeps_the_stored: bool,
    shape: Shape,
    is_turned: bool,
    taken: Option<Taken>,
    over: Spot,
}

impl Shape {
    const ALL: [Self; 7] = [
        Self::Free,
        Self::OfThePicture,
        Self::Square,
        Self::FourToThree,
        Self::ThreeToTwo,
        Self::SixteenToNine,
        Self::FiveToFour,
    ];

    fn told(self) -> String {
        match self {
            Self::Free => words::any_shape().to_owned(),
            Self::OfThePicture => words::shape_of_the_picture().to_owned(),
            Self::Square => words::square().to_owned(),
            Self::FourToThree => words::shape_of("4", "3"),
            Self::ThreeToTwo => words::shape_of("3", "2"),
            Self::SixteenToNine => words::shape_of("16", "9"),
            Self::FiveToFour => words::shape_of("5", "4"),
        }
    }

    fn sides(self, whole: Size) -> Option<(i32, i32)> {
        match self {
            Self::Free => None,
            Self::OfThePicture => Some((whole.width, whole.height)),
            Self::Square => Some((1, 1)),
            Self::FourToThree => Some((4, 3)),
            Self::ThreeToTwo => Some((3, 2)),
            Self::SixteenToNine => Some((16, 9)),
            Self::FiveToFour => Some((5, 4)),
        }
    }
}

impl Crop {
    pub fn of(path: PathBuf, whole: Size, grid: Option<Grid>) -> Self {
        const AWAY_FROM_THE_EDGE: i32 = 10;

        let (across, down) = (
            whole.width / AWAY_FROM_THE_EDGE,
            whole.height / AWAY_FROM_THE_EDGE,
        );

        let mut crop = Self {
            path,
            frame: Rect::new(
                across,
                down,
                whole.width - 2 * across,
                whole.height - 2 * down,
            ),
            is_being_saved: false,
            whole,
            grid,
            keeps_the_stored: true,
            shape: Shape::Free,
            is_turned: whole.height > whole.width,
            taken: None,
            over: Spot::Outside,
        };

        crop.frame = crop.on_the_lines(crop.frame);
        crop
    }

    pub const fn coding(&self) -> Coding {
        if self.keeps_the_stored {
            Coding::AsStored
        } else {
            Coding::Anew
        }
    }

    pub fn keeps_the_stored(&mut self, keeps: bool) {
        self.keeps_the_stored = keeps;
        self.frame = self.on_the_lines(self.frame);
    }

    fn lines(&self) -> Option<Grid> {
        self.grid.filter(|_| self.keeps_the_stored)
    }

    fn on_the_lines(&self, frame: Rect) -> Rect {
        match self.lines() {
            Some(grid) if self.shape == Shape::Free => grid.grown(frame, self.whole),
            Some(grid) => grid.shifted(frame, self.whole),
            None => frame,
        }
    }

    fn ratio(&self) -> Option<f64> {
        let (long, short) = self.shape.sides(self.whole)?;

        let ratio = f64::from(long) / f64::from(short);
        let is_turned = self.is_turned && self.shape != Shape::OfThePicture;

        Some(if is_turned { ratio.recip() } else { ratio })
    }

    pub fn shape(&mut self, shape: Shape) {
        self.shape = shape;
        self.fit_the_shape();
    }

    pub fn turn_the_shape(&mut self) {
        self.is_turned = !self.is_turned;
        self.fit_the_shape();
    }

    fn fit_the_shape(&mut self) {
        if let Some(ratio) = self.ratio() {
            self.frame = self.on_the_lines(largest_in_shape(self.frame, self.whole, ratio));
        }
    }

    pub fn moves(&mut self, by: (i32, i32)) {
        let by = self
            .lines()
            .map_or(by, |grid| no_less_than(by, grid.steps()));

        self.frame = self.moved_to(self.frame, by);
    }

    fn moved_to(&self, from: Rect, by: (i32, i32)) -> Rect {
        let moved = moved(from, by, self.whole);

        self.lines()
            .map_or(moved, |grid| grid.nearest(moved, self.whole))
    }

    pub fn grows(&mut self, by: (i32, i32)) {
        const LAST_CORNER: Sides = Sides {
            left: false,
            top: false,
            right: true,
            bottom: true,
        };

        let Size { width, height } = self.frame.size;
        let by = self
            .lines()
            .map_or(by, |grid| no_less_than(by, grid.steps_of_the_far_edges()));

        let by = (by.0.max(1 - width), by.1.max(1 - height));

        self.frame = self.drawn_to(self.frame, LAST_CORNER, by);
    }

    fn drawn_to(&self, from: Rect, sides: Sides, by: (i32, i32)) -> Rect {
        self.on_the_lines(match self.ratio() {
            Some(ratio) => sized_in_shape(from, sides, by, self.whole, ratio),
            None => sized(from, sides, by, self.whole),
        })
    }

    pub fn stroked(&mut self, stroke: Stroke, scale: f32) {
        const REACH: f32 = 14.0;

        let pixel = |across: f32, down: f32| {
            (
                across * self.whole.width as f32,
                down * self.whole.height as f32,
            )
        };
        let spot = |at| spot_of(self.frame, at, REACH / scale);

        match stroke {
            Stroke::Over { across, down } => self.over = spot(pixel(across, down)),

            Stroke::Begins { across, down } => {
                let at = pixel(across, down);
                let by = spot(at);

                self.over = by;
                self.taken = Some(Taken {
                    by,
                    at,
                    from: self.frame,
                });
            }

            Stroke::Goes { across, down } => {
                let Some(Taken { by, at, from }) = self.taken else {
                    return;
                };
                let (x, y) = pixel(across, down);

                let away = ((x - at.0).round() as i32, (y - at.1).round() as i32);

                self.frame = match by {
                    Spot::Edge(sides) => self.drawn_to(from, sides, away),
                    Spot::Inside => self.moved_to(from, away),
                    Spot::Outside => from,
                };
            }

            Stroke::Ends => self.taken = None,
        }
    }

    pub const fn pointer(&self) -> &'static str {
        match self.over {
            Spot::Edge(sides) => sides.shape(),
            Spot::Inside if self.taken.is_some() => "grabbing",
            Spot::Inside => "grab",
            Spot::Outside => "default",
        }
    }

    pub fn drawing(&self) -> Pen {
        let (frame, whole) = (self.frame, self.whole);

        Rc::new(move |picture, on| {
            draw_a_frame_over(picture, frame, whole, on);
        })
    }

    pub fn bar<M: Clone + 'static>(
        &self,
        wide: f32,
        tall: f32,
        means: impl Fn(Told) -> M + Copy + 'static,
    ) -> Element<M> {
        const WIDE_ENOUGH_FOR_THE_SIZE: f32 = 620.0;
        const WIDE_ENOUGH_FOR_CANCEL: f32 = 520.0;
        const BETWEEN: u16 = 6;
        const INSIDE: Room = Room {
            before: 8.0,
            after: 14.0,
            above: 0.0,
            below: 0.0,
        };

        let Size { width, height } = self.frame.size;
        let can_be_turned = !matches!(
            self.shape,
            Shape::Free | Shape::OfThePicture | Shape::Square
        );
        let shapes = self.shapes(means);
        let mut row = vec![told_over(
            words::shape_label(),
            self.shape.told(),
            Some(Rc::new(move || shapes.clone())),
        )];

        if wide >= WIDE_ENOUGH_FOR_THE_SIZE {
            row.push(told_over(
                words::fact_size(),
                words::size_of(height.to_string(), width.to_string()),
                None,
            ));
        }

        if can_be_turned {
            row.push(
                plain_button(
                    Some(Icon::Exchange),
                    if wide >= WIDE_ENOUGH_FOR_THE_SIZE {
                        words::swap().to_owned()
                    } else {
                        String::new()
                    },
                    means(Told::TurnsTheShape),
                )
                .told(words::turn_the_shape()),
            );
        }

        row.push(Element::Spread);

        if self.is_being_saved {
            row.push(Element::toned(words::being_saved(), Tone::Faint));
        } else {
            row.extend([
                if wide >= WIDE_ENOUGH_FOR_CANCEL {
                    plain_button(None, common::cancel().to_owned(), means(Told::GivesUp))
                } else {
                    Element::icon(Icon::Close, Some(means(Told::GivesUp))).told(common::cancel())
                },
                Element::button(words::replace(), means(Told::Saves(Keeps::TheNewOne))),
                Element::main_button(words::save_a_copy(), means(Told::Saves(Keeps::Both))),
            ]);
        }

        Element::Area(Box::new(Area {
            ground: Ground::Foot,
            least: tall,
            ..Area::of(
                "crop",
                Element::with_room(INSIDE, Element::apart(BETWEEN, row)),
            )
        }))
    }

    fn shapes<M>(&self, means: impl Fn(Told) -> M) -> Vec<Vec<Entry<M>>> {
        let entry = |shape: Shape| Entry {
            means: means(Told::Shape(shape)),
            icon: if shape == self.shape {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: shape.told(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };
        let mut shapes: Vec<Vec<Entry<M>>> = vec![Shape::ALL.map(entry).into()];

        if self.grid.is_some() {
            shapes.push(vec![Entry {
                means: means(Told::KeepsTheStored(!self.keeps_the_stored)),
                icon: if self.keeps_the_stored {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: words::crop_without_loss().to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            }]);
        }

        shapes
    }
}

fn told_over<M: Clone + 'static>(name: &str, value: String, menu: Option<Menus<M>>) -> Element<M> {
    const AROUND: f32 = 10.0;
    const TALL: f32 = 40.0;
    const CARET: f32 = 9.0;

    let caret = Element::Drawn(Drawn {
        wide: Some(CARET),
        tall: CARET,
        draw: Rc::new(|rect, on| {
            let (faint, bar) = (on.wear.faint, on.wear.bar);

            on.icon_within(rect, CARET, Icon::Down, faint, bar);
        }),
    });
    let value: Vec<Element<M>> = std::iter::once(Element::text(value))
        .chain(menu.is_some().then_some(caret))
        .collect();
    let name_above = Element::Text(Text {
        text: name.to_owned(),
        size: widgets::Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });

    Element::Area(Box::new(Area {
        wide: Wide::Snug,
        least: TALL,
        around: (AROUND, 0.0),
        menu,
        ..Area::of(
            format!("crop {name}"),
            Element::stacked(vec![name_above, Element::apart(6, value)]),
        )
    }))
}

fn no_less_than((across, down): (i32, i32), (least_across, least_down): (i32, i32)) -> (i32, i32) {
    let stepped = |by: i32, least: i32| by.signum() * by.abs().max(least);

    (stepped(across, least_across), stepped(down, least_down))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vde_core::{Rect, Size};
    use vde_picture::{Coding, Grid};
    use vde_toolkit::Stroke;

    use super::{Crop, Shape};
    use crate::scratch::Scratch;

    fn crop() -> Crop {
        Crop::of(
            PathBuf::from("a.jpg"),
            Size {
                width: 1000,
                height: 500,
            },
            None,
        )
    }

    fn grid_of_a_jpeg() -> Grid {
        let scratch = Scratch::new("crop-grid");
        let path = scratch.picture("a.jpg", (64, 64));

        let pixels = vde_picture::read(&path, 0).unwrap();
        let jpeg = vde_picture::Format::Jpeg.encoded(&pixels).unwrap();

        std::fs::write(&path, jpeg).unwrap();
        vde_picture::look(&path, 0).unwrap().grid.unwrap()
    }

    fn drawn(crop: &mut Crop, from: (f32, f32), to: (f32, f32)) {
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
            crop.stroked(stroke, 1.0);
        }
    }

    #[test]
    fn a_frame_is_drawn_by_its_corner_and_moved_by_its_middle() {
        let mut crop = crop();

        assert_eq!(crop.frame, Rect::new(100, 50, 800, 400));

        drawn(&mut crop, (0.1, 0.1), (0.3, 0.4));

        assert_eq!(crop.frame, Rect::new(300, 200, 600, 250));

        drawn(&mut crop, (0.5, 0.6), (0.0, 0.6));

        assert_eq!(crop.frame, Rect::new(0, 200, 600, 250));

        drawn(&mut crop, (0.9, 0.05), (0.2, 0.9));

        assert_eq!(crop.frame, Rect::new(0, 200, 600, 250));
    }

    #[test]
    fn the_frame_of_a_jpeg_keeps_to_its_blocks_until_it_is_told_not_to() {
        let mut crop = Crop::of(
            PathBuf::from("a.jpg"),
            Size {
                width: 1000,
                height: 500,
            },
            Some(grid_of_a_jpeg()),
        );

        assert_eq!(crop.frame, Rect::new(96, 48, 804, 402));
        assert_eq!(crop.coding(), Coding::AsStored);

        drawn(&mut crop, (0.096, 0.096), (0.3, 0.4));

        assert_eq!(crop.frame, Rect::new(296, 200, 604, 250));

        crop.moves((1, 0));

        assert_eq!(crop.frame, Rect::new(304, 200, 604, 250));

        crop.moves((-1, -20));

        assert_eq!(crop.frame, Rect::new(296, 184, 604, 250));

        crop.grows((-1, 1));

        assert_eq!(crop.frame, Rect::new(296, 184, 603, 251));

        crop.shape(Shape::Square);

        assert_eq!(crop.frame.size.width, crop.frame.size.height);
        assert_eq!((crop.frame.origin.x % 8, crop.frame.origin.y % 8), (0, 0));

        crop.shape(Shape::Free);
        crop.grows((-200, -200));
        crop.keeps_the_stored(false);
        crop.moves((1, 1));

        assert_eq!(crop.coding(), Coding::Anew);
        assert_eq!((crop.frame.origin.x % 8, crop.frame.origin.y % 8), (1, 1));

        crop.keeps_the_stored(true);

        assert_eq!((crop.frame.origin.x % 8, crop.frame.origin.y % 8), (0, 0));
    }

    #[test]
    fn a_shape_is_kept_while_the_frame_is_drawn_and_can_stand_upright() {
        let mut crop = crop();

        crop.shape(Shape::FourToThree);

        assert_eq!(crop.frame.size.width * 3, crop.frame.size.height * 4 + 1);

        crop.turn_the_shape();

        assert_eq!(
            crop.frame.size,
            Size {
                width: 375,
                height: 500
            }
        );

        crop.grows((-75, -100));

        assert_eq!(
            crop.frame.size,
            Size {
                width: 300,
                height: 400
            }
        );

        crop.shape(Shape::OfThePicture);

        assert_eq!(crop.frame, Rect::new(0, 0, 1000, 500));

        crop.shape(Shape::Free);
        crop.grows((-5000, -20));

        assert_eq!(
            crop.frame.size,
            Size {
                width: 1,
                height: 480
            }
        );
    }
}
