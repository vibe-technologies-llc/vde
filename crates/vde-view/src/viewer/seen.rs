use std::{path::Path, rc::Rc, sync::Arc};

use vde_core::{Picture, Rect as Part, Size};
use vde_toolkit::{
    Afloat, Area, Button, Canvas, Carried, Closer, Drawn, Element, Gives, Hand, LiesIn, Piece, Way,
    Wide,
    in_a_card::PLAINLY,
    widgets::{Icon, Measure, Rect},
};

use super::{Message, Viewer};
use crate::{
    crop,
    loading::{Held, Shown},
    seen_as::plain_button,
    squares, words,
};

const AROUND_A_CROP: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arrow {
    Before,
    After,
}

impl Arrow {
    pub const WIDE: f32 = 34.0;
    const TALL: f32 = 44.0;
    pub const FROM_THE_EDGE: f32 = 12.0;

    fn drawn(self) -> Element<Message> {
        const SIGN: f32 = 18.0;
        const ROUND: f32 = 9.0;
        const COVERS: f32 = 0.82;

        let (icon, told, by) = match self {
            Self::Before => (Icon::Left, words::previous(), -1),
            Self::After => (Icon::Right, words::next(), 1),
        };
        let ground = Element::Drawn(Drawn {
            wide: Some(Self::WIDE),
            tall: Self::TALL,
            draw: Rc::new(move |rect, on| {
                let (behind, ink) = (on.wear.ground, on.wear.text);

                on.faded(rect, behind, COVERS, on.of(ROUND));
                on.icon_within(rect, SIGN, icon, ink, behind);
            }),
        });

        Element::Area(Box::new(Area {
            wide: Wide::Fixed(Self::WIDE),
            least: Self::TALL,
            means: Some(Message::Step(by)),
            told: Some(told.to_owned()),
            ..Area::of(PLAINLY, ground)
        }))
    }

    fn afloat(self) -> Afloat<Message> {
        Afloat {
            place: Rc::new(move |over: Rect, size: (f32, f32), measure: &Measure| {
                let away = measure.of(Self::FROM_THE_EDGE);

                (
                    match self {
                        Self::Before => over.x + away,
                        Self::After => over.right() - away - size.0,
                    },
                    over.y + (over.height - size.1) / 2.0,
                )
            }),
            inner: self.drawn(),
        }
    }
}

impl Viewer {
    pub(super) fn whole_view(&self) -> Element<Message> {
        let Some(path) = self.shown() else {
            return Element::stacked(vec![empty(&self.name_of_the_folder())]);
        };

        let seen = if self.is_in_the_folder {
            self.folder_by_day()
        } else {
            self.picture(path)
        };
        let foot = match &self.crop {
            Some(crop) => Some(crop.bar(self.wide, super::foot::FOOT, Message::Crop)),
            None => self.foot(),
        };

        Element::stacked(
            std::iter::once(seen.takes(Message::Dropped).under(self.afloat()))
                .chain(foot)
                .collect(),
        )
    }

    fn afloat(&self) -> Vec<Afloat<Message>> {
        let arrow = self
            .near
            .filter(|_| self.crop.is_none() && !self.is_in_the_folder)
            .filter(|arrow| match arrow {
                Arrow::Before => self.at > 0,
                Arrow::After => self.at + 1 < self.all.len(),
            })
            .map(Arrow::afloat);

        let line = (!self.fills_the_screen && !self.shows_the_pane()).then(line_below_the_title);

        line.into_iter()
            .chain(arrow)
            .chain(self.bar_of_the_slides())
            .chain(self.noted())
            .collect()
    }

    fn shows_the_pane(&self) -> bool {
        self.shows_the_details
            && !self.fills_the_screen
            && !self.is_in_the_folder
            && self.crop.is_none()
            && !self.is_broken()
    }

    fn noted(&self) -> Option<Afloat<Message>> {
        const FROM_THE_FOOT: f32 = 16.0;

        let (_, told) = self.note.as_ref()?;
        let takes_back = plain_button(
            Some(Icon::Undo),
            vde_words::common::undo().to_owned(),
            Message::Undo,
        );

        Some(Afloat {
            place: Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
                (
                    over.x + (over.width - size.0) / 2.0,
                    over.bottom() - measure.of(FROM_THE_FOOT) - size.1,
                )
            }),
            inner: Element::Bar(vec![
                Element::blank(6.0, 1.0),
                Element::text(*told),
                Element::blank(8.0, 1.0),
                takes_back,
            ]),
        })
    }

    fn picture(&self, path: &Path) -> Element<Message> {
        let canvas = match self.loader.held(path) {
            Some(Held::Shown(shown)) => Some(self.piece_of(path, &shown)),
            Some(Held::Broken) => return broken(),
            None => self.seen_from_far(path),
        };
        let canvas = match canvas {
            Some(canvas) => {
                let canvas = Element::Canvas(canvas);

                self.last.replace(Some(canvas.clone()));
                canvas
            }

            None => self.last.borrow().clone().unwrap_or_else(nothing_yet),
        };

        if self.crop.is_some() {
            return Element::around(AROUND_A_CROP, AROUND_A_CROP, canvas);
        }

        if self.shows_the_pane() {
            Element::Several(
                Way::Joined,
                vec![canvas, self.details.pane(self.wide, path)],
            )
        } else {
            canvas
        }
    }

    fn lies_in(&self, path: &Path) -> Option<Rc<LiesIn<Message>>> {
        (self.crop.is_none() && self.slides.is_none() && !self.fills_the_screen).then(|| {
            Rc::new(LiesIn {
                key: Self::flies_as(path),
                leaves: Message::Leaves,
                seen: self.folder_by_day(),
            })
        })
    }

    fn seen_from_far(&self, path: &Path) -> Option<Canvas<Message>> {
        let (size, picture) = self.seen_small(path)?;

        Some(Canvas {
            key: self.canvas(),
            size,
            tall: 0.0,
            pieces: Rc::from([whole_piece(size, Arc::from([picture]))]),
            closer: None,
            under: None,
            over: None,
            hand: Hand::Looks(Rc::new(Message::Step)),
            gives: None,
            lies_in: self.lies_in(path),
        })
    }

    fn piece_of(&self, path: &Path, shown: &Shown) -> Canvas<Message> {
        let frame = self.frame_of(path);
        let closer = self
            .closer
            .as_ref()
            .filter(|(closer, _)| closer == path && frame.is_none())
            .map(|(_, pieces)| Closer {
                than: shown.scale(),
                pieces: Rc::clone(pieces),
            });

        let crop = self.crop.as_ref().filter(|crop| crop.path == path);
        let carried = Carried {
            paths: vec![path.to_path_buf()],
            seen: self.thumbs.of(path),
        };

        Canvas {
            key: if crop.is_some() {
                format!("crop {}", self.number)
            } else {
                self.canvas()
            },
            size: shown.size,
            tall: 0.0,
            pieces: Rc::from([frame.map_or_else(
                || shown.piece(),
                |frame| Piece {
                    halvings: Arc::clone(frame),
                    ..shown.piece()
                },
            )]),
            closer,
            under: shown.is_see_through.then(squares::behind_a_picture),
            over: crop.map(crop::Crop::drawing),
            hand: if crop.is_some() {
                Hand::Draws(Rc::new(|stroke| Message::Crop(crop::Told::Stroke(stroke))))
            } else {
                Hand::Looks(Rc::new(Message::Step))
            },
            gives: crop
                .is_none()
                .then(|| Rc::new(move || carried.clone()) as Gives),
            lies_in: self.lies_in(path),
        }
    }
}

fn whole_piece(size: Size, halvings: Arc<[Picture]>) -> Piece {
    Piece {
        at: Part {
            origin: vde_core::Point::default(),
            size,
        },
        halvings,
    }
}

fn nothing_yet() -> Element<Message> {
    Element::Filling(Rc::new(|_, _| {}))
}

fn hollow(
    icon: Icon,
    told: String,
    about: &str,
    button: Option<Element<Message>>,
) -> Element<Message> {
    const WIDE: f32 = 420.0;
    const ABOVE_THE_MIDDLE: f32 = 28.0;

    let words = Element::Hollow(icon, told, about.to_owned());
    let all = std::iter::once(words)
        .chain(button.map(|button| Element::row(vec![Element::Spread, button, Element::Spread])))
        .collect();

    nothing_yet().under(vec![Afloat {
        place: Rc::new(|over: Rect, size: (f32, f32), measure: &Measure| {
            (
                over.x + (over.width - size.0) / 2.0,
                over.y + (over.height - size.1) / 2.0 - measure.of(ABOVE_THE_MIDDLE),
            )
        }),
        inner: Element::Area(Box::new(Area {
            wide: Wide::Fixed(WIDE),
            ..Area::of(PLAINLY, Element::stacked(all))
        })),
    }])
}

fn broken() -> Element<Message> {
    hollow(
        Icon::Warning,
        words::cannot_be_opened().to_owned(),
        words::damaged_or_unknown(),
        None,
    )
}

fn empty(folder: &str) -> Element<Message> {
    let opens = Element::Button(Button {
        text: words::choose_a_picture().to_owned(),
        icon: Some(Icon::FolderOpen),
        is_main: false,
        means: Some(Message::Choose),
    });

    hollow(
        Icon::Image,
        words::no_pictures_in(folder),
        words::drop_or_open(),
        Some(opens),
    )
    .takes(Message::Dropped)
    .under(vec![line_below_the_title()])
}

fn line_below_the_title() -> Afloat<Message> {
    Afloat {
        place: Rc::new(|over: Rect, _: (f32, f32), _: &Measure| (over.x, over.y)),
        inner: Element::Area(Box::new(Area::of(PLAINLY, Element::Edge))),
    }
}
