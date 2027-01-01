use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{Pixels, Rect, Size};
use vde_toolkit::{
    config::{Backing, Filling, Pictures, Stroked},
    render::Fonts,
    widgets::TextField,
};

use crate::{
    board::{Board, tiled},
    marks::{At, Brush, Tool, between},
    straight::along_one_way,
    things::{Area, Grip, Thing, What},
};

const REACH: f32 = 7.0;

#[derive(Clone)]
pub struct Opened {
    pub size: Size,
    pub measured: Size,
    pub tiles: Vec<Arc<Pixels>>,
    pub fonts: Arc<Mutex<Fonts>>,
}

#[derive(Debug)]
pub struct Writing {
    pub field: TextField,
    pub composing: String,
    pub turn: u32,
    pub area: Area,
    at: At,
    brush: Brush,
    line: f32,
    before: Option<Arc<Thing>>,
}

#[derive(Clone, Debug)]
enum Hand {
    Draws {
        points: Vec<At>,
        freely: usize,
    },
    Carries {
        thing: Arc<Thing>,
        grip: Option<Grip>,
        from: At,
        to: At,
        is_lifted: bool,
    },
    Words {
        from: At,
        stood: At,
        has_moved: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub around: Option<Area>,
    pub grips: Vec<At>,
    pub selected: Vec<Area>,
    pub caret: Option<Area>,
}

pub struct Drawing {
    pub board: Option<Board>,
    pub brush: Brush,
    pub writing: Option<Writing>,
    chosen: Option<usize>,
    fonts: Option<Arc<Mutex<Fonts>>>,
    hand: Option<Hand>,
    reached: Option<At>,
    is_held_straight: bool,
    clicked: Option<(Instant, At)>,
    awaits_paint: bool,
    turns: u32,
}

impl Opened {
    pub fn of(pixels: &Pixels) -> Self {
        let mut fonts = Fonts::default();
        let brush = Brush {
            tool: Tool::Text,
            colour: Pictures::RED,
            thickness: Stroked::Medium,
            filling: Filling::Outline,
            is_rounded: false,
            is_dashed: false,
            letters: Pictures::TEXT_SIZE,
            is_bold: true,
            backing: Backing::None,
            unit: 1.0,
        };

        brush.written(&mut fonts, At::default(), "Aa0123456789");

        Self {
            size: pixels.size,
            measured: pixels.size,
            tiles: tiled(pixels),
            fonts: Arc::new(Mutex::new(fonts)),
        }
    }
}

impl Writing {
    fn told(&self) -> String {
        let before = self.field.before_the_cursor();
        let after = &self.field.text[before.len()..];

        format!("{before}{}{after}", self.composing)
    }

    fn is_as_it_was(&self) -> bool {
        self.before.as_ref().is_some_and(|before| {
            before.brush == self.brush
                && matches!(&before.what, What::Words { at, text }
                    if *at == self.at && *text == self.field.text)
        })
    }

    fn place_of(&self, until: usize, fonts: &mut Fonts) -> At {
        let told = self.told();
        let before = &told[..until.min(told.len())];
        let line = before.rsplit('\n').next().unwrap_or_default();
        let row = before.matches('\n').count() as f32;

        At::new(
            self.at.x + self.brush.wide(fonts, line),
            self.at.y + (row - 0.5) * self.line,
        )
    }

    fn cursor_at(&self, at: At, fonts: &mut Fonts) -> usize {
        let row = ((at.y - self.at.y) / self.line + 0.5).max(0.0) as usize;
        let lines: Vec<&str> = self.field.text.split('\n').collect();

        let row = row.min(lines.len() - 1);
        let start: usize = lines[..row].iter().map(|line| line.len() + 1).sum();
        let line = lines[row];
        let along = at.x - self.at.x;

        let nearest = line
            .char_indices()
            .map(|(place, _)| place)
            .chain([line.len()])
            .min_by(|one, other| {
                let away = |place: usize, fonts: &mut Fonts| {
                    (self.brush.wide(fonts, &line[..place]) - along).abs()
                };

                away(*one, fonts).total_cmp(&away(*other, fonts))
            });

        start + nearest.unwrap_or_default()
    }
}

impl Drawing {
    pub fn by(pictures: &Pictures, tool: Tool) -> Self {
        Self {
            board: None,
            brush: Brush {
                tool,
                colour: pictures.colour,
                thickness: pictures.stroke,
                filling: pictures.filling,
                is_rounded: pictures.is_rounded,
                is_dashed: pictures.is_dashed,
                letters: pictures.text_size,
                is_bold: pictures.is_bold,
                backing: pictures.backing,
                unit: 1.0,
            },
            writing: None,
            chosen: None,
            fonts: None,
            hand: None,
            reached: None,
            is_held_straight: false,
            clicked: None,
            awaits_paint: false,
            turns: 0,
        }
    }

    pub fn take(&mut self, opened: &Opened) {
        const LONG: f32 = 1920.0;
        const SHORT: f32 = 1080.0;

        let Size { width, height } = opened.measured;

        let by_length = width.max(height) as f32 / LONG;
        let by_breadth = width.min(height) as f32 / SHORT;

        self.brush.unit = by_length.min(by_breadth).clamp(1.0, 4.0);
        self.board = Some(Board::new(opened.size, opened.tiles.clone()));
        self.fonts = Some(Arc::clone(&opened.fonts));
    }

    pub fn has_text(&self) -> bool {
        self.writing
            .as_ref()
            .is_some_and(|writing| !writing.field.text.is_empty())
    }

    pub const fn is_under_way(&self) -> bool {
        self.writing.is_some() || self.hand.is_some() || self.chosen.is_some()
    }

    pub const fn has_chosen(&self) -> bool {
        self.chosen.is_some()
    }

    pub fn choose_nothing(&mut self) {
        self.chosen = None;
    }

    pub fn brush_for_options(&self) -> Brush {
        match (&self.writing, self.chosen_thing()) {
            (Some(writing), _) => Brush {
                tool: Tool::Text,
                ..writing.brush
            },
            (None, Some(thing)) => thing.brush,
            (None, None) => self.brush,
        }
    }

    fn reach(&self) -> f32 {
        REACH * self.brush.unit
    }

    fn chosen_thing(&self) -> Option<&Arc<Thing>> {
        self.board.as_ref()?.thing(self.chosen?)
    }

    fn grip_at(&self, at: At) -> Option<Grip> {
        self.chosen_thing()?
            .grips()
            .into_iter()
            .find(|(_, grip)| grip.distance(at) <= self.reach() * 1.5)
            .map(|(grip, _)| grip)
    }

    fn thing_to_take_at(&self, at: At) -> Option<usize> {
        let board = self.board.as_ref()?;
        let there = board.thing_at(at, self.reach())?;

        let is_words = board.thing(there).is_some_and(|thing| thing.is_words());

        let is_taken = match self.brush.tool {
            Tool::Select => true,
            Tool::Text => is_words,
            Tool::Crop => false,
            _ => self.chosen == Some(there),
        };

        is_taken.then_some(there)
    }

    pub fn pointer(&self, at: At) -> Option<&'static str> {
        if let Some(writing) = &self.writing {
            return if writing.area.holds(at, 0.0) {
                Some("text")
            } else if writing.area.holds(at, self.reach() * 2.0) {
                Some("move")
            } else {
                None
            };
        }

        if let Some(grip) = self.grip_at(at) {
            return Some(match grip {
                Grip::End(_) => "crosshair",
                Grip::Sides(sides) => sides.shape(),
            });
        }

        self.thing_to_take_at(at).map(|_| "move")
    }

    pub fn begin(&mut self, at: At) -> bool {
        const AGAIN_WITHIN: Duration = Duration::from_millis(400);

        self.reached = None;

        let now = Instant::now();
        let is_again = self
            .clicked
            .replace((now, at))
            .is_some_and(|(when, before)| {
                now.duration_since(when) < AGAIN_WITHIN && before.distance(at) < self.reach()
            });

        if let Some(writing) = &self.writing {
            if writing.area.holds(at, self.reach() * 2.0) {
                self.hand = Some(Hand::Words {
                    from: at,
                    stood: writing.at,
                    has_moved: false,
                });
            } else {
                self.settle();
            }

            return true;
        }

        if let Some(grip) = self.grip_at(at) {
            self.carry(at, Some(grip));
            return true;
        }

        if let Some(there) = self.thing_to_take_at(at) {
            self.chosen = Some(there);

            if is_again && self.chosen_thing().is_some_and(|thing| thing.is_words()) {
                self.write_again();
            } else {
                self.carry(at, None);
            }

            return true;
        }

        self.chosen = None;

        match self.brush.tool {
            Tool::Select => return false,
            Tool::Text => self.write_at(at),

            _ => {
                self.hand = Some(Hand::Draws {
                    points: vec![at],
                    freely: 1,
                });
                self.paint();
            }
        }

        true
    }

    fn carry(&mut self, at: At, grip: Option<Grip>) {
        self.hand = self.chosen_thing().map(|thing| Hand::Carries {
            thing: Arc::clone(thing),
            grip,
            from: at,
            to: at,
            is_lifted: false,
        });
    }

    pub fn go(&mut self, at: At, asks_to_be_painted: impl FnOnce() -> bool) {
        const STEADY: f32 = 3.0;

        let is_steady = |from: At| from.distance(at) < STEADY * self.brush.unit;
        let tool = self.brush.tool;
        let whole = self.board.as_ref().map(Board::size).unwrap_or_default();

        self.reached = Some(at);

        match &mut self.hand {
            None => return,

            Some(Hand::Draws { points, freely }) => {
                match tool {
                    Tool::Pen | Tool::Highlighter if self.is_held_straight => {
                        points.truncate(*freely);
                    }

                    Tool::Pen | Tool::Highlighter => {
                        if points.last().is_some_and(|last| last.distance(at) < 1.0) {
                            return;
                        }

                        *freely = points.len() + 1;
                    }

                    Tool::Number => points.clear(),
                    _ => points.truncate(1),
                }

                let at = points
                    .last()
                    .filter(|_| self.is_held_straight)
                    .map_or(at, |from| tool.held_straight(*from, at, whole));

                points.push(at);
            }

            Some(Hand::Carries {
                from,
                to,
                is_lifted,
                ..
            }) => {
                if !*is_lifted && is_steady(*from) {
                    return;
                }

                *to = at;
            }

            Some(Hand::Words {
                from,
                stood,
                has_moved,
            }) => {
                if !*has_moved && is_steady(*from) {
                    return;
                }

                *has_moved = true;

                if let Some(writing) = &mut self.writing {
                    writing.at = stood.moved(at.x - from.x, at.y - from.y);
                }
            }
        }

        if !self.awaits_paint {
            self.awaits_paint = asks_to_be_painted();
        }
    }

    pub const fn is_held_straight(&self) -> bool {
        self.is_held_straight
    }

    pub fn hold(
        &mut self,
        is_held_straight: bool,
        asks_to_be_painted: impl FnOnce() -> bool,
    ) -> bool {
        if self.is_held_straight == is_held_straight {
            return false;
        }

        self.is_held_straight = is_held_straight;

        if let Some(at) = self.reached.filter(|_| self.hand.is_some()) {
            self.go(at, asks_to_be_painted);
        }

        true
    }

    pub fn paint(&mut self) {
        self.awaits_paint = false;

        let (Some(board), Some(fonts)) = (&mut self.board, &self.fonts) else {
            return;
        };
        let mut fonts = fonts.lock();

        let thing = match &mut self.hand {
            None => return,

            Some(Hand::Words { .. }) => {
                drop(fonts);
                self.write_anew();
                return;
            }

            Some(Hand::Draws { points, .. }) => {
                let what = match (self.brush.tool, points.first()) {
                    (Tool::Crop, _) | (_, None) => return,
                    (Tool::Number, Some(at)) => What::Dot {
                        at: *at,
                        number: board.next_number(),
                    },
                    _ => What::Along(points.clone()),
                };

                Thing::of(self.brush, what, &mut fonts)
            }

            Some(Hand::Carries {
                thing,
                grip,
                from,
                to,
                is_lifted,
            }) => {
                let by = (to.x - from.x, to.y - from.y);
                let is_held = self.is_held_straight;

                if by == (0.0, 0.0) {
                    return;
                }

                if !*is_lifted {
                    let Some(place) = self.chosen else {
                        return;
                    };

                    board.lift(place);
                    *is_lifted = true;
                }

                match grip {
                    None if is_held => thing.moved(along_one_way(by), &mut fonts),
                    None => thing.moved(by, &mut fonts),
                    Some(grip) => thing.pulled(*grip, by, is_held, &mut fonts),
                }
            }
        };

        match thing {
            Some(thing) => board.draw(thing),
            None if matches!(self.hand, Some(Hand::Draws { .. })) => board.drop_the_draft(),
            None => {}
        }
    }

    pub fn end(&mut self) {
        const LEAST_CROP: i32 = 4;

        self.paint();

        let Some(hand) = self.hand.take() else {
            return;
        };

        match hand {
            Hand::Draws { .. } if self.brush.tool == Tool::Crop => {
                let area = cut_out_by(&hand);

                if let (Some(board), Some(area)) = (&mut self.board, area)
                    && area.size.width >= LEAST_CROP
                    && area.size.height >= LEAST_CROP
                {
                    board.crop_to(area);
                }
            }

            Hand::Draws { .. } => self.keep_and_choose(),

            Hand::Carries {
                is_lifted: true, ..
            } => self.keep_and_choose(),

            Hand::Carries { thing, from, .. } => {
                if self.brush.tool == Tool::Text && thing.is_words() {
                    self.write_again();
                    self.put_the_caret(from);
                }
            }

            Hand::Words {
                from, has_moved, ..
            } => {
                if !has_moved {
                    self.put_the_caret(from);
                }
            }
        }
    }

    fn put_the_caret(&mut self, at: At) {
        if let (Some(writing), Some(fonts)) = (&mut self.writing, &self.fonts) {
            let place = writing.cursor_at(at, &mut fonts.lock());

            writing.field.put_the_cursor(place, false);
        }
    }

    fn keep_and_choose(&mut self) {
        if let Some(board) = &mut self.board
            && board.commit()
        {
            self.chosen = match self.brush.tool {
                Tool::Pen | Tool::Highlighter | Tool::Number => None,
                _ => board.topmost(),
            };
        }
    }

    pub fn settle(&mut self) {
        self.end();

        let Some(writing) = self.writing.take() else {
            return;
        };

        if let Some(board) = &mut self.board {
            let is_as_it_was = writing.is_as_it_was();

            if writing.field.text.is_empty() && writing.before.is_some() {
                board.drop_the_draft();
                board
                    .topmost_like(writing.before.as_ref())
                    .into_iter()
                    .for_each(|place| board.erase(place));
            } else if writing.field.text.is_empty() || is_as_it_was {
                board.drop_the_draft();
            } else if board.commit() {
                self.chosen = board.topmost();
            }
        }
    }

    pub fn cut_out(&self) -> Option<Rect> {
        cut_out_by(self.hand.as_ref()?)
    }

    fn write_at(&mut self, at: At) {
        self.turns += 1;
        self.writing = Some(Writing {
            field: TextField::default(),
            composing: String::new(),
            turn: self.turns,
            area: Area::default(),
            at,
            brush: self.brush,
            line: 0.0,
            before: None,
        });
        self.write_anew();
    }

    fn write_again(&mut self) {
        let Some(place) = self.chosen.take() else {
            return;
        };
        let Some(thing) = self.board.as_mut().and_then(|board| board.lift(place)) else {
            return;
        };

        if let What::Words { at, text } = &thing.what {
            self.write_at(*at);

            if let Some(writing) = &mut self.writing {
                writing.brush = thing.brush;
                writing.before = Some(Arc::clone(&thing));
                writing.field = TextField::with(text);
                writing.field.select_all();
            }

            self.write_anew();
        }
    }

    pub fn write(&mut self, field: TextField, composing: String) {
        if let Some(writing) = &mut self.writing {
            writing.field = field;
            writing.composing = composing;
            self.write_anew();
        }
    }

    fn write_anew(&mut self) {
        let (Some(board), Some(fonts), Some(writing)) =
            (&mut self.board, &self.fonts, &mut self.writing)
        else {
            return;
        };
        let what = What::Words {
            at: writing.at,
            text: writing.told(),
        };

        let Some(thing) = Thing::of(writing.brush, what, &mut fonts.lock()) else {
            return;
        };

        writing.line = writing.brush.line_height(&mut fonts.lock());
        writing.area = thing.area;
        board.draw(thing);
    }

    pub fn change_the_brush(&mut self, change: impl Fn(&mut Brush)) {
        change(&mut self.brush);

        if let Some(writing) = &mut self.writing {
            change(&mut writing.brush);
            self.write_anew();
            return;
        }

        let (Some(board), Some(fonts), Some(place)) = (&mut self.board, &self.fonts, self.chosen)
        else {
            return;
        };

        let changed = board.thing(place).and_then(|thing| {
            let mut brush = thing.brush;

            change(&mut brush);
            thing.drawn_by(brush, &mut fonts.lock())
        });

        if let Some(changed) = changed {
            board.lift(place);
            board.draw(changed);
            board.commit();
            self.chosen = board.topmost();
        }
    }

    pub fn pick(&mut self, tool: Tool) {
        self.settle();
        self.chosen = None;
        self.brush.tool = tool;
    }

    pub fn erase(&mut self) {
        if let (Some(board), Some(place)) = (&mut self.board, self.chosen.take()) {
            board.erase(place);
        }
    }

    pub fn cancel(&mut self) {
        self.writing = None;
        self.hand = None;
        self.chosen = None;

        if let Some(board) = &mut self.board {
            board.drop_the_draft();
        }
    }

    pub fn undo(&mut self) {
        self.settle();
        self.chosen = None;

        if let Some(board) = &mut self.board {
            board.undo();
        }
    }

    pub fn redo(&mut self) {
        self.settle();
        self.chosen = None;

        if let Some(board) = &mut self.board {
            board.redo();
        }
    }

    pub fn chosen_area(&self) -> Option<Area> {
        if let Some(writing) = &self.writing {
            return Some(writing.area.grown(self.reach()));
        }

        if matches!(
            self.hand,
            Some(
                Hand::Draws { .. }
                    | Hand::Carries {
                        is_lifted: true,
                        ..
                    }
            )
        ) {
            return None;
        }

        self.chosen_thing()
            .map(|thing| thing.area.grown(self.reach()))
    }

    pub fn shown(&self) -> Shown {
        let Some(fonts) = &self.fonts else {
            return Shown::default();
        };

        if let Some(writing) = &self.writing {
            let mut fonts = fonts.lock();
            let before = writing.field.before_the_cursor().len() + writing.composing.len();

            let caret = writing.place_of(before, &mut fonts);
            let selected = writing
                .field
                .selected()
                .filter(|_| writing.composing.is_empty())
                .map(|range| lines_of(writing, range, &mut fonts))
                .unwrap_or_default();

            return Shown {
                around: Some(writing.area.grown(self.reach())),
                grips: Vec::new(),
                selected,
                caret: Some(Area {
                    from: caret,
                    to: caret.moved(0.0, writing.line),
                }),
            };
        }

        if matches!(
            self.hand,
            Some(Hand::Carries {
                is_lifted: true,
                ..
            })
        ) {
            return Shown::default();
        }

        self.chosen_thing().map_or_else(Shown::default, |thing| {
            let grips: Vec<At> = thing.grips().into_iter().map(|(_, at)| at).collect();
            let is_an_end = matches!(thing.brush.tool, Tool::Line | Tool::Arrow);

            Shown {
                around: (!is_an_end).then(|| {
                    if grips.is_empty() {
                        thing.area.grown(self.reach())
                    } else {
                        thing.area
                    }
                }),
                grips,
                ..Shown::default()
            }
        })
    }
}

fn cut_out_by(hand: &Hand) -> Option<Rect> {
    let Hand::Draws { points, .. } = hand else {
        return None;
    };

    Some(between(points.first()?.rounded(), points.last()?.rounded()))
}

fn lines_of(writing: &Writing, range: std::ops::Range<usize>, fonts: &mut Fonts) -> Vec<Area> {
    let mut areas = Vec::new();
    let mut start = 0;

    for line in writing.field.text.split('\n') {
        let end = start + line.len();
        let (from, to) = (range.start.max(start), range.end.min(end));

        if from < to {
            let left = writing.place_of(from, fonts);
            let right = writing.place_of(to, fonts);

            areas.push(Area {
                from: left,
                to: right.moved(0.0, writing.line),
            });
        }

        start = end + 1;
    }

    areas
}

#[cfg(test)]
mod tests {
    use vde_core::Size;
    use vde_toolkit::{config::Pictures, widgets::TextField};

    use super::{Drawing, Opened};
    use crate::{
        board::tests::striped,
        marks::{At, Tool},
        things::What,
    };

    const SIZE: Size = Size {
        width: 600,
        height: 400,
    };

    fn drawing(tool: Tool) -> Drawing {
        let mut drawing = Drawing::by(&Pictures::default(), tool);

        drawing.take(&Opened::of(&striped(SIZE)));
        drawing
    }

    fn drag(drawing: &mut Drawing, from: (f32, f32), to: (f32, f32)) {
        drawing.begin(At::new(from.0, from.1));
        drawing.go(At::new(to.0, to.1), || true);
        drawing.end();
    }

    fn click(drawing: &mut Drawing, at: (f32, f32)) {
        drawing.begin(At::new(at.0, at.1));
        drawing.end();
        drawing.clicked = None;
    }

    fn write(drawing: &mut Drawing, text: &str) {
        drawing.write(TextField::with(text), String::new());
    }

    fn words(drawing: &Drawing) -> (At, String) {
        let board = drawing.board.as_ref().unwrap();

        match &board.thing(board.topmost().unwrap()).unwrap().what {
            What::Words { at, text } => (*at, text.clone()),
            other => panic!("no words: {other:?}"),
        }
    }

    #[test]
    fn text_is_moved_while_it_is_typed_and_after_it_and_typed_in_again() {
        let mut drawing = drawing(Tool::Text);

        click(&mut drawing, (100.0, 100.0));
        write(&mut drawing, "Look");
        drag(&mut drawing, (110.0, 100.0), (150.0, 160.0));

        assert_eq!(drawing.writing.as_ref().unwrap().field.text, "Look");

        click(&mut drawing, (500.0, 300.0));

        assert!(drawing.writing.is_none());
        assert_eq!(words(&drawing), (At::new(140.0, 160.0), "Look".to_owned()));

        drag(&mut drawing, (150.0, 160.0), (160.0, 180.0));

        assert_eq!(words(&drawing), (At::new(150.0, 180.0), "Look".to_owned()));

        click(&mut drawing, (152.0, 180.0));

        let writing = drawing.writing.as_ref().unwrap();

        assert_eq!(writing.field.text, "Look");
        assert_eq!(writing.field.before_the_cursor(), "");

        write(&mut drawing, "Here\ntoo");
        drawing.settle();

        assert_eq!(words(&drawing).1, "Here\ntoo");

        drawing.undo();

        assert_eq!(words(&drawing).1, "Look");
    }

    #[test]
    fn a_box_is_moved_pulled_by_its_corner_changed_and_removed() {
        let mut drawing = drawing(Tool::Box);
        let ends = |drawing: &Drawing| {
            let board = drawing.board.as_ref().unwrap();

            board
                .topmost()
                .and_then(|top| match &board.thing(top)?.what {
                    What::Along(points) => Some((points[0], points[points.len() - 1])),
                    _ => None,
                })
        };

        drag(&mut drawing, (100.0, 100.0), (200.0, 150.0));

        assert!(drawing.has_chosen());

        drag(&mut drawing, (125.0, 100.0), (135.0, 120.0));

        assert_eq!(
            ends(&drawing),
            Some((At::new(110.0, 120.0), At::new(210.0, 170.0)))
        );

        drag(&mut drawing, (210.0, 170.0), (240.0, 200.0));

        assert_eq!(
            ends(&drawing),
            Some((At::new(110.0, 120.0), At::new(240.0, 200.0)))
        );

        drag(&mut drawing, (175.0, 200.0), (175.0, 230.0));

        assert_eq!(
            ends(&drawing),
            Some((At::new(110.0, 120.0), At::new(240.0, 230.0)))
        );

        let unit = drawing.brush.unit;

        drawing.change_the_brush(|brush| brush.is_rounded = false);

        assert_eq!(drawing.brush_for_options().unit.to_bits(), unit.to_bits());
        assert!(!drawing.brush_for_options().is_rounded);

        drawing.erase();

        assert_eq!(ends(&drawing), None);
        assert!(!drawing.has_chosen());

        drawing.undo();

        assert!(ends(&drawing).is_some());
    }

    #[test]
    fn nothing_is_taken_where_nothing_is_and_a_tool_draws_over_what_is_not_chosen() {
        let mut drawing = drawing(Tool::Line);

        drag(&mut drawing, (100.0, 100.0), (300.0, 100.0));
        drawing.choose_nothing();
        drag(&mut drawing, (200.0, 100.0), (200.0, 300.0));

        assert_eq!(drawing.board.as_ref().unwrap().topmost(), Some(1));

        drawing.pick(Tool::Select);

        assert!(!drawing.begin(At::new(500.0, 350.0)));
        assert!(drawing.begin(At::new(110.0, 101.0)));
    }

    fn drawn_along(drawing: &Drawing) -> Vec<At> {
        let board = drawing.board.as_ref().unwrap();

        match &board.thing(board.topmost().unwrap()).unwrap().what {
            What::Along(points) => points.iter().map(|at| at.rounded()).collect(),
            other => panic!("{other:?} is not drawn along a way"),
        }
    }

    #[test]
    fn shift_holds_a_line_level_and_a_box_square_and_letting_it_go_frees_them_at_once() {
        for (tool, held) in [(Tool::Line, (200.0, 100.0)), (Tool::Box, (200.0, 200.0))] {
            let mut drawing = drawing(tool);

            drawing.begin(At::new(100.0, 100.0));
            drawing.go(At::new(200.0, 110.0), || true);
            drawing.hold(true, || true);
            drawing.paint();
            drawing.end();

            assert_eq!(
                drawn_along(&drawing),
                [At::new(100.0, 100.0), At::new(held.0, held.1)]
            );

            drawing.cancel();
            drawing.begin(At::new(300.0, 100.0));
            drawing.go(At::new(400.0, 110.0), || true);
            drawing.hold(false, || true);
            drawing.end();

            assert_eq!(
                drawn_along(&drawing),
                [At::new(300.0, 100.0), At::new(400.0, 110.0)]
            );
        }
    }

    #[test]
    fn a_pen_draws_straight_on_from_where_shift_was_pressed() {
        let mut drawing = drawing(Tool::Pen);

        drawing.begin(At::new(100.0, 100.0));
        drawing.go(At::new(110.0, 120.0), || true);
        drawing.hold(true, || true);
        drawing.go(At::new(150.0, 124.0), || true);
        drawing.go(At::new(210.0, 126.0), || true);
        drawing.hold(false, || true);
        drawing.go(At::new(215.0, 140.0), || true);
        drawing.end();

        assert_eq!(
            drawn_along(&drawing),
            [
                At::new(100.0, 100.0),
                At::new(110.0, 120.0),
                At::new(210.0, 120.0),
                At::new(210.0, 126.0),
                At::new(215.0, 140.0),
            ]
        );
    }

    #[test]
    fn shift_moves_a_mark_one_way_and_keeps_its_shape_as_a_corner_is_pulled() {
        let mut drawing = drawing(Tool::Box);

        drag(&mut drawing, (100.0, 100.0), (200.0, 150.0));
        drawing.hold(true, || true);
        drag(&mut drawing, (200.0, 150.0), (300.0, 160.0));

        assert_eq!(
            drawn_along(&drawing),
            [At::new(100.0, 100.0), At::new(300.0, 200.0)]
        );

        drawing.pick(Tool::Select);
        drag(&mut drawing, (100.0, 130.0), (160.0, 138.0));

        assert_eq!(
            drawn_along(&drawing),
            [At::new(160.0, 100.0), At::new(360.0, 200.0)]
        );
    }
}
