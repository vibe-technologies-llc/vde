use std::{
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{Pixels, Rect, Rgb, Size};
use vde_toolkit::{
    TypedBy,
    config::{Backing, Filling, Pictures, Stroked},
    render::Fonts,
    widgets::{Caret, TextField, runs_of},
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
    is_by_keys: bool,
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

    fn caret(&self) -> Caret {
        let caret = self.field.caret();

        if self.composing.is_empty() {
            caret
        } else {
            Caret::behind(caret.place + self.composing.len())
        }
    }

    fn place_of(&self, caret: Caret, fonts: &mut Fonts) -> At {
        let told = self.told();
        let before = &told[..caret.place];
        let start = before.rfind('\n').map_or(0, |at| at + 1);

        let line = told[start..].split('\n').next().unwrap_or_default();
        let row = before.matches('\n').count() as f32;

        let along = Caret {
            place: caret.place - start,
            ..caret
        }
        .x_among(&self.brush.letter_spans(fonts, line));

        self.at.moved(along, (row - 0.5) * self.line)
    }

    fn caret_at(&self, at: At, fonts: &mut Fonts) -> Caret {
        let row = ((at.y - self.at.y) / self.line + 0.5).max(0.0) as usize;
        let lines: Vec<&str> = self.field.text.split('\n').collect();

        let row = row.min(lines.len() - 1);
        let start: usize = lines[..row].iter().map(|line| line.len() + 1).sum();
        let spans = self.brush.letter_spans(fonts, lines[row]);

        let caret = Caret::nearest(&spans, at.x - self.at.x);

        Caret {
            place: start + caret.place,
            ..caret
        }
    }

    fn lines_of(&self, range: &Range<usize>, fonts: &mut Fonts) -> Vec<Area> {
        let mut areas = Vec::new();
        let mut start = 0;

        for (row, line) in self.field.text.split('\n').enumerate() {
            let end = start + line.len();
            let (from, to) = (range.start.max(start), range.end.min(end));

            if from < to {
                let corner = self.at.moved(0.0, (row as f32 - 0.5) * self.line);

                runs_of(
                    &self.brush.letter_spans(fonts, line),
                    from - start..to - start,
                    |left, right| {
                        areas.push(Area {
                            from: corner.moved(left, 0.0),
                            to: corner.moved(right, self.line),
                        });
                    },
                );
            }

            start = end + 1;
        }

        areas
    }
}

impl Drawing {
    pub fn by(pictures: &Pictures, tool: Tool) -> Self {
        Self {
            board: None,
            brush: Brush {
                tool,
                colour: as_offered(pictures.colour),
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
            is_by_keys: false,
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

        if self.is_by_keys {
            self.end();
        }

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

        let is_by_keys = std::mem::take(&mut self.is_by_keys);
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

            Hand::Draws { .. } => {
                self.keep_and_choose();

                if is_by_keys && self.brush.tool == Tool::Number {
                    self.chosen = self.board.as_ref().and_then(Board::topmost);
                }
            }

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
            let caret = writing.caret_at(at, &mut fonts.lock());

            writing.field.put_the_caret(caret, false);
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

    pub fn typing(&self) -> TypedBy {
        let (Some(writing), Some(fonts)) = (&self.writing, &self.fonts) else {
            return Rc::new(TextField::typed);
        };
        let brush = writing.brush;
        let fonts = Arc::clone(fonts);

        Rc::new(move |field, event| {
            field.typed_on_its_lines(event, |line| brush.letter_spans(&mut fonts.lock(), line))
        })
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

    pub fn puts_down(&mut self, within: Rect) {
        const SHARE: f32 = 0.25;

        self.settle();
        self.chosen = None;

        let Rect { origin, size } = within;

        let middle = At::new(
            origin.x as f32 + size.width as f32 / 2.0,
            origin.y as f32 + size.height as f32 / 2.0,
        );
        let (across, down) = (
            size.width as f32 * SHARE / 2.0,
            size.height as f32 * SHARE / 2.0,
        );

        let points = match self.brush.tool {
            Tool::Select => return,
            Tool::Text => return self.write_at(middle),
            Tool::Pen | Tool::Highlighter | Tool::Number => vec![middle],

            Tool::Line | Tool::Arrow => {
                vec![middle.moved(-across, 0.0), middle.moved(across, 0.0)]
            }

            Tool::Crop | Tool::Box | Tool::Ellipse | Tool::Pixelate | Tool::Blur => {
                vec![middle.moved(-across, -down), middle.moved(across, down)]
            }
        };

        self.hand = Some(Hand::Draws { points, freely: 1 });
        self.is_by_keys = true;
        self.paint();
    }

    pub const fn is_put_down(&self) -> bool {
        self.is_by_keys && self.hand.is_some()
    }

    pub fn steers(&mut self, (across, down): (i32, i32), is_sizing: bool) -> bool {
        let (across, down) = (across as f32, down as f32);

        if !self.is_put_down() {
            return self.steers_what_is_chosen((across, down), is_sizing);
        }

        let Some(Hand::Draws { points, .. }) = &mut self.hand else {
            return false;
        };

        match self.brush.tool {
            Tool::Pen | Tool::Highlighter => {
                if let Some(last) = points.last().copied() {
                    points.push(last.moved(across, down));
                }
            }

            _ if is_sizing => {
                if let [_, end] = points.as_mut_slice() {
                    *end = end.moved(across, down);
                }
            }

            _ => {
                for at in points {
                    *at = at.moved(across, down);
                }
            }
        }

        self.paint();
        true
    }

    fn steers_what_is_chosen(&mut self, by: (f32, f32), is_sizing: bool) -> bool {
        if self.writing.is_some() || self.hand.is_some() {
            return false;
        }

        let (Some(place), Some(board), Some(fonts)) = (self.chosen, &mut self.board, &self.fonts)
        else {
            return false;
        };

        let Some(thing) = board.thing(place).cloned() else {
            return false;
        };
        let mut fonts = fonts.lock();

        let changed = match (is_sizing, thing.far_grip()) {
            (false, _) => thing.moved(by, &mut fonts),
            (true, Some(grip)) => thing.pulled(grip, by, false, &mut fonts),
            (true, None) => None,
        };

        if let Some(changed) = changed {
            board.lift(place);
            board.draw(changed);

            if board.commit() {
                self.chosen = board.topmost();
            }
        }

        true
    }

    pub fn has_marks(&self) -> bool {
        self.board.as_ref().and_then(Board::topmost).is_some()
    }

    pub fn chooses(&mut self, is_forward: bool) {
        self.settle();

        let Some(last) = self.board.as_ref().and_then(Board::topmost) else {
            return;
        };

        self.chosen = Some(match self.chosen {
            Some(at) if is_forward && at < last => at + 1,
            Some(at) if !is_forward && at > 0 => at - 1,
            _ if is_forward => 0,
            _ => last,
        });
    }

    pub fn marked(&self) -> Option<(Tool, Rect)> {
        match &self.hand {
            _ if self.writing.is_some() => None,

            Some(Hand::Draws { points, .. }) if self.is_by_keys => {
                let to = *points.last()?;
                let from = match self.brush.tool {
                    Tool::Pen | Tool::Highlighter => to,
                    _ => *points.first()?,
                };

                Some((self.brush.tool, between(from.rounded(), to.rounded())))
            }

            Some(_) => None,
            None => self
                .chosen_thing()
                .map(|thing| (thing.brush.tool, thing.bounds)),
        }
    }

    pub fn cancel(&mut self) {
        self.is_by_keys = false;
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

            let caret = writing.place_of(writing.caret(), &mut fonts);
            let selected = writing
                .field
                .selected()
                .filter(|_| writing.composing.is_empty())
                .map(|range| writing.lines_of(&range, &mut fonts))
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

fn as_offered(kept: Rgb) -> Rgb {
    const RED_OF_BEFORE: Rgb = Rgb::new(0xe0, 0x1b, 0x24);

    if kept == RED_OF_BEFORE {
        Pictures::RED
    } else {
        kept
    }
}

fn cut_out_by(hand: &Hand) -> Option<Rect> {
    let Hand::Draws { points, .. } = hand else {
        return None;
    };

    Some(between(points.first()?.rounded(), points.last()?.rounded()))
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Modifiers, Size};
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

    fn press(key: Key) -> KeyEvent {
        KeyEvent::pressed(key, Modifiers::NONE)
    }

    fn caret_across(drawing: &Drawing) -> f32 {
        drawing.shown().caret.unwrap().from.x
    }

    #[test]
    fn the_caret_in_text_on_a_picture_goes_by_whole_letters() {
        const FAMILY: &str = "👨‍👩‍👧";

        let mut drawing = drawing(Tool::Text);

        click(&mut drawing, (100.0, 100.0));
        write(&mut drawing, &format!("a{FAMILY}b"));

        let end = caret_across(&drawing);

        click(&mut drawing, (end - 1.0, 100.0));

        let typed = drawing.typing();
        let mut field = drawing.writing.as_ref().unwrap().field.clone();

        assert_eq!(field.cursor(), field.text.len());

        for left in [1 + FAMILY.len(), 1, 0] {
            assert!(typed(&mut field, &press(Key::Left)));
            assert_eq!(field.cursor(), left);
        }

        for across in 0..(end - 100.0) as i32 {
            click(&mut drawing, (100.0 + across as f32, 100.0));

            let cursor = drawing.writing.as_ref().unwrap().field.cursor();

            assert!([0, 1, 1 + FAMILY.len(), 2 + FAMILY.len()].contains(&cursor));
        }
    }

    #[test]
    fn what_is_read_from_right_to_left_is_walked_and_marked_as_it_is_seen() {
        const WORD: &str = "שלום";

        let mut drawing = drawing(Tool::Text);

        click(&mut drawing, (100.0, 100.0));
        write(&mut drawing, WORD);

        let end = caret_across(&drawing);

        assert!(end < 101.0, "{end}");

        let typed = drawing.typing();
        let mut field = TextField::with(WORD);

        assert!(typed(&mut field, &press(Key::Right)));
        assert_eq!(field.cursor(), WORD.len() - 2);

        drawing.write(field.clone(), String::new());

        assert!(caret_across(&drawing) > end);

        field.put_the_cursor(0, false);
        field.put_the_cursor(2, true);
        drawing.write(field, String::new());

        let marked = drawing.shown().selected;
        let around = drawing.writing.as_ref().unwrap().area;

        assert_eq!(marked.len(), 1);
        assert!(marked[0].from.x > (around.from.x + around.to.x) / 2.0);
    }
}
