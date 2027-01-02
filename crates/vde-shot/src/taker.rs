use std::{
    cell::Cell,
    mem::discriminant,
    rc::Rc,
    sync::{Arc, mpsc::Sender},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{
    Chord, Key, Modifiers, Picture, Pixels, Point, Rect, Rgb, Size,
    frame::{Sides, Spot, moved, spot_of},
};
use vde_toolkit::{
    Afloat, App, Area, Choice as Page, Command, Desk, Drawn, Element, Heeded, Input, Leaf, Place,
    Post, Stroke, Tone, Wide, Written,
    config::{Afterwards, Films, Pictures},
    page_head::parting,
    widgets::{self, Entry, Icon, Ink, Measure, Sketch},
};
use vde_words::common;

use crate::{
    alone::Alone,
    bar::{self, Act, Offered},
    board::Flat,
    drawing::{Drawing, Opened},
    hearing::{Hearing, Measures},
    loupe::{self, Glass},
    marks::{At, Tool, between},
    outline::{self, Scene},
    part::Lit,
    parts::{self, Choice, Word, list, value},
    placing,
    screens::Screens,
    signs::{Sign, Signs},
    size::{self, FAR_SIDES, Held as HeldShape, Resized},
    steering,
    straight::square,
    tools::{self, Keeps, Rack, Turn},
    words,
};

const LEFT_OUT: f32 = 0.5;
const BESIDE_A_WINDOW: f32 = 0.38;
const CORNER_OF_A_WINDOW: f32 = 10.0;

pub type Shared = Arc<Mutex<Selection>>;

pub type Others = Arc<Mutex<Vec<(usize, Post<Message>)>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    AsUsual,
    Copy,
    Save,
    SaveAs,
    Edit,
    Upload,
    Film(Films),
}

#[derive(Debug)]
pub struct Take {
    pub area: Rect,
    pub window: Option<String>,
    pub alone: Option<Alone>,
    pub marked: Option<Flat>,
    pub has_the_pointer: bool,
    pub how: How,
}

#[derive(Debug)]
pub enum Answer {
    Take(Take),
    Again {
        delay: u32,
        films: bool,
        has_the_pointer: bool,
        screen: usize,
    },
}

#[derive(Clone)]
pub enum Message {
    Stroke(Stroke),
    Opened(Arc<Opened>),
    Changed,
    Over,
    Pick(Tool),
    Turn(Turn),
    Erase,
    Paint,
    Typed(Written),
    Written,
    Undo,
    Redo,
    Whole,
    ThePointedScreen,
    Everything,
    TheLast,
    Move(i32, i32),
    Size(i32, i32),
    Draw,
    Next(bool),
    Enter,
    WithThePointer(bool),
    Films(bool),
    Wish(Films),
    Take(How),
    Again(u32),
    OffersTheDelays,
    Resized(Resized),
    Heard(f32),
    Nothing,
    LooksAtTheBar,
    Leave,
    StepBack,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Draws {
        from: At,
        was: Option<Rect>,
        is_only_marked: bool,
    },
    Moves {
        from: At,
        was: Rect,
    },
    Sizes {
        sides: Sides,
        from: At,
        was: Rect,
    },
    Marks,
}

struct Here {
    area: Rect,
    alone: Option<Alone>,
    program: String,
    identifier: String,
    panel: Option<Hung>,
}

struct Hung {
    of: Option<String>,
    edges: Vec<(Rect, f32)>,
}

pub struct Captured {
    pub screens: Screens,
    pictures: Vec<Picture>,
    pointed: Vec<Option<Picture>>,
    windows: Vec<Here>,
}

pub struct Selection {
    frame: Option<Rect>,
    held: Option<Held>,
    over: Option<At>,
    is_at_the_bar: bool,
    films: bool,
    wishes: Films,
    rack: Rack,
    drawing: Drawing,
    is_opening: bool,
    clicked: Option<Instant>,
    last: Option<Rect>,
    has_the_pointer: bool,
    led_on: Option<usize>,
    raised: Option<usize>,
    shape: HeldShape,
}

struct Raised {
    at: Rect,
    picture: Picture,
    dimmed_below: Option<Rect>,
}

#[derive(Clone, Copy)]
struct Sight {
    frame: Option<Rect>,
    lit: Option<Rect>,
    over: Option<At>,
    held: Option<Held>,
    reach: f32,
}

pub struct Taker {
    screen: usize,
    captured: Arc<Captured>,
    signs: Signs,
    is_adjusted: bool,
    afterwards: Afterwards,
    delay: u32,
    uploads: bool,
    keeps: Keeps,
    says: Sender<Option<Answer>>,
    others: Others,
    selection: Shared,
    bar_at: Rc<Cell<widgets::Rect>>,
    rail_at: Rc<Cell<widgets::Rect>>,
    hearing: Hearing,
}

impl From<Act> for Message {
    fn from(act: Act) -> Self {
        match act {
            Act::Use(tool) => Self::Pick(tool),
            Act::Turn(turn) => Self::Turn(turn),
            Act::Erase => Self::Erase,
            Act::Written => Self::Written,
            Act::Undo => Self::Undo,
            Act::Redo => Self::Redo,
            Act::Copy => Self::Take(How::Copy),
            Act::Save => Self::Take(How::Save),
            Act::SaveAs => Self::Take(How::SaveAs),
            Act::Edit => Self::Take(How::Edit),
            Act::Upload => Self::Take(How::Upload),
            Act::Usual => Self::Take(How::AsUsual),
            Act::Leave => Self::Leave,
        }
    }
}

impl Here {
    fn is_hit(&self, at: At) -> bool {
        let point = Point {
            x: at.x as i32,
            y: at.y as i32,
        };
        let is_seen = || {
            self.alone
                .as_ref()
                .is_none_or(|alone| self.panel.is_none() || alone.is_seen_at(at))
        };

        self.area.holds(point) && is_seen()
    }

    fn is_a_menu_of(&self, window: &Self) -> bool {
        self.panel
            .as_ref()
            .and_then(|panel| panel.of.as_ref())
            .is_some_and(|of| *of == window.identifier)
    }
}

impl Captured {
    pub fn of(screens: Screens, pictures: Vec<Picture>, windows: &[Vec<Lit>]) -> Self {
        let windows = windows
            .iter()
            .enumerate()
            .flat_map(|(screen, windows)| windows.iter().map(move |window| (screen, window)))
            .map(|(screen, window)| {
                let area = screens.area(screen);
                let within = window.share.of(area.size);

                let shown = Rect {
                    origin: Point {
                        x: area.origin.x + within.origin.x,
                        y: area.origin.y + within.origin.y,
                    },
                    ..within
                };
                let alone = window.alone.clone().map(|alone| {
                    let at = screens.on_the_desk(screen, alone.at);

                    alone.moved_to(at)
                });

                Here {
                    area: alone
                        .as_ref()
                        .and_then(|alone| alone.at.shared_with(&screens.everything()))
                        .unwrap_or(shown),
                    alone,
                    program: window.program.clone(),
                    identifier: window.identifier.clone(),
                    panel: window.panel.as_ref().map(|panel| Hung {
                        of: panel.of.clone(),
                        edges: panel
                            .edges
                            .iter()
                            .map(|edge| {
                                let at = screens.on_the_desk(screen, edge.area);
                                let share =
                                    at.size.width as f32 / edge.area.size.width.max(1) as f32;

                                (at, edge.corner as f32 * share)
                            })
                            .collect(),
                    }),
                }
            })
            .collect();

        Self {
            screens,
            pictures,
            pointed: Vec::new(),
            windows,
        }
    }

    #[must_use]
    pub fn pointed_at(self, pointed: Vec<Option<Picture>>) -> Self {
        Self { pointed, ..self }
    }

    fn can_show_the_pointer(&self) -> bool {
        self.pointed.iter().any(Option::is_some)
    }

    fn picture(&self, screen: usize, has_the_pointer: bool) -> &Picture {
        self.pointed
            .get(screen)
            .and_then(Option::as_ref)
            .filter(|_| has_the_pointer)
            .unwrap_or(&self.pictures[screen])
    }

    fn put_together(&self, has_the_pointer: bool) -> Pixels {
        let pictures: Vec<_> = (0..self.pictures.len())
            .map(|screen| &**self.picture(screen, has_the_pointer))
            .collect();

        self.screens.picture(self.screens.everything(), &pictures)
    }

    fn opened(&self, has_the_pointer: bool, raised: Option<usize>) -> Opened {
        let mut desk = self.put_together(has_the_pointer);

        if let Some(alone) = raised.and_then(|window| self.alone(window)) {
            alone.put_into(&mut desk, has_the_pointer);
        }

        Opened {
            measured: self.screens.largest(),
            ..Opened::of(&desk)
        }
    }

    fn has_windows(&self) -> bool {
        self.windows.iter().any(|window| window.panel.is_none())
    }

    #[cfg(test)]
    pub fn opened_picture(&self) -> Picture {
        self.picture(0, false).clone()
    }

    fn alone(&self, window: usize) -> Option<&Alone> {
        self.windows.get(window)?.alone.as_ref()
    }
}

impl Selection {
    pub fn new(pictures: &Pictures) -> Self {
        Self {
            frame: None,
            held: None,
            over: None,
            is_at_the_bar: false,
            films: false,
            wishes: Films::default(),
            rack: Rack::of(pictures),
            drawing: Drawing::by(pictures, Tool::Select),
            is_opening: false,
            clicked: None,
            last: None,
            has_the_pointer: pictures.shows_the_pointer,
            led_on: None,
            raised: None,
            shape: HeldShape::default(),
        }
    }

    #[must_use]
    pub fn filming(self, films: bool, wishes: Films) -> Self {
        Self {
            films,
            wishes,
            ..self
        }
    }

    #[must_use]
    pub fn offering_again(self, last: Option<Rect>) -> Self {
        Self { last, ..self }
    }

    fn reach(&self) -> f32 {
        const REACH: f32 = 9.0;

        REACH * self.drawing.brush.unit
    }

    fn spot(&self, at: At) -> Spot {
        self.frame.map_or(Spot::Outside, |frame| {
            spot_of(frame, (at.x, at.y), self.reach())
        })
    }

    const fn is_being_framed(&self) -> bool {
        matches!(
            self.held,
            Some(Held::Draws { .. } | Held::Moves { .. } | Held::Sizes { .. })
        )
    }

    fn sight(&self) -> Sight {
        Sight {
            frame: self.frame,
            lit: None,
            over: self.over,
            held: self.held,
            reach: 2.0 * self.reach(),
        }
    }
}

impl Sight {
    fn changes_everywhere(self, after: Self) -> bool {
        self.frame.is_some() != after.frame.is_some()
            || self.held.map(|held| discriminant(&held))
                != after.held.map(|held| discriminant(&held))
            || after.held == Some(Held::Marks)
    }

    fn is_seen_on(self, area: Rect) -> bool {
        let reach = self.reach.ceil() as i32;
        let around = Rect::new(
            area.origin.x - reach,
            area.origin.y - reach,
            area.size.width + 2 * reach,
            area.size.height + 2 * reach,
        );
        let pointed = self.over.map(|at| Point {
            x: at.x.floor() as i32,
            y: at.y.floor() as i32,
        });

        [self.frame, self.lit]
            .into_iter()
            .flatten()
            .any(|part| around.meets(&part))
            || pointed.is_some_and(|at| area.holds(at))
    }
}

impl Taker {
    pub fn over(
        (screen, captured): (usize, Arc<Captured>),
        selection: Shared,
        pictures: &Pictures,
        says: Sender<Option<Answer>>,
        others: Others,
    ) -> Self {
        Self {
            screen,
            captured,
            signs: Signs::default(),
            is_adjusted: pictures.is_adjusted,
            afterwards: pictures.afterwards,
            delay: pictures.delay.min(Pictures::LONGEST_DELAY),
            uploads: pictures.uploads,
            keeps: tools::keeps_nothing,
            says,
            others,
            selection,
            bar_at: Rc::default(),
            rail_at: Rc::default(),
            hearing: Hearing::default(),
        }
    }

    #[must_use]
    pub fn naming(self, signs: Signs) -> Self {
        Self { signs, ..self }
    }

    #[must_use]
    pub fn kept_by(self, keeps: Keeps) -> Self {
        Self { keeps, ..self }
    }

    #[must_use]
    pub fn measuring(self, measures: Measures) -> Self {
        Self {
            hearing: Hearing::with(measures),
            ..self
        }
    }

    fn listens_while_it_is_shown(&mut self, selection: &Selection, desk: &Desk<Message>) {
        let is_wanted = selection.films
            && selection.wishes.has_the_microphone
            && self.is_adjusted
            && selection
                .frame
                .is_some_and(|frame| self.screen_of_the_tools(frame) == Some(self.screen));

        self.hearing.listens(is_wanted, || desk.post());
    }

    fn area(&self) -> Rect {
        self.captured.screens.area(self.screen)
    }

    fn at(&self, across: f32, down: f32) -> At {
        let area = self.area();

        At::new(
            area.origin.x as f32 + across * area.size.width as f32,
            area.origin.y as f32 + down * area.size.height as f32,
        )
    }

    fn screen_pointed_at(&self, selection: &Selection) -> usize {
        selection
            .over
            .and_then(|at| self.captured.screens.holding(at))
            .unwrap_or(self.screen)
    }

    fn sight(&self, selection: &Selection) -> Sight {
        let lit = self
            .window_under_the_pointer(selection)
            .filter(|_| selection.frame.is_none());

        Sight {
            lit: lit.map(|window| window.area),
            ..selection.sight()
        }
    }

    fn place_of_the_window_under_the_pointer(&self, selection: &Selection) -> Option<usize> {
        let at = selection.over.filter(|_| !selection.is_at_the_bar)?;

        self.captured.screens.holding(at)?;
        self.captured
            .windows
            .iter()
            .position(|window| window.is_hit(at))
    }

    fn window_under_the_pointer(&self, selection: &Selection) -> Option<&Here> {
        self.place_of_the_window_under_the_pointer(selection)
            .map(|window| &self.captured.windows[window])
    }

    fn raised<'a>(&'a self, selection: &Selection) -> Option<(&'a Here, &'a Alone)> {
        let place = match selection.frame {
            Some(_) if selection.films => None,
            Some(frame) => selection
                .raised
                .or_else(|| self.panel_framed(selection, frame)),
            None => self.place_of_the_window_under_the_pointer(selection),
        };
        let window = self.captured.windows.get(place?)?;

        Some((window, window.alone.as_ref()?))
    }

    fn panel_framed(&self, selection: &Selection, frame: Rect) -> Option<usize> {
        self.captured
            .windows
            .iter()
            .position(|window| window.panel.is_some() && window.area == frame)
            .filter(|_| !selection.drawing.has_marks())
    }

    fn what_lies_over_the_window_pointed_at(&self, selection: &Selection) -> Vec<(Rect, f32)> {
        let mine = self.area();
        let windows = &self.captured.windows;
        let Some(place) = self
            .place_of_the_window_under_the_pointer(selection)
            .filter(|_| selection.frame.is_none())
        else {
            return Vec::new();
        };

        let window = &windows[place];

        if window.panel.is_some() {
            return Vec::new();
        }

        windows[..place]
            .iter()
            .rev()
            .filter(|above| above.area.meets(&window.area) && above.area.meets(&mine))
            .filter(|above| !above.is_a_menu_of(window))
            .flat_map(|above| {
                above.panel.as_ref().map_or_else(
                    || vec![(above.area, CORNER_OF_A_WINDOW)],
                    |panel| panel.edges.clone(),
                )
            })
            .collect()
    }

    fn under_the_pointer(&self, selection: &Selection) -> Option<Rect> {
        let at = selection.over.filter(|_| !selection.is_at_the_bar)?;
        let screen = self.captured.screens.holding(at)?;

        Some(
            self.window_under_the_pointer(selection)
                .map_or_else(|| self.captured.screens.area(screen), |window| window.area),
        )
    }

    fn window_that_is_framed(&self, selection: &Selection) -> Option<&Here> {
        let screens = &self.captured.screens;
        let frame = selection.frame.filter(|frame| {
            *frame != screens.everything()
                && (0..screens.count()).all(|screen| *frame != screens.area(screen))
        })?;

        self.captured
            .windows
            .iter()
            .find(|window| window.area == frame && !window.identifier.is_empty())
    }

    fn tell_the_others(&self, message: &Message) {
        for (_, other) in self
            .others
            .lock()
            .iter()
            .filter(|(screen, _)| *screen != self.screen)
        {
            other.send(message.clone());
        }
    }

    fn tell_of_a_change(&self, before: Sight, after: Sight, is_a_motion: bool) {
        let everywhere = !is_a_motion || before.changes_everywhere(after);

        for (screen, other) in self.others.lock().iter() {
            let area = self.captured.screens.area(*screen);

            if *screen != self.screen
                && (everywhere || before.is_seen_on(area) || after.is_seen_on(area))
            {
                other.send(Message::Changed);
            }
        }
    }

    fn say(&self, answer: Option<Answer>, desk: &mut Desk<Message>) {
        self.tell_the_others(&Message::Over);

        let _ = self.says.send(answer);

        desk.close();
    }

    fn take(&self, selection: &mut Selection, how: How, desk: &mut Desk<Message>) {
        selection.drawing.settle();

        let area = selection.frame.unwrap_or_else(|| {
            let screen = self.screen_pointed_at(selection);

            self.captured.screens.area(screen)
        });
        let raised = selection.frame.and_then(|_| self.raised(selection));

        let alone = raised
            .filter(|(window, _)| window.area == area)
            .map(|(_, alone)| alone.clone());

        let shows_one_raised = raised.is_some() && alone.is_none();

        let marked = selection.drawing.board.as_mut().and_then(|board| {
            board.look_at(area);
            (board.can_undo() || shows_one_raised).then(|| board.flat())
        });

        self.take_the_part(selection, (area, alone, marked), how, desk);
    }

    fn take_the_part(
        &self,
        selection: &Selection,
        (area, alone, marked): (Rect, Option<Alone>, Option<Flat>),
        how: How,
        desk: &mut Desk<Message>,
    ) {
        let how = if selection.films {
            How::Film(selection.wishes)
        } else {
            how
        };

        if area.is_empty() {
            return;
        }

        self.say(
            Some(Answer::Take(Take {
                area,
                window: self
                    .window_that_is_framed(selection)
                    .map(|window| window.identifier.clone()),
                alone,
                marked,
                has_the_pointer: selection.has_the_pointer,
                how,
            })),
            desk,
        );
    }

    fn settle_on(&self, selection: &mut Selection, frame: Rect, desk: &mut Desk<Message>) {
        selection.frame = Some(frame);

        if !self.is_adjusted {
            self.take(selection, How::AsUsual, desk);
            return;
        }

        if selection.drawing.board.is_none() && !selection.is_opening {
            let captured = Arc::clone(&self.captured);
            let post = desk.post();
            let (has_the_pointer, raised) = (selection.has_the_pointer, selection.raised);

            selection.is_opening = true;

            thread::spawn(move || {
                let opened = captured.opened(has_the_pointer, raised);

                post.send(Message::Opened(Arc::new(opened)))
            });
        }
    }

    fn begin_to_drag(&self, selection: &mut Selection, at: At) {
        let spot = selection.spot(at);
        let screens = &self.captured.screens;

        let is_in_the_drawing = spot != Spot::Outside && selection.drawing.begin(at);
        let draws = selection.drawing.brush.tool != Tool::Select;
        let is_only_marked =
            selection.frame.is_some() || selection.films || selection.drawing.is_held_straight();

        selection.held = match (spot, selection.frame) {
            _ if is_in_the_drawing => Some(Held::Marks),

            (Spot::Edge(sides), Some(was)) => {
                selection.drawing.settle();
                Some(Held::Sizes {
                    sides,
                    from: at,
                    was,
                })
            }

            (Spot::Inside, Some(was)) => Some(Held::Moves { from: at, was }),

            (Spot::Outside, Some(_)) if draws || selection.drawing.is_under_way() => {
                selection.drawing.settle();
                selection.drawing.choose_nothing();
                None
            }

            (_, was) => {
                let was = was.filter(|was| {
                    screens
                        .holding(at)
                        .is_none_or(|screen| screens.area(screen).meets(was))
                });

                selection.frame = was;
                Some(Held::Draws {
                    from: at,
                    was,
                    is_only_marked,
                })
            }
        };
    }

    fn go(&self, selection: &mut Selection, at: At, desk: &Desk<Message>) {
        const LEAST: f32 = 4.0;

        let screens = &self.captured.screens;
        let whole = screens.whole();
        let by = |from: At| {
            (
                (at.x - from.x).round() as i32,
                (at.y - from.y).round() as i32,
            )
        };
        let touching = |frame: Rect| screens.touches(frame).then_some(frame);

        match selection.held {
            Some(Held::Draws { from, was, .. }) => {
                let at = if selection.drawing.is_held_straight() {
                    square(from, at, whole)
                } else {
                    at
                };
                let is_large = (at.x - from.x).abs() > LEAST || (at.y - from.y).abs() > LEAST;

                selection.frame = if is_large {
                    selection
                        .shape
                        .drawn(from, at, whole)
                        .unwrap_or_else(|| between(from.rounded(), at.rounded()))
                        .shared_with(&screens.everything())
                        .and_then(touching)
                } else {
                    was
                };
            }

            Some(Held::Moves { from, was }) => {
                selection.frame = touching(moved(was, by(from), whole)).or(selection.frame);
            }

            Some(Held::Sizes { sides, from, was }) => {
                let sized = selection.shape.sized(was, sides, by(from), whole);

                selection.frame = touching(sized).or(selection.frame);
            }

            Some(Held::Marks) => {
                selection
                    .drawing
                    .go(at, || desk.post().send(Message::Paint));
            }

            None => {}
        }
    }

    fn end(&self, selection: &mut Selection, desk: &mut Desk<Message>) {
        const AGAIN_WITHIN: Duration = Duration::from_millis(400);

        match selection.held.take() {
            Some(Held::Draws {
                was,
                is_only_marked,
                ..
            }) => match selection.frame.or(was) {
                Some(frame) => self.settle_on(selection, frame, desk),
                None => self.click(selection, is_only_marked, desk),
            },

            Some(Held::Moves { was, .. }) if selection.frame == Some(was) => {
                let now = Instant::now();
                let is_again = selection
                    .clicked
                    .replace(now)
                    .is_some_and(|before| now.duration_since(before) < AGAIN_WITHIN);

                if is_again {
                    self.take(selection, How::AsUsual, desk);
                }
            }

            Some(Held::Marks) => selection.drawing.end(),
            Some(Held::Moves { .. } | Held::Sizes { .. }) | None => {}
        }
    }

    fn click(&self, selection: &mut Selection, is_only_marked: bool, desk: &mut Desk<Message>) {
        let Some(area) = self.under_the_pointer(selection) else {
            return;
        };

        if is_only_marked {
            if selection.drawing.board.is_none() && !selection.is_opening {
                selection.raised = self.place_of_the_window_under_the_pointer(selection);
            }

            self.settle_on(selection, area, desk);
            return;
        }

        let alone = self.raised(selection).map(|(_, alone)| alone.clone());

        self.take_the_part(selection, (area, alone, None), How::AsUsual, desk);
    }

    fn step_back(&self, selection: &mut Selection, desk: &mut Desk<Message>) {
        if selection.drawing.is_under_way() {
            selection.drawing.cancel();
            selection.held = None;
        } else if selection.drawing.brush.tool == Tool::Select {
            self.say(None, desk);
        } else {
            selection.drawing.pick(Tool::Select);
        }
    }

    fn steers(
        &self,
        selection: &mut Selection,
        (across, down): (i32, i32),
        is_sizing: bool,
        desk: &mut Desk<Message>,
    ) {
        let screens = &self.captured.screens;
        let step = selection.frame.map_or(1, |frame| screens.step(frame));
        let (across, down) = (across * step, down * step);

        if selection.drawing.steers((across, down), is_sizing) || selection.held.is_some() {
            return;
        }

        let Some(frame) = selection.frame else {
            let Rect { origin, size } = screens.area(self.screen_pointed_at(selection));

            let middle = Rect::new(
                origin.x + size.width / 4,
                origin.y + size.height / 4,
                size.width / 2,
                size.height / 2,
            );

            self.frames_by_keys(selection, middle, desk);
            return;
        };

        if is_sizing {
            let by = (
                across.max(1 - frame.size.width),
                down.max(1 - frame.size.height),
            );
            let changed = selection.shape.sized(frame, FAR_SIDES, by, screens.whole());

            if screens.touches(changed) {
                selection.frame = Some(changed);
            }
        } else {
            selection.frame = Some(self.moved_on(frame, (across, down)));
        }
    }

    fn moved_on(&self, frame: Rect, by: (i32, i32)) -> Rect {
        let screens = &self.captured.screens;
        let further = |from: Rect| moved(from, by, screens.whole());
        let mut next = further(frame);

        while !screens.touches(next) {
            let after = further(next);

            if after == next {
                return frame;
            }

            next = after;
        }

        next
    }

    fn frames_by_keys(&self, selection: &mut Selection, area: Rect, desk: &mut Desk<Message>) {
        if self.is_adjusted {
            self.settle_on(selection, area, desk);
        } else {
            selection.frame = Some(area);
        }
    }

    fn is_resized(&self, selection: &mut Selection, resized: Resized) {
        let Some(frame) = selection.frame.filter(|_| selection.held.is_none()) else {
            return;
        };
        let screens = &self.captured.screens;

        let pixels = screens.size_of(frame);

        let on_the_desk = |told: f64, pixels: i32, length: i32| {
            let share = f64::from(length) / f64::from(pixels.max(1));

            (told * share).round().max(1.0) as i32
        };
        let shape = match resized {
            Resized::Shaped(shape) => selection.shape.turned_to(shape, frame),
            _ => selection.shape,
        };

        let (wide, tall) = match resized {
            Resized::Wide(told) => {
                let wide = on_the_desk(told, pixels.width, frame.size.width);

                (wide, shape.tall_for(wide).unwrap_or(frame.size.height))
            }

            Resized::Tall(told) => {
                let tall = on_the_desk(told, pixels.height, frame.size.height);

                (shape.wide_for(tall).unwrap_or(frame.size.width), tall)
            }

            Resized::Shaped(_) => (frame.size.width, frame.size.height),
        };

        let by = (wide - frame.size.width, tall - frame.size.height);
        let changed = shape.sized(frame, FAR_SIDES, by, screens.whole());

        selection.shape = shape;

        if screens.touches(changed) {
            selection.frame = Some(Rect {
                origin: if changed.size == frame.size {
                    frame.origin
                } else {
                    changed.origin
                },
                ..changed
            });
        }
    }

    fn puts_a_mark_down(&self, selection: &mut Selection) {
        if selection.drawing.is_put_down() {
            selection.drawing.settle();
            return;
        }

        let screens = &self.captured.screens;
        let seen = selection
            .frame
            .filter(|_| !selection.films && selection.held.is_none())
            .and_then(|frame| screens.area(screens.main_of(frame)?).shared_with(&frame));

        if let Some(seen) = seen {
            selection.drawing.puts_down(seen);
        }
    }

    fn chooses_the_next(
        &self,
        selection: &mut Selection,
        is_forward: bool,
        desk: &mut Desk<Message>,
    ) {
        if selection.held.is_some() {
            return;
        }

        if selection.frame.is_some() && selection.drawing.has_marks() {
            selection.drawing.chooses(is_forward);
            return;
        }

        let windows = &self.captured.windows;
        let Some(last) = windows.len().checked_sub(1) else {
            return;
        };
        let shown = selection
            .frame
            .and_then(|frame| windows.iter().position(|window| window.area == frame));

        let next = match shown {
            Some(at) if is_forward && at < last => at + 1,
            Some(at) if !is_forward && at > 0 => at - 1,
            _ if is_forward => 0,
            _ => last,
        };

        if selection.drawing.board.is_none() && !selection.is_opening {
            selection.raised = windows[next].panel.as_ref().map(|_| next);
        }

        self.frames_by_keys(selection, windows[next].area, desk);
    }

    fn told(&self, selection: &Selection) -> String {
        if selection.is_being_framed() || selection.led_on != Some(self.screen) {
            return String::new();
        }

        let screens = &self.captured.screens;

        if let Some((tool, area)) = selection.drawing.marked() {
            return steering::told_of_a_mark(tool, screens.seen_on(area).1);
        }

        let Some(frame) = selection.frame else {
            return String::new();
        };
        let size = steering::told_size(screens.size_of(frame));

        if let Some(window) = self.window_that_is_framed(selection) {
            let name = self
                .signs
                .of(&window.program)
                .map_or(window.program.as_str(), |sign| sign.name.as_str());

            return words::window_framed(name, size);
        }

        let touched = screens.touched(frame).count();

        if touched > 1 {
            return words::part_across(touched, size);
        }

        let (screen, Rect { origin, .. }) = screens.seen_on(frame);

        if screens.count() == 1 {
            let whole = steering::told_size(screens.get(screen).pixels);

            return words::part_at(origin.x, origin.y, size, whole);
        }

        words::part_on(
            origin.x,
            screens.count(),
            origin.y,
            screens.number_of(screen),
            size,
        )
    }

    fn hear(&self, selection: &mut Selection, message: Message, desk: &mut Desk<Message>) {
        if matches!(message, Message::Stroke(_)) {
            selection.is_at_the_bar = false;
        }

        match message {
            Message::Stroke(Stroke::Over { across, down }) => {
                selection.over = Some(self.at(across, down));
            }

            Message::LooksAtTheBar => {
                selection.is_at_the_bar = selection.held.is_none();
            }

            Message::Stroke(Stroke::Begins { across, down }) => {
                let at = self.at(across, down);

                selection.over = Some(at);
                self.begin_to_drag(selection, at);
            }

            Message::Stroke(Stroke::Goes { across, down }) => {
                let at = self.at(across, down);

                selection.over = Some(at);
                self.go(selection, at, desk);
            }

            Message::Stroke(Stroke::Ends) => self.end(selection, desk),

            Message::Opened(opened) => {
                selection.is_opening = false;
                selection.drawing.take(&opened);
            }

            Message::Changed => {}
            Message::Over => desk.close(),

            Message::Pick(tool) => {
                selection.drawing.pick(tool);

                if selection.rack.used(tool) {
                    (self.keeps)(selection.drawing.brush, selection.rack.recent());
                }
            }

            Message::Turn(turn) => {
                selection.drawing.change_the_brush(|brush| turn.make(brush));
                (self.keeps)(selection.drawing.brush, selection.rack.recent());
            }

            Message::Paint => selection.drawing.paint(),
            Message::Erase => selection.drawing.erase(),

            Message::Typed(Written { field, composing }) => {
                selection.drawing.write(field, composing);
            }

            Message::Written => selection.drawing.settle(),
            Message::Undo => selection.drawing.undo(),
            Message::Redo => selection.drawing.redo(),

            Message::Whole => self.settle_on(selection, self.area(), desk),

            Message::ThePointedScreen => {
                let screen = self.screen_pointed_at(selection);

                self.settle_on(selection, self.captured.screens.area(screen), desk);
            }

            Message::Everything => {
                self.settle_on(selection, self.captured.screens.everything(), desk);
            }

            Message::TheLast => {
                if let Some(last) = selection.last {
                    self.settle_on(selection, last, desk);
                }
            }

            Message::Move(across, down) => {
                self.steers(selection, (across, down), false, desk);
            }

            Message::Size(across, down) => {
                self.steers(selection, (across, down), true, desk);
            }

            Message::Draw => self.puts_a_mark_down(selection),
            Message::Next(is_forward) => self.chooses_the_next(selection, is_forward, desk),

            Message::Enter => {
                if selection.drawing.is_put_down() {
                    selection.drawing.settle();
                } else {
                    self.take(selection, How::AsUsual, desk);
                }
            }

            Message::WithThePointer(is_shown) => {
                if selection.frame.is_none() {
                    selection.has_the_pointer = is_shown;
                }
            }

            Message::Films(films) => {
                if films == selection.films {
                    return;
                }

                selection.films = films;
                selection.drawing.settle();
                selection.drawing.pick(Tool::Select);
            }

            Message::Wish(wishes) => selection.wishes = wishes,
            Message::Take(how) => self.take(selection, how, desk),

            Message::Again(delay) => {
                let again = Answer::Again {
                    delay,
                    films: selection.films,
                    has_the_pointer: selection.has_the_pointer,
                    screen: self.screen_pointed_at(selection),
                };

                self.say(Some(again), desk);
            }

            Message::OffersTheDelays => {
                let groups = list(self.delays())();

                desk.offer_as_a_submenu(groups);
            }

            Message::Resized(resized) => self.is_resized(selection, resized),
            Message::Nothing | Message::Heard(_) => {}
            Message::Leave => self.say(None, desk),
            Message::StepBack => self.step_back(selection, desk),
        }
    }

    fn delay_told(delay: u32) -> String {
        match delay {
            0 => words::no_delay().to_owned(),
            _ => words::delay_seconds(delay),
        }
    }

    fn delays(&self) -> Vec<Choice<Message>> {
        const DELAYS: [u32; 4] = [0, 3, 5, 10];

        let mut delays = DELAYS.to_vec();

        if !delays.contains(&self.delay) {
            delays.push(self.delay);
            delays.sort_unstable();
        }

        delays
            .into_iter()
            .map(|delay| {
                Choice::checked(
                    Self::delay_told(delay),
                    delay == self.delay,
                    Message::Again(delay),
                )
            })
            .collect()
    }

    fn first_bar(&self, selection: &Selection) -> Element<Message> {
        const BEFORE_THE_LINE: f32 = 6.0;

        let pages =
            [(words::picture(), false), (words::begin_the_film(), true)].map(|(name, films)| {
                Page {
                    text: name.to_owned(),
                    tone: Tone::Plain,
                    means: Message::Films(films),
                }
            });
        let worded = |icon, text, told, means| {
            Word {
                told,
                ..Word::of(icon, text, Some(means))
            }
            .element()
        };

        let everything = (self.captured.screens.count() > 1).then(|| {
            worded(
                Icon::Windows,
                words::all_screens(),
                format!("{}\tCtrl+Shift+A", words::every_screen_as_one_picture()),
                Message::Everything,
            )
        });
        let last = selection.last.map(|_| {
            worded(
                Icon::History,
                words::last_part(),
                format!("{}\tCtrl+R", words::the_part_taken_last()),
                Message::TheLast,
            )
        });
        let pointer = (self.captured.can_show_the_pointer() && !selection.films).then(|| {
            Word {
                is_chosen: selection.has_the_pointer,
                ..Word::sign(
                    Icon::Pointer,
                    16.0,
                    format!("{}\tP", words::film_the_pointer()),
                    Some(Message::WithThePointer(!selection.has_the_pointer)),
                )
            }
            .element()
        });

        let all = [
            Element::Choices(pages.into(), Some(usize::from(selection.films))),
            Element::blank(BEFORE_THE_LINE, 1.0),
            parting(),
            Element::blank(0.0, 1.0),
            worded(
                Icon::Screen,
                words::whole_screen(),
                String::new(),
                Message::Whole,
            ),
        ]
        .into_iter()
        .chain(everything)
        .chain(last)
        .chain([parting()])
        .chain(pointer)
        .chain([
            value(
                ("delay", words::take_again_later()),
                Some(Icon::Timer),
                Self::delay_told(self.delay),
                list(self.delays()),
            ),
            parting(),
            bar::leaving(Message::Leave),
        ])
        .collect();

        parts::top_bar(all)
    }

    fn answers_to_a_film(&self, selection: &Selection) -> Element<Message> {
        let wishes = selection.wishes;
        let records = if self.window_that_is_framed(selection).is_some() {
            words::record_this_window()
        } else {
            words::begin_the_film()
        };
        let [sound, microphone, pointer] = [
            (
                Icon::Loud,
                words::computer_audio(),
                words::film_the_sound(),
                wishes.has_the_sound,
                Films {
                    has_the_sound: !wishes.has_the_sound,
                    ..wishes
                },
            ),
            (
                Icon::Microphone,
                words::microphone(),
                words::film_the_microphone(),
                wishes.has_the_microphone,
                Films {
                    has_the_microphone: !wishes.has_the_microphone,
                    ..wishes
                },
            ),
            (
                Icon::Pointer,
                words::pointer(),
                words::film_the_pointer(),
                wishes.shows_the_pointer,
                Films {
                    shows_the_pointer: !wishes.shows_the_pointer,
                    ..wishes
                },
            ),
        ]
        .map(|(icon, text, told, is_chosen, turned)| {
            let level = (icon == Icon::Microphone && self.hearing.is_listening())
                .then(|| self.hearing.shown());

            Word {
                told: told.to_owned(),
                is_chosen,
                ..Word::of(icon, text, Some(Message::Wish(turned)))
            }
            .ended_with(level)
        });

        parts::bar(vec![
            sound,
            microphone,
            pointer,
            parting(),
            Word::sign(
                Icon::Camera,
                16.0,
                words::picture(),
                Some(Message::Films(false)),
            )
            .element(),
            bar::leaving(Message::Leave),
            Element::blank(2.0, 1.0),
            parts::main(
                Some(Icon::Film),
                (records, "Enter"),
                Some(Message::Take(How::AsUsual)),
            ),
        ])
    }

    fn tag(&self, selection: &Selection, frame: Rect) -> Element<Message> {
        const BESIDE: f32 = 9.0;
        const CARET: f32 = 9.0;

        let screens = &self.captured.screens;
        let touched = screens.touched(frame).count();
        let across = (touched > 1).then(|| Element::toned(words::screens_of(touched), Tone::Faint));
        let all = [Element::text(self.told_size(selection, frame))]
            .into_iter()
            .chain(across)
            .chain([parts::sign(Icon::Down, CARET, Tone::Faint)])
            .collect();

        let pressed = Element::from(Area {
            wide: Wide::Snug,
            around: (BESIDE, 0.0),
            least: placing::TAG,
            means: Some(Message::Nothing),
            told: Some(words::size_and_shape().to_owned()),
            ..Area::of("size", Element::apart(7, all))
        })
        .raises(size::LEAF);

        parts::tag_as_tall_as(placing::TAG, 0.0, pressed)
    }

    fn told_size(&self, selection: &Selection, part: Rect) -> String {
        let whole = self
            .raised(selection)
            .filter(|(window, _)| window.area == part)
            .map(|(_, alone)| alone.seen(selection.has_the_pointer).size);

        steering::told_size(whole.unwrap_or_else(|| self.captured.screens.size_of(part)))
    }

    fn screen_of_the_tools(&self, frame: Rect) -> Option<usize> {
        let screens = &self.captured.screens;
        let right = frame.right() as f32 - 0.5;

        [frame.bottom() as f32 - 0.5, frame.origin.y as f32 + 0.5]
            .into_iter()
            .find_map(|down| screens.holding(At::new(right, down)))
            .or_else(|| screens.main_of(frame))
    }

    fn offered(&self) -> Offered {
        Offered {
            usual: match self.afterwards {
                Afterwards::SaveAndCopy => (Icon::Check, words::save_and_copy()),
                Afterwards::Copy => (Icon::Copy, common::copy()),
                Afterwards::Save => (Icon::Save, common::save()),
                Afterwards::Edit => (Icon::Edit, words::open_in_the_editor()),
                Afterwards::Upload => (Icon::Upload, words::upload()),
            },
            copies: self.afterwards != Afterwards::Copy,
            saves: self.afterwards != Afterwards::Save,
            uploads: self.uploads && self.afterwards != Afterwards::Upload,
            opens_the_editor: self.afterwards != Afterwards::Edit,
            has_words: true,
        }
    }

    fn afloat(&self, selection: &Selection) -> Vec<Afloat<Message>> {
        if selection.is_being_framed() {
            return Vec::new();
        }

        let Some(frame) = selection.frame else {
            return self.afloat_at_first(selection);
        };

        if !self.is_adjusted {
            return Vec::new();
        }

        let mut all = Vec::new();

        if self.screen_of_the_tools(frame) == Some(self.screen) {
            all.extend(self.at_the_area(selection, frame));
        } else {
            self.bar_at.set(widgets::Rect::default());
            self.rail_at.set(widgets::Rect::default());
        }

        if let Some(options) = self.options_afloat(selection, frame) {
            all.push(options);
        }

        if self.shows_the_tag(frame) {
            let mine = self.area();

            all.push(Afloat {
                place: Rc::new(move |screen, size, measure| {
                    placing::of_the_tag(on_the_screen(frame, mine, screen), screen, size, measure)
                }),
                inner: self.tag(selection, frame),
            });
        }

        all
    }

    fn afloat_at_first(&self, selection: &Selection) -> Vec<Afloat<Message>> {
        const FROM_THE_TOP: f32 = 16.0;
        const BELOW_THE_BAR: f32 = 10.0;

        let (bar_at, hangs_at) = (Rc::clone(&self.bar_at), Rc::clone(&self.bar_at));

        let bar = Afloat {
            place: Rc::new(move |screen, (width, height), measure| {
                let left = (screen.x + (screen.width - width) / 2.0).round();
                let top = screen.y + measure.of(FROM_THE_TOP).round();

                bar_at.set(widgets::Rect::new(left, top, width, height));
                (left, top)
            }),
            inner: Element::LookedAt(
                Rc::new(|is_looked_at| {
                    if is_looked_at {
                        Message::LooksAtTheBar
                    } else {
                        Message::Nothing
                    }
                }),
                Box::new(self.first_bar(selection)),
            ),
        };
        let hint = self.hint(selection).map(|hint| Afloat {
            place: Rc::new(move |screen, (width, _), measure| {
                (
                    (screen.x + (screen.width - width) / 2.0).round(),
                    (hangs_at.get().bottom() + measure.of(BELOW_THE_BAR)).round(),
                )
            }),
            inner: parts::note(hint),
        });

        [bar].into_iter().chain(hint).collect()
    }

    fn at_the_area(&self, selection: &Selection, frame: Rect) -> Vec<Afloat<Message>> {
        let mine = self.area();
        let (rail_at, beside) = (Rc::clone(&self.rail_at), Rc::clone(&self.rail_at));
        let bar_at = Rc::clone(&self.bar_at);

        let rail = (!selection.films).then(|| Afloat {
            place: Rc::new(move |screen, size, measure| {
                let (left, top) =
                    placing::of_the_rail(on_the_screen(frame, mine, screen), screen, size, measure);

                rail_at.set(widgets::Rect::new(left, top, size.0, size.1));
                (left, top)
            }),
            inner: parts::rail(bar::tools(&selection.rack, &selection.drawing, true)),
        });

        if rail.is_none() {
            self.rail_at.set(widgets::Rect::default());
        }

        let answers = Afloat {
            place: Rc::new(move |screen, size, measure| {
                let (left, top) = placing::of_the_answers(
                    on_the_screen(frame, mine, screen),
                    beside.get(),
                    screen,
                    size,
                    measure,
                );

                bar_at.set(widgets::Rect::new(left, top, size.0, size.1));
                (left, top)
            }),
            inner: if selection.films {
                self.answers_to_a_film(selection)
            } else {
                let films = Word::sign(
                    Icon::Film,
                    17.0,
                    words::record_this_part(),
                    Some(Message::Films(true)),
                );

                parts::bar(bar::answers(self.offered(), Some(films.element())))
            },
        };

        rail.into_iter().chain([answers]).collect()
    }

    fn options_afloat(&self, selection: &Selection, frame: Rect) -> Option<Afloat<Message>> {
        let screens = &self.captured.screens;
        let mine = self.area();
        let mark = selection.drawing.chosen_area();

        if mark.is_none() && selection.drawing.has_chosen() || selection.films {
            return None;
        }

        let has_the_tools = self.screen_of_the_tools(frame) == Some(self.screen);
        let of_the_mark =
            mark.and_then(|mark| screens.main_of(between(mark.from.rounded(), mark.to.rounded())));

        let is_here = match of_the_mark {
            Some(screen) => screen == self.screen,
            None => has_the_tools,
        };

        if !is_here {
            return None;
        }

        let options = bar::options(&selection.rack, &selection.drawing, 20.0)?;
        let tool = bar::place_of_the_tool(&selection.rack, &selection.drawing);
        let (bar_at, rail_at) = (Rc::clone(&self.bar_at), Rc::clone(&self.rail_at));

        Some(Afloat {
            place: Rc::new(move |screen, size, measure| {
                let scene = Scene {
                    picture: mine,
                    on_the_screen: screen,
                };
                let part = on_the_screen(frame, mine, screen);
                let mark = mark.map(|mark| scene.area(mark));

                let at_the_tool = || {
                    placing::of_the_options_at_the_tool(
                        (rail_at.get(), tool),
                        (part, mark),
                        screen,
                        size,
                        measure,
                    )
                };

                has_the_tools
                    .then(at_the_tool)
                    .flatten()
                    .unwrap_or_else(|| {
                        placing::of_the_options(
                            mark.unwrap_or(part),
                            bar_at.get(),
                            screen,
                            size,
                            measure,
                        )
                    })
            }),
            inner: options.on_a_card(),
        })
    }

    fn hint(&self, selection: &Selection) -> Option<&'static str> {
        let is_told = selection.frame.is_none()
            && selection.held.is_none()
            && self.screen_pointed_at(selection) == self.screen;

        is_told.then(|| {
            if !self.captured.has_windows() {
                words::drag_for_a_part()
            } else if self.is_adjusted && !selection.films {
                words::drag_or_click_or_draw_first()
            } else {
                words::drag_or_click_a_window()
            }
        })
    }

    fn pixel_under_the_loupe(&self, selection: &Selection) -> Option<((f32, f32), (i32, i32))> {
        let is_choosing = matches!(
            selection.held,
            Some(Held::Draws { .. } | Held::Sizes { .. })
        ) || selection.frame.is_none() && selection.held.is_none();
        let at = selection
            .over
            .filter(|_| is_choosing && !selection.is_at_the_bar)?;

        if self.captured.screens.holding(at) != Some(self.screen) {
            return None;
        }

        let area = self.area();
        let Size { width, height } = self.captured.screens.get(self.screen).pixels;
        let share = (
            (at.x - area.origin.x as f32) / area.size.width.max(1) as f32,
            (at.y - area.origin.y as f32) / area.size.height.max(1) as f32,
        );

        Some((
            share,
            (
                ((share.0 * width as f32) as i32).clamp(0, width - 1),
                ((share.1 * height as f32) as i32).clamp(0, height - 1),
            ),
        ))
    }

    fn shows_the_tag(&self, frame: Rect) -> bool {
        let screens = &self.captured.screens;
        let corner = At::new(frame.origin.x as f32, frame.origin.y as f32);

        screens.holding(corner).or_else(|| screens.main_of(frame)) == Some(self.screen)
    }

    fn drawn(&self, selection: &Selection) -> Element<Message> {
        let picture = self
            .captured
            .picture(self.screen, selection.has_the_pointer)
            .clone();
        let mine = self.area();
        let screens = &self.captured.screens;
        let frame = selection.frame;

        let is_pointed_at_here =
            selection.over.and_then(|at| screens.holding(at)) == Some(self.screen);
        let pointed_at = self.under_the_pointer(selection).filter(|area| {
            frame.is_none() && (is_pointed_at_here || *area != mine && area.meets(&mine))
        });
        let has_a_window = self.window_under_the_pointer(selection).is_some();
        let sign = self
            .window_under_the_pointer(selection)
            .and_then(|window| self.signs.of(&window.program))
            .cloned();
        let edges = self
            .window_under_the_pointer(selection)
            .and_then(|window| window.panel.as_ref())
            .map(|panel| panel.edges.clone());
        let over = self.what_lies_over_the_window_pointed_at(selection);
        let raised = self
            .raised(selection)
            .filter(|(window, alone)| {
                alone.at.meets(&mine) && (frame.is_some() || window.panel.is_some())
            })
            .map(|(window, alone)| Raised {
                at: alone.at,
                picture: alone.seen(selection.has_the_pointer).clone(),
                dimmed_below: window
                    .area
                    .shared_with(&mine)
                    .filter(|_| frame.is_none_or(|frame| frame == window.area)),
            });
        let told = frame
            .or(pointed_at)
            .map(|part| self.told_size(selection, part));
        let is_being_framed = selection.is_being_framed();
        let has_the_tag = frame
            .filter(|_| is_being_framed || !self.is_adjusted)
            .is_some_and(|frame| self.shows_the_tag(frame));
        let has_handles = self.is_adjusted && !matches!(selection.held, Some(Held::Draws { .. }));
        let marked: Vec<_> = selection
            .drawing
            .board
            .as_ref()
            .map(|board| board.marked())
            .unwrap_or_default()
            .into_iter()
            .filter(|(area, _)| area.meets(&mine))
            .collect();
        let shown = selection.drawing.shown();
        let glass = self.pixel_under_the_loupe(selection);
        let shade = if frame.is_some() {
            LEFT_OUT
        } else {
            BESIDE_A_WINDOW
        };
        let kept_clear =
            (frame.is_none() && selection.held.is_none()).then(|| Rc::clone(&self.bar_at));

        Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(move |screen, on| {
                on.picture(screen, &picture);

                if let Some(raised) = &raised {
                    if let Some(below) = raised.dimmed_below {
                        dim(on_the_screen(below, mine, screen), shade, on);
                    }

                    on.picture(on_the_screen(raised.at, mine, screen), &raised.picture);
                }

                for (area, tile) in &marked {
                    on.picture(on_the_screen(*area, mine, screen), tile);
                }

                let told = told.as_deref().unwrap_or_default();

                match (frame, pointed_at) {
                    (Some(frame), _) => {
                        let part = on_the_screen(frame, mine, screen);
                        let scene = Scene {
                            picture: mine,
                            on_the_screen: screen,
                        };

                        draw_what_is_left_out(screen, part, shade, on);
                        draw_the_frame(part, on);
                        outline::draw(&shown, scene, on);

                        if has_handles {
                            draw_the_handles(part, on);
                        }

                        if has_the_tag {
                            draw_the_tag(part, screen, on, told);
                        }
                    }

                    (None, Some(window)) if window != mine || has_a_window => {
                        let part = on_the_screen(window, mine, screen);

                        draw_what_is_left_out(screen, part, shade, on);

                        match &edges {
                            Some(edges) => draw_a_lit_panel(edges, mine, screen, on),
                            None => draw_a_lit_window(part, on),
                        }

                        for over in &over {
                            draw_what_lies_over_it(*over, mine, (screen, &picture), on);
                        }

                        if is_pointed_at_here {
                            draw_the_name(part.shared_with(&screen), on, sign.as_ref(), told);
                        }
                    }

                    (None, _) => dim(screen, LEFT_OUT, on),
                }

                if let Some(((across, down), pixel)) = glass {
                    let pointer = (
                        screen.x + across * screen.width,
                        screen.y + down * screen.height,
                    );
                    let is_on_the_bar = kept_clear.as_ref().is_some_and(|bar| {
                        bar.get().inset(-on.of(24.0)).holds(pointer.0, pointer.1)
                    });

                    if !is_on_the_bar && let Some(glass) = Glass::over(&picture, pixel, pixel) {
                        loupe::draw(screen, on, glass, pointer);
                    }
                }
            }),
        })
        .stroked(Message::Stroke)
        .called(match frame {
            Some(_) => words::picture_of_the_screen(),
            None => words::nothing_chosen_yet(),
        })
        .spoken(self.told(selection))
    }
}

impl App for Taker {
    type Message = Message;

    fn title(&self) -> String {
        words::picture_of_the_screen().to_owned()
    }

    fn place(&self) -> Place {
        Place::Cover
    }

    fn pointer(&self) -> &'static str {
        let selection = self.selection.lock();

        match (selection.held, selection.over) {
            (Some(Held::Moves { .. }), _) => "grabbing",
            (Some(Held::Sizes { sides, .. }), _) => sides.shape(),
            (Some(_), _) | (None, None) => "crosshair",

            (None, Some(at)) => match selection.spot(at) {
                Spot::Inside if let Some(shape) = selection.drawing.pointer(at) => shape,
                Spot::Edge(sides) => selection.drawing.pointer(at).unwrap_or(sides.shape()),
                Spot::Inside if selection.drawing.brush.tool == Tool::Select => "grab",
                Spot::Outside if selection.drawing.brush.tool != Tool::Select => "default",
                Spot::Inside | Spot::Outside => "crosshair",
            },
        }
    }

    fn strokes_past_its_edges(&self) -> bool {
        true
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.others.lock().push((self.screen, desk.post()));

        let shared = Arc::clone(&self.selection);

        self.listens_while_it_is_shown(&shared.lock(), desk);
    }

    fn view(&self) -> Element<Message> {
        let mine = self.area();
        let scene = move |on_the_screen| Scene {
            picture: mine,
            on_the_screen,
        };
        let selection = self.selection.lock();

        outline::typed_on(
            &selection.drawing,
            self.drawn(&selection),
            scene,
            Message::Typed,
            Message::Written,
        )
        .under(self.afloat(&selection))
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        let selection = self.selection.lock();

        let frame = selection.frame.filter(|_| name == size::LEAF)?;
        let screens = &self.captured.screens;

        Some(size::leaf(
            (
                screens.size_of(frame),
                screens.size_of(screens.everything()),
            ),
            selection.shape,
            Message::Resized,
        ))
    }

    fn menu(&self) -> Vec<Vec<Entry<Message>>> {
        let selection = self.selection.lock();

        if selection.frame.is_none() || selection.is_being_framed() || !self.is_adjusted {
            return Vec::new();
        }

        let entry = |icon, text: &str, chord: &str, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: [chord.to_owned()]
                .into_iter()
                .filter(|chord| !chord.is_empty())
                .collect(),
            marked: None,
        };
        let later = entry(
            Icon::Timer,
            words::take_again_later(),
            Entry::<Message>::LEADS_ON,
            Message::OffersTheDelays,
        );
        let leaves = vec![entry(
            Icon::Close,
            words::take_nothing(),
            "escape",
            Message::Leave,
        )];

        if selection.films {
            let records = entry(
                Icon::Film,
                words::begin_the_film(),
                "enter",
                Message::Take(How::AsUsual),
            );

            return vec![vec![records, later], leaves];
        }

        let uploads = self.uploads.then(|| {
            entry(
                Icon::Upload,
                words::upload(),
                "ctrl+u",
                Message::Take(How::Upload),
            )
        });
        let chosen = selection.drawing.has_chosen().then(|| {
            vec![entry(
                Icon::Trash,
                words::remove_it(),
                "delete",
                Message::Erase,
            )]
        });

        [vec![
            entry(
                Icon::Copy,
                common::copy(),
                "ctrl+c",
                Message::Take(How::Copy),
            ),
            entry(
                Icon::SaveAs,
                words::save_as_more(),
                "ctrl+shift+s",
                Message::Take(How::SaveAs),
            ),
            entry(
                Icon::Pencil,
                words::open_in_the_editor(),
                "ctrl+e",
                Message::Take(How::Edit),
            ),
        ]
        .into_iter()
        .chain(uploads)
        .collect()]
        .into_iter()
        .chain([vec![
            entry(
                Icon::Film,
                words::record_this_part(),
                "",
                Message::Films(true),
            ),
            later,
        ]])
        .chain(chosen)
        .chain([leaves])
        .collect()
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: widgets::Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let Input::Held(held) = input else {
            return Heeded::Not;
        };
        let shared = Arc::clone(&self.selection);
        let mut selection = shared.lock();

        let before = self.sight(&selection);

        if selection.drawing.hold(held.has(Modifiers::SHIFT), || {
            desk.post().send(Message::Paint)
        }) && let Some(at) = selection
            .over
            .filter(|_| matches!(selection.held, Some(Held::Draws { .. })))
        {
            self.go(&mut selection, at, desk);
        }

        self.tell_of_a_change(before, self.sight(&selection), false);
        Heeded::Anew
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        if let Message::Heard(peak) = message {
            self.hearing.hears(peak);
            return;
        }

        if matches!(message, Message::Changed) {
            let shared = Arc::clone(&self.selection);

            self.listens_while_it_is_shown(&shared.lock(), desk);
            return;
        }

        let is_a_motion = matches!(
            message,
            Message::Stroke(Stroke::Over { .. } | Stroke::Goes { .. })
        );
        let shared = Arc::clone(&self.selection);
        let mut selection = shared.lock();

        let before = self.sight(&selection);

        if !is_a_motion && !matches!(message, Message::Paint | Message::Opened(_)) {
            selection.led_on = Some(self.screen);
        }

        self.hear(&mut selection, message, desk);
        self.listens_while_it_is_shown(&selection, desk);
        self.tell_of_a_change(before, self.sight(&selection), is_a_motion);
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.say(None, desk);
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let plain = |key| Chord::new(Modifiers::NONE, key);
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let both = |key| Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key);
        let new = Command::new;
        let selection = self.selection.lock();

        let mut commands = vec![
            new(
                Icon::Close,
                words::back_or_take_nothing(),
                Message::StepBack,
            )
            .on(plain(Key::Escape)),
            new(Icon::Check, words::take_it(), Message::Enter).on(plain(Key::Enter)),
        ];

        if selection.drawing.writing.is_none() {
            commands.extend(steering::arrows(Message::Move, Message::Size));
            commands.extend(steering::choosing(Message::Next));
        }

        let can_turn_the_pointer =
            self.captured.can_show_the_pointer() && !selection.films && selection.frame.is_none();

        if can_turn_the_pointer {
            commands.push(
                new(
                    Icon::Pointer,
                    words::film_the_pointer(),
                    Message::WithThePointer(!selection.has_the_pointer),
                )
                .on(plain(Key::Letter('p'))),
            );
        }

        if !self.is_adjusted {
            return commands;
        }

        if selection.last.is_some() && selection.frame.is_none() {
            commands.push(
                new(
                    Icon::History,
                    words::the_part_taken_last(),
                    Message::TheLast,
                )
                .on(control(Key::Letter('r'))),
            );
        }

        if selection.films {
            return commands;
        }

        commands.extend([
            new(Icon::Copy, common::copy(), Message::Take(How::Copy)).on(control(Key::Letter('c'))),
            new(Icon::Save, common::save(), Message::Take(How::Save)).on(control(Key::Letter('s'))),
            new(Icon::SaveAs, words::save_as(), Message::Take(How::SaveAs))
                .on(both(Key::Letter('s'))),
            new(
                Icon::Edit,
                words::open_in_the_editor(),
                Message::Take(How::Edit),
            )
            .on(control(Key::Letter('e'))),
        ]);

        if self.uploads {
            commands.push(
                new(Icon::Upload, words::upload(), Message::Take(How::Upload))
                    .on(control(Key::Letter('u'))),
            );
        }

        commands.extend([
            new(
                Icon::Maximize,
                words::the_whole_screen(),
                Message::ThePointedScreen,
            )
            .on(control(Key::Letter('a'))),
            new(Icon::Undo, common::undo(), Message::Undo).on(control(Key::Letter('z'))),
            new(Icon::Redo, common::redo(), Message::Redo).on(both(Key::Letter('z'))),
        ]);

        if self.captured.screens.count() > 1 {
            commands.push(
                new(
                    Icon::Windows,
                    words::every_screen_as_one_picture(),
                    Message::Everything,
                )
                .on(both(Key::Letter('a'))),
            );
        }

        if selection.drawing.has_chosen() {
            commands.extend([
                new(Icon::Trash, words::remove_chosen(), Message::Erase).on(plain(Key::Delete)),
                new(Icon::Trash, words::remove_it(), Message::Erase).on(plain(Key::Backspace)),
            ]);
        }

        if selection.drawing.writing.is_some() {
            return commands;
        }

        if selection.frame.is_some() {
            for tool in selection
                .rack
                .groups(selection.drawing.brush.tool)
                .into_iter()
                .flat_map(|group| group.members)
            {
                let (icon, name, key) = tools::told(tool);

                commands.push(new(icon, name, Message::Pick(tool)).on(plain(Key::Letter(key))));
            }

            if selection.drawing.brush.tool != Tool::Select {
                commands.push(steering::putting_down(Message::Draw));
            }
        }

        commands
    }
}

fn on_the_screen(part: Rect, of: Rect, screen: widgets::Rect) -> widgets::Rect {
    let across = |at: i32| {
        let along = (at - of.origin.x) as f32 * screen.width / of.size.width.max(1) as f32;

        (screen.x + along).round()
    };
    let down = |at: i32| {
        let along = (at - of.origin.y) as f32 * screen.height / of.size.height.max(1) as f32;

        (screen.y + along).round()
    };

    let (left, top) = (across(part.origin.x), down(part.origin.y));

    widgets::Rect::new(
        left,
        top,
        across(part.right()) - left,
        down(part.bottom()) - top,
    )
}

fn dim(part: widgets::Rect, shade: f32, on: &mut Sketch<'_>) {
    dim_a_rounded(part, shade, 0.0, on);
}

fn dim_a_rounded(part: widgets::Rect, shade: f32, radius: f32, on: &mut Sketch<'_>) {
    const NIGHT: Rgb = Rgb::new(6, 6, 10);

    on.faded(part, NIGHT, shade, radius);
}

fn rounded_on_the_screen(
    (edge, corner): (Rect, f32),
    of: Rect,
    screen: widgets::Rect,
) -> (widgets::Rect, f32) {
    let share = screen.width / of.size.width.max(1) as f32;

    (on_the_screen(edge, of, screen), corner * share)
}

fn draw_what_lies_over_it(
    over: (Rect, f32),
    mine: Rect,
    (screen, picture): (widgets::Rect, &Picture),
    on: &mut Sketch<'_>,
) {
    let (part, radius) = rounded_on_the_screen(over, mine, screen);
    let outer = on.clip_within(part);

    on.picture(screen, picture);
    on.clip_to(outer);
    dim_a_rounded(part, BESIDE_A_WINDOW, radius, on);
}

fn draw_a_lit_panel(edges: &[(Rect, f32)], mine: Rect, screen: widgets::Rect, on: &mut Sketch<'_>) {
    for edge in edges {
        let (part, radius) = rounded_on_the_screen(*edge, mine, screen);

        light_up(part, radius, on);
    }
}

fn draw_what_is_left_out(
    screen: widgets::Rect,
    part: widgets::Rect,
    shade: f32,
    on: &mut Sketch<'_>,
) {
    let part = part.shared_with(&screen);

    if part.width <= 0.0 || part.height <= 0.0 {
        dim(screen, shade, on);
        return;
    }

    for left_out in [
        widgets::Rect::new(screen.x, screen.y, screen.width, part.y - screen.y),
        widgets::Rect::new(
            screen.x,
            part.bottom(),
            screen.width,
            screen.bottom() - part.bottom(),
        ),
        widgets::Rect::new(screen.x, part.y, part.x - screen.x, part.height),
        widgets::Rect::new(
            part.right(),
            part.y,
            screen.right() - part.right(),
            part.height,
        ),
    ] {
        if left_out.width > 0.0 && left_out.height > 0.0 {
            dim(left_out, shade, on);
        }
    }
}

fn draw_the_frame(part: widgets::Rect, on: &mut Sketch<'_>) {
    let accent = on.wear.accent;
    let width = on.of(2.0).round().max(1.0);

    on.border(part.inset(-width), accent, 0.0, width);
}

fn draw_a_lit_window(part: widgets::Rect, on: &mut Sketch<'_>) {
    light_up(part, on.of(CORNER_OF_A_WINDOW), on);
}

fn light_up(part: widgets::Rect, radius: f32, on: &mut Sketch<'_>) {
    let accent = on.wear.accent;
    let width = on.of(3.0).round().max(1.0);

    on.border(part.inset(-width), accent, radius + width, width);
}

fn draw_the_name(part: widgets::Rect, on: &mut Sketch<'_>, sign: Option<&Sign>, told: &str) {
    const ASIDE: f32 = 9.0;
    const AWAY: f32 = 14.0;
    const ICON: f32 = 16.0;
    const APART: f32 = 7.0;

    let wear = *on.wear;
    let apart = on.of(APART);
    let icon = sign.and_then(|sign| sign.icon.as_ref());
    let name = sign.map_or("", |sign| sign.name.as_str());

    let icon_wide = icon.map_or(0.0, |_| on.of(ICON) + apart);
    let name_wide = if name.is_empty() {
        0.0
    } else {
        on.measure.width_of(name).ceil() + apart
    };

    let (wide, tall) = (
        (icon_wide + name_wide + on.measure.width_of(told) + on.of(2.0 * ASIDE)).ceil(),
        on.of(placing::TAG)
            .max(on.measure.letters(widgets::Size::Plain).height)
            .round(),
    );
    let away = on.of(AWAY);

    if wide + 2.0 * away > part.width || tall + 2.0 * away > part.height {
        return;
    }

    let at = widgets::Rect::new(part.x + away, part.bottom() - away - tall, wide, tall);

    on.card(at, wear.ground, on.of(7.0));

    let within = widgets::Rect {
        x: at.x + on.of(ASIDE),
        width: wide - on.of(2.0 * ASIDE),
        ..at
    };
    let named = widgets::Rect {
        x: within.x + icon_wide,
        width: name_wide,
        ..within
    };

    let sized = widgets::Rect {
        x: named.right(),
        width: within.right() - named.right(),
        ..within
    };
    let quiet = if name.is_empty() {
        wear.text
    } else {
        wear.faint
    };

    if let Some(icon) = icon {
        let side = on.of(ICON);

        on.picture_amid(
            widgets::Rect {
                width: side,
                ..within
            },
            side,
            icon,
        );
    }

    on.left(named, name, Ink::of(wear.text, wear.ground));
    on.left(sized, told, Ink::of(quiet, wear.ground));
}

fn draw_the_handles(part: widgets::Rect, on: &mut Sketch<'_>) {
    const RADIUS: f32 = 5.5;
    const LEAST_FOR_THE_MIDDLE: f32 = 40.0;

    let middles = [
        (part.x + part.width / 2.0, part.width, true),
        (part.y + part.height / 2.0, part.height, false),
    ];
    let mut at = vec![
        (part.x, part.y),
        (part.right(), part.y),
        (part.x, part.bottom()),
        (part.right(), part.bottom()),
    ];

    for (middle, length, is_across) in middles {
        if length < on.of(LEAST_FOR_THE_MIDDLE) {
            continue;
        }

        at.extend(if is_across {
            [(middle, part.y), (middle, part.bottom())]
        } else {
            [(part.x, middle), (part.right(), middle)]
        });
    }

    for handle in at {
        outline::handle(handle, RADIUS, on);
    }
}

fn draw_the_tag(part: widgets::Rect, screen: widgets::Rect, on: &mut Sketch<'_>, text: &str) {
    const ASIDE: f32 = 9.0;

    let wear = *on.wear;
    let width = (on.measure.width_of(text) + on.of(2.0 * ASIDE)).ceil();
    let height = on
        .of(placing::TAG)
        .max(on.measure.letters(widgets::Size::Plain).height)
        .round();

    let (left, top) = placing::of_the_tag(part, screen, (width, height), on.measure);

    let at = widgets::Rect::new(left, top, width, height);

    on.card(at, wear.ground, on.of(7.0));
    on.middle(at, text, Ink::of(wear.text, wear.ground));
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            mpsc::{Receiver, Sender, channel},
        },
        time::Duration,
    };

    use parking_lot::Mutex;
    use vde_core::{Chord, Key, Modifiers, Pixels, Point, Rect, Size};
    use vde_toolkit::{
        App, Desk, Element, Heeded, Input, Stroke,
        config::{Films, Pictures},
        wayland::SeenPiece,
        widgets::{self, Measure},
    };

    use super::{Answer, Captured, How, Message, Others, Resized, Selection, Shared, Take, Taker};
    use crate::{
        alone::Alone,
        board::tests::striped,
        marks::{At, Tool},
        part::{Lit, Panel, Share},
        screens::{Screens, Seen},
        size::Shape,
    };

    const SIZE: Size = Size {
        width: 400,
        height: 200,
    };
    const WINDOW: Rect = Rect::new(100, 50, 200, 100);
    const GREEN: [u8; 4] = [10, 200, 30, 255];
    const BLUE: [u8; 4] = [220, 40, 10, 255];
    const MENU: Rect = Rect::new(120, 70, 60, 100);
    const BESIDE: Rect = Rect::new(400, 60, 300, 140);

    struct Screen {
        taker: Taker,
        desk: Desk<Message>,
    }

    fn captured(sizes: &[Rect]) -> Arc<Captured> {
        captured_with(sizes, None)
    }

    fn captured_with(sizes: &[Rect], alone: Option<Alone>) -> Arc<Captured> {
        let seen: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(place, area)| Seen {
                name: format!("DP-{}", place + 1),
                at: *area,
                pixels: area.size,
            })
            .collect();
        let window = Lit {
            share: Share {
                left: 0.25,
                top: 0.25,
                right: 0.75,
                bottom: 0.75,
            },
            program: String::new(),
            identifier: "vde-3-7".to_owned(),
            is_active: true,
            alone,
            panel: None,
        };
        let pictures = sizes.iter().map(|area| striped(area.size).into()).collect();

        Arc::new(Captured::of(
            Screens::laid_out(&seen),
            pictures,
            &[vec![window]],
        ))
    }

    fn two_screens(pictures: &Pictures) -> ([Screen; 2], Receiver<Option<Answer>>) {
        let captured = captured(&[Rect::new(0, 0, 400, 200), BESIDE]);
        let selection = Shared::new(Mutex::new(Selection::new(pictures)));
        let (says, said) = channel();
        let others = Others::default();

        let screens = [0, 1].map(|place| {
            let mut screen = Screen {
                taker: Taker::over(
                    (place, Arc::clone(&captured)),
                    Arc::clone(&selection),
                    pictures,
                    Sender::clone(&says),
                    Arc::clone(&others),
                ),
                desk: Desk::default(),
            };

            screen.taker.begin(&mut screen.desk);
            screen
        });

        (screens, said)
    }

    fn taker(pictures: &Pictures) -> (Taker, Receiver<Option<Answer>>) {
        taker_over(
            captured(&[Rect::new(0, 0, SIZE.width, SIZE.height)]),
            pictures,
        )
    }

    fn covered_window(origin: Point, size: Size) -> Alone {
        let pixels = Pixels {
            size,
            bytes: GREEN.repeat((size.width * size.height) as usize),
        };

        Alone::of(pixels, origin, None)
    }

    fn menu_over_the_window(of: Option<&str>) -> Arc<Captured> {
        let screen = Rect::new(0, 0, SIZE.width, SIZE.height);
        let seen = Seen {
            name: "DP-1".to_owned(),
            at: screen,
            pixels: SIZE,
        };
        let size = MENU.size;
        let mut menu = Pixels {
            size,
            bytes: BLUE.repeat((size.width * size.height) as usize),
        };

        menu.bytes[..4].fill(0);

        let share = |area: Rect| Share {
            left: area.origin.x as f32 / SIZE.width as f32,
            top: area.origin.y as f32 / SIZE.height as f32,
            right: area.right() as f32 / SIZE.width as f32,
            bottom: area.bottom() as f32 / SIZE.height as f32,
        };
        let menu = Lit {
            share: share(MENU),
            program: String::new(),
            identifier: String::new(),
            is_active: false,
            alone: Some(Alone::of(menu, MENU.origin, None)),
            panel: Some(Panel {
                of: of.map(str::to_owned),
                edges: vec![SeenPiece {
                    area: MENU,
                    corner: 1,
                }],
            }),
        };
        let window = Lit {
            share: share(WINDOW),
            program: String::new(),
            identifier: "vde-3-7".to_owned(),
            is_active: true,
            alone: Some(covered_window(WINDOW.origin, WINDOW.size)),
            panel: None,
        };

        Arc::new(Captured::of(
            Screens::laid_out(&[seen]),
            vec![striped(SIZE).into()],
            &[vec![menu, window]],
        ))
    }

    fn pointed(taker: &mut Taker, at: (f32, f32)) {
        let (across, down) = share_of(taker, at);

        told(taker, [Message::Stroke(Stroke::Over { across, down })]);
    }

    fn above(taker: &Taker) -> Vec<Rect> {
        taker
            .what_lies_over_the_window_pointed_at(&taker.selection.lock())
            .into_iter()
            .map(|(area, _)| area)
            .collect()
    }

    fn taker_over_a_covered_window(
        pictures: &Pictures,
        alone: Alone,
    ) -> (Taker, Receiver<Option<Answer>>) {
        let screen = Rect::new(0, 0, SIZE.width, SIZE.height);

        taker_over(captured_with(&[screen], Some(alone)), pictures)
    }

    fn holds_shift(taker: &mut Taker, is_held: bool) {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let held = if is_held {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };

        let _ = taker.hears(
            Input::Held(held),
            widgets::Rect::default(),
            &measure,
            &mut Desk::default(),
        );
    }

    fn clicked_with_shift(taker: &mut Taker, at: (f32, f32)) {
        holds_shift(taker, true);
        dragged(taker, at, at);
        holds_shift(taker, false);
    }

    fn taker_over(
        captured: Arc<Captured>,
        pictures: &Pictures,
    ) -> (Taker, Receiver<Option<Answer>>) {
        let (says, said) = channel();
        let taker = Taker::over(
            (0, captured),
            Shared::new(Mutex::new(Selection::new(pictures))),
            pictures,
            says,
            Others::default(),
        );

        (taker, said)
    }

    fn framed(taker: &Taker) -> Option<Rect> {
        taker.selection.lock().frame
    }

    fn taken(said: &Receiver<Option<Answer>>) -> Take {
        match said.try_recv() {
            Ok(Some(Answer::Take(take))) => take,
            other => panic!("nothing was taken: {other:?}"),
        }
    }

    fn told(taker: &mut Taker, messages: impl IntoIterator<Item = Message>) {
        let mut desk = Desk::default();

        for message in messages {
            taker.update(message, &mut desk);
        }
    }

    fn share_of(taker: &Taker, (x, y): (f32, f32)) -> (f32, f32) {
        let area = taker.area();

        (
            (x - area.origin.x as f32) / area.size.width as f32,
            (y - area.origin.y as f32) / area.size.height as f32,
        )
    }

    fn dragged(taker: &mut Taker, from: (f32, f32), to: (f32, f32)) {
        let (across, down) = share_of(taker, from);
        let (to_across, to_down) = share_of(taker, to);

        told(
            taker,
            [
                Stroke::Begins { across, down },
                Stroke::Goes {
                    across: to_across,
                    down: to_down,
                },
                Stroke::Ends,
            ]
            .map(Message::Stroke),
        );
    }

    fn opened(taker: &mut Taker) {
        let opened = Arc::new({
            let raised = taker.selection.lock().raised;

            taker.captured.opened(false, raised)
        });

        told(taker, [Message::Opened(opened)]);
    }

    fn floating(taker: &Taker) -> usize {
        fn count(element: &Element<Message>) -> usize {
            match element {
                Element::Afloat(_, afloat) => afloat.len(),
                Element::Lettered(_, inner) => count(inner),
                _ => 0,
            }
        }

        count(&taker.view())
    }

    fn heard(screen: &mut Screen) -> usize {
        std::iter::from_fn(|| screen.desk.next_posted(Duration::ZERO)).count()
    }

    #[test]
    fn what_is_dragged_over_stays_until_it_is_taken_and_can_be_moved_and_sized() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (20.0, 20.0), (120.0, 80.0));

        assert_eq!(framed(&taker), Some(Rect::new(20, 20, 100, 60)));

        dragged(&mut taker, (70.0, 50.0), (80.0, 60.0));

        assert_eq!(framed(&taker), Some(Rect::new(30, 30, 100, 60)));

        dragged(&mut taker, (130.0, 90.0), (150.0, 100.0));

        assert_eq!(framed(&taker), Some(Rect::new(30, 30, 120, 70)));

        told(&mut taker, [Message::Move(-1, 0), Message::Size(1, 0)]);

        assert_eq!(framed(&taker), Some(Rect::new(29, 30, 121, 70)));
        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::Take(How::AsUsual)]);

        let take = taken(&said);

        assert_eq!(take.area, Rect::new(29, 30, 121, 70));
        assert!(take.marked.is_none());
    }

    #[test]
    fn a_part_is_dragged_moved_and_sized_across_the_screens_from_the_one_that_was_pressed() {
        let ([mut left, mut right], said) = two_screens(&Pictures::default());

        dragged(&mut left.taker, (300.0, 100.0), (500.0, 180.0));

        assert_eq!(framed(&right.taker), Some(Rect::new(300, 100, 200, 80)));

        dragged(&mut right.taker, (450.0, 140.0), (350.0, 120.0));

        assert_eq!(framed(&left.taker), Some(Rect::new(200, 80, 200, 80)));

        dragged(&mut left.taker, (400.0, 120.0), (600.0, 120.0));

        assert_eq!(framed(&left.taker), Some(Rect::new(200, 80, 400, 80)));

        told(&mut right.taker, [Message::Move(1000, 1000)]);

        assert_eq!(framed(&left.taker), Some(Rect::new(300, 120, 400, 80)));

        told(&mut left.taker, [Message::Take(How::Copy)]);

        assert_eq!(taken(&said).area, Rect::new(300, 120, 400, 80));
    }

    #[test]
    fn the_keys_of_any_screen_take_what_was_chosen_and_else_the_screen_of_the_pointer() {
        let ([mut left, mut right], said) = two_screens(&Pictures::default());

        dragged(&mut left.taker, (20.0, 20.0), (120.0, 80.0));
        told(&mut right.taker, [Message::Take(How::Copy)]);

        let take = taken(&said);

        assert_eq!(take.area, Rect::new(20, 20, 100, 60));
        assert_eq!(take.how, How::Copy);

        left.taker.selection.lock().frame = None;
        told(
            &mut right.taker,
            [Message::Stroke(Stroke::Over {
                across: 0.5,
                down: 0.5,
            })],
        );
        told(&mut left.taker, [Message::Take(How::AsUsual)]);

        assert_eq!(taken(&said).area, BESIDE);
    }

    #[test]
    fn the_tools_are_on_the_screen_of_the_right_edge_and_the_size_on_that_of_the_first_corner() {
        let ([mut left, right], _said) = two_screens(&Pictures::default());

        assert_eq!((floating(&left.taker), floating(&right.taker)), (2, 2));

        dragged(&mut left.taker, (350.0, 100.0), (600.0, 180.0));

        assert_eq!((floating(&left.taker), floating(&right.taker)), (1, 2));

        told(&mut left.taker, [Message::Move(-200, 0)]);

        assert_eq!((floating(&left.taker), floating(&right.taker)), (3, 0));
    }

    #[test]
    fn the_size_that_is_typed_and_the_shape_that_is_chosen_are_those_of_the_area() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (40.0, 20.0), (140.0, 120.0));
        told(
            &mut taker,
            [
                Message::Resized(Resized::Wide(160.0)),
                Message::Resized(Resized::Tall(90.0)),
            ],
        );

        assert_eq!(framed(&taker), Some(Rect::new(40, 20, 160, 90)));

        told(
            &mut taker,
            [Message::Resized(Resized::Shaped(Shape::Square))],
        );

        assert_eq!(framed(&taker), Some(Rect::new(40, 20, 160, 160)));

        dragged(&mut taker, (200.0, 180.0), (160.0, 140.0));

        assert_eq!(framed(&taker), Some(Rect::new(40, 20, 120, 120)));

        told(&mut taker, [Message::Resized(Resized::Wide(5000.0))]);

        assert_eq!(framed(&taker), Some(Rect::new(40, 20, 180, 180)));

        told(&mut taker, [Message::Take(How::AsUsual)]);

        assert_eq!(taken(&said).area, Rect::new(40, 20, 180, 180));
    }

    #[test]
    fn nothing_is_lit_or_enlarged_while_the_bar_is_pointed_at() {
        let (mut taker, _said) = taker(&Pictures::default());

        told(
            &mut taker,
            [Message::Stroke(Stroke::Over {
                across: 0.5,
                down: 0.5,
            })],
        );

        let is_enlarged = |taker: &Taker| {
            taker
                .pixel_under_the_loupe(&taker.selection.lock())
                .is_some()
        };

        assert!(is_enlarged(&taker));

        told(&mut taker, [Message::LooksAtTheBar]);

        assert!(!is_enlarged(&taker));
        assert_eq!(taker.under_the_pointer(&taker.selection.lock()), None);
        assert!(taker.selection.lock().over.is_some());
    }

    #[test]
    fn a_right_click_offers_what_can_be_done_with_the_area_once_there_is_one() {
        let (mut taker, _said) = taker(&Pictures::default());

        assert!(taker.menu().is_empty());

        dragged(&mut taker, (40.0, 20.0), (140.0, 120.0));

        let offered = |taker: &Taker| -> Vec<String> {
            taker
                .menu()
                .into_iter()
                .flatten()
                .map(|entry| entry.text)
                .collect()
        };

        assert_eq!(
            offered(&taker),
            [
                "Copy",
                "Save as…",
                "Open in editor",
                "Record this area",
                "Retake with delay",
                "Cancel"
            ]
        );

        told(&mut taker, [Message::Films(true)]);

        assert_eq!(offered(&taker), ["Record", "Retake with delay", "Cancel"]);
    }

    #[test]
    fn the_whole_screen_is_that_of_the_button_that_was_pressed_and_for_a_key_that_of_the_pointer() {
        let ([mut left, mut right], _said) = two_screens(&Pictures::default());

        told(
            &mut right.taker,
            [Message::Stroke(Stroke::Over {
                across: 0.5,
                down: 0.5,
            })],
        );
        told(&mut left.taker, [Message::Whole]);

        assert_eq!(framed(&left.taker), Some(Rect::new(0, 0, 400, 200)));

        told(&mut left.taker, [Message::ThePointedScreen]);

        assert_eq!(framed(&left.taker), Some(BESIDE));
    }

    #[test]
    fn every_screen_is_taken_as_one_where_there_are_several() {
        let ([mut left, _right], said) = two_screens(&Pictures {
            is_adjusted: false,
            ..Pictures::default()
        });

        told(&mut left.taker, [Message::Everything]);

        assert_eq!(taken(&said).area, Rect::new(0, 0, 700, 200));

        let (alone, _said) = taker(&Pictures::default());
        let keys = |taker: &Taker| {
            let both = Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('a'));

            taker
                .commands()
                .iter()
                .any(|command| command.chord == Some(both))
        };

        let ([left, _right], _said) = two_screens(&Pictures::default());

        assert!(keys(&left.taker));
        assert!(!keys(&alone));
    }

    #[test]
    fn a_screen_is_told_only_of_what_it_shows_while_a_part_is_dragged() {
        let ([mut left, mut right], _said) = two_screens(&Pictures::default());
        let at = |across, down| Message::Stroke(Stroke::Goes { across, down });

        told(
            &mut left.taker,
            [
                Message::Stroke(Stroke::Begins {
                    across: 0.1,
                    down: 0.1,
                }),
                at(0.3, 0.3),
            ],
        );
        heard(&mut right);
        told(&mut left.taker, [at(0.4, 0.4), at(0.5, 0.5)]);

        assert_eq!(heard(&mut right), 0);

        told(&mut left.taker, [at(1.2, 0.5)]);

        assert_eq!(heard(&mut right), 1);

        told(&mut left.taker, [at(0.5, 0.5)]);

        assert_eq!(heard(&mut right), 1);
        assert_eq!(heard(&mut left), 0);
    }

    #[test]
    fn a_click_takes_the_window_at_once_and_beside_every_window_the_screen() {
        let whole = Rect::new(0, 0, 400, 200);

        for (at, area) in [((150.0, 100.0), WINDOW), ((10.0, 10.0), whole)] {
            let (mut taker, said) = taker(&Pictures::default());

            dragged(&mut taker, at, (at.0 + 1.0, at.1));

            let take = taken(&said);

            assert_eq!(take.area, area);
            assert_eq!(take.how, How::AsUsual);
            assert!(take.marked.is_none());
        }
    }

    #[test]
    fn a_click_with_shift_marks_the_window_and_one_beside_it_changes_nothing() {
        let (mut taker, said) = taker(&Pictures::default());

        clicked_with_shift(&mut taker, (150.0, 100.0));

        assert_eq!(framed(&taker), Some(WINDOW));

        dragged(&mut taker, (10.0, 10.0), (11.0, 10.0));

        assert_eq!(framed(&taker), Some(WINDOW));
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn a_click_marks_the_window_that_is_to_be_recorded() {
        let (mut taker, said) = taker(&Pictures::default());

        told(&mut taker, [Message::Films(true)]);
        dragged(&mut taker, (150.0, 100.0), (150.0, 100.0));

        assert_eq!(framed(&taker), Some(WINDOW));
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn the_window_that_is_clicked_is_taken_alone_with_what_is_covered_or_off_the_screen() {
        let size = Size {
            width: 300,
            height: 100,
        };
        let window = covered_window(Point { x: 200, y: 50 }, size);
        let (mut taker, said) = taker_over_a_covered_window(&Pictures::default(), window);

        dragged(&mut taker, (390.0, 60.0), (390.0, 60.0));

        let take = taken(&said);
        let pixels = take.alone.unwrap().taken(false, None);

        assert_eq!(take.area, Rect::new(200, 50, 200, 100));
        assert_eq!(pixels.size, size);
        assert!(
            pixels
                .bytes
                .as_chunks::<4>()
                .0
                .iter()
                .all(|dot| *dot == GREEN)
        );
    }

    #[test]
    fn a_menu_that_is_clicked_is_taken_in_its_own_shape_and_not_the_window_behind_it() {
        let (mut taker, said) = taker_over(menu_over_the_window(None), &Pictures::default());

        dragged(&mut taker, (150.0, 100.0), (150.0, 100.0));

        let take = taken(&said);
        let pixels = take.alone.unwrap().taken(false, None);

        assert_eq!(take.area, MENU);
        assert_eq!(take.window, None);
        assert_eq!(pixels.size, MENU.size);
        assert_eq!(pixels.bytes[..4], [0; 4]);
        assert_eq!(pixels.bytes[4..8], BLUE);
    }

    #[test]
    fn beside_the_round_corner_of_a_menu_the_window_behind_it_is_pointed_at() {
        let (mut taker, said) = taker_over(menu_over_the_window(None), &Pictures::default());

        dragged(&mut taker, (120.2, 70.2), (120.2, 70.2));

        let take = taken(&said);

        assert_eq!(take.area, WINDOW);
        assert_eq!(take.alone.unwrap().taken(false, None).bytes[..4], GREEN);
    }

    #[test]
    fn a_window_that_is_pointed_at_is_never_raised_above_what_is_open_over_it() {
        let (mut taker, _said) = taker_over(menu_over_the_window(None), &Pictures::default());

        pointed(&mut taker, (250.0, 100.0));

        assert_eq!(above(&taker), [MENU]);

        pointed(&mut taker, (150.0, 100.0));

        assert_eq!(above(&taker), []);
    }

    #[test]
    fn the_menu_of_the_window_itself_is_a_part_of_it_where_that_window_is_pointed_at() {
        let captured = menu_over_the_window(Some("vde-3-7"));
        let (mut taker, said) = taker_over(captured, &Pictures::default());

        pointed(&mut taker, (250.0, 100.0));

        assert_eq!(above(&taker), []);

        dragged(&mut taker, (150.0, 100.0), (150.0, 100.0));

        assert_eq!(taken(&said).area, MENU);
    }

    #[test]
    fn the_microphone_is_listened_to_only_while_its_level_can_be_seen() {
        let (taker, _said) = taker(&Pictures::default());
        let mut taker = taker.measuring(|_| Box::new(()));
        let wishes = |has_the_microphone| {
            Message::Wish(Films {
                has_the_microphone,
                ..Films::default()
            })
        };

        told(&mut taker, [Message::Films(true), wishes(true)]);

        assert!(!taker.hearing.is_listening());

        dragged(&mut taker, (150.0, 100.0), (150.0, 100.0));

        assert!(taker.hearing.is_listening());

        told(&mut taker, [wishes(false)]);

        assert!(!taker.hearing.is_listening());

        told(&mut taker, [wishes(true), Message::Films(false)]);

        assert!(!taker.hearing.is_listening());
    }

    #[test]
    fn a_menu_that_is_to_be_recorded_is_marked_as_a_part_of_the_screen() {
        let (mut taker, said) = taker_over(menu_over_the_window(None), &Pictures::default());

        told(&mut taker, [Message::Films(true)]);
        dragged(&mut taker, (150.0, 100.0), (150.0, 100.0));

        assert_eq!(framed(&taker), Some(MENU));

        told(&mut taker, [Message::Take(How::AsUsual)]);

        let take = taken(&said);

        assert!(matches!(take.how, How::Film(_)));
        assert_eq!((take.area, take.window), (MENU, None));
    }

    #[test]
    fn a_menu_is_gone_to_by_the_page_keys_and_keeps_its_shape() {
        let (mut taker, said) = taker_over(menu_over_the_window(None), &Pictures::default());

        told(
            &mut taker,
            [Message::Next(true), Message::Take(How::AsUsual)],
        );

        let take = taken(&said);

        assert_eq!(take.area, MENU);
        assert_eq!(take.alone.unwrap().taken(false, None).bytes[..4], [0; 4]);
    }

    #[test]
    fn what_is_drawn_on_a_window_marked_with_shift_lies_on_that_window_alone() {
        let window = covered_window(WINDOW.origin, WINDOW.size);
        let (mut taker, said) = taker_over_a_covered_window(&Pictures::default(), window);

        clicked_with_shift(&mut taker, (150.0, 100.0));
        opened(&mut taker);
        told(&mut taker, [Message::Pick(Tool::Line)]);
        dragged(&mut taker, (120.0, 100.0), (280.0, 100.0));
        told(&mut taker, [Message::Take(How::AsUsual)]);

        let take = taken(&said);
        let drawn = take.marked.unwrap().pixels();

        let pixels = take.alone.unwrap().taken(false, Some((take.area, &drawn)));
        let dot = |x: usize, y: usize| &pixels.bytes[(y * 200 + x) * 4..][..4];

        assert_eq!(dot(100, 50), [0x4d, 0x48, 0xe5, 255]);
        assert_eq!(dot(100, 10), GREEN);
    }

    #[test]
    fn a_frame_drawn_larger_than_the_window_still_shows_that_window_above_the_others() {
        let window = covered_window(WINDOW.origin, WINDOW.size);
        let (mut taker, said) = taker_over_a_covered_window(&Pictures::default(), window);

        clicked_with_shift(&mut taker, (150.0, 100.0));
        opened(&mut taker);
        told(
            &mut taker,
            [Message::Size(5, 0), Message::Take(How::AsUsual)],
        );

        let take = taken(&said);
        let pixels = take.marked.unwrap().pixels();

        assert!(take.alone.is_none());
        assert_eq!(pixels.size.width, 205);
        assert_eq!(pixels.bytes[..4], GREEN);
        assert_ne!(pixels.bytes[204 * 4..][..4], GREEN);
    }

    #[test]
    fn a_part_dragged_over_a_covered_window_shows_the_screen_as_it_was() {
        let window = covered_window(WINDOW.origin, WINDOW.size);
        let (mut taker, said) = taker_over_a_covered_window(&Pictures::default(), window);

        dragged(&mut taker, (120.0, 60.0), (180.0, 120.0));
        told(&mut taker, [Message::Take(How::AsUsual)]);

        let take = taken(&said);

        assert!(take.alone.is_none() && take.marked.is_none());
    }

    #[test]
    fn a_click_on_a_screen_that_holds_none_of_the_part_takes_that_screen() {
        let ([mut left, mut right], _said) = two_screens(&Pictures::default());

        dragged(&mut left.taker, (20.0, 20.0), (120.0, 80.0));
        dragged(&mut right.taker, (600.0, 100.0), (601.0, 100.0));

        assert_eq!(framed(&left.taker), Some(BESIDE));
    }

    #[test]
    fn a_window_that_was_clicked_is_told_until_the_frame_is_another() {
        let (mut taker, said) = taker(&Pictures::default());

        clicked_with_shift(&mut taker, (150.0, 100.0));
        told(&mut taker, [Message::Take(How::AsUsual)]);

        assert_eq!(taken(&said).window.as_deref(), Some("vde-3-7"));

        told(
            &mut taker,
            [Message::Size(1, 0), Message::Take(How::AsUsual)],
        );

        assert_eq!(taken(&said).window, None);
    }

    #[test]
    fn it_is_taken_at_once_by_who_wants_it_so() {
        let (mut taker, said) = taker(&Pictures {
            is_adjusted: false,
            ..Pictures::default()
        });

        dragged(&mut taker, (20.0, 20.0), (120.0, 80.0));

        assert_eq!(taken(&said).area, Rect::new(20, 20, 100, 60));
    }

    #[test]
    fn what_is_marked_is_in_the_picture_and_escape_goes_back_step_by_step() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (20.0, 20.0), (220.0, 120.0));
        opened(&mut taker);
        told(&mut taker, [Message::Pick(Tool::Line)]);
        dragged(&mut taker, (40.0, 60.0), (200.0, 60.0));

        assert_eq!(framed(&taker), Some(Rect::new(20, 20, 200, 100)));

        told(&mut taker, [Message::StepBack]);

        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::StepBack]);

        assert_eq!(taker.selection.lock().drawing.brush.tool, Tool::Select);
        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::Take(How::Copy)]);

        let take = taken(&said);
        let pixels = take.marked.unwrap().pixels();
        let middle = (40 * 200 + 100) * 4;

        assert_eq!(take.how, How::Copy);
        assert_eq!(pixels.size, take.area.size);
        assert_eq!(pixels.bytes[middle..middle + 3], [0x4d, 0x48, 0xe5]);

        told(&mut taker, [Message::StepBack]);

        assert!(said.try_recv().unwrap().is_none());
    }

    #[test]
    fn a_line_drawn_from_one_screen_to_the_other_is_in_the_picture_of_both() {
        let ([mut left, mut right], said) = two_screens(&Pictures::default());

        dragged(&mut left.taker, (300.0, 80.0), (500.0, 180.0));
        opened(&mut left.taker);
        told(&mut right.taker, [Message::Pick(Tool::Line)]);
        dragged(&mut left.taker, (320.0, 130.0), (480.0, 130.0));
        told(&mut right.taker, [Message::Take(How::Copy)]);

        let pixels = taken(&said).marked.unwrap().pixels();
        let colour_at = |x: usize, y: usize| {
            let at = (y * 200 + x) * 4;

            [pixels.bytes[at], pixels.bytes[at + 1], pixels.bytes[at + 2]]
        };

        assert_eq!(colour_at(50, 50), [0x4d, 0x48, 0xe5]);
        assert_eq!(colour_at(150, 50), [0x4d, 0x48, 0xe5]);
    }

    #[test]
    fn what_floats_is_the_bar_with_its_hint_then_tools_answers_and_size_and_what_the_tool_can_be_given()
     {
        let (mut taker, _said) = taker(&Pictures::default());

        assert_eq!(floating(&taker), 2);

        told(
            &mut taker,
            [Message::Stroke(Stroke::Begins {
                across: 0.1,
                down: 0.1,
            })],
        );

        assert_eq!(floating(&taker), 0);

        told(
            &mut taker,
            [
                Stroke::Goes {
                    across: 0.6,
                    down: 0.6,
                },
                Stroke::Ends,
            ]
            .map(Message::Stroke),
        );

        assert_eq!(floating(&taker), 3);

        told(&mut taker, [Message::Pick(Tool::Box)]);

        assert_eq!(floating(&taker), 4);
    }

    #[test]
    fn the_part_taken_last_is_offered_again() {
        let (mut taker, _said) = taker(&Pictures::default());

        let offered = Rect::new(10, 20, 30, 40);

        taker.selection.lock().last = Some(offered);
        told(&mut taker, [Message::TheLast]);

        assert_eq!(framed(&taker), Some(offered));
    }

    #[test]
    fn a_wait_that_is_chosen_has_the_screen_taken_again_after_it() {
        let (mut taker, said) = taker(&Pictures::default());

        told(&mut taker, [Message::Again(5)]);

        assert!(matches!(
            said.try_recv(),
            Ok(Some(Answer::Again {
                delay: 5,
                films: false,
                has_the_pointer: false,
                screen: 0,
            }))
        ));
    }

    #[test]
    fn a_tool_is_taken_by_its_key_once_a_part_is_chosen() {
        let (mut taker, _said) = taker(&Pictures::default());
        let taken_by = |taker: &Taker, key| {
            taker
                .commands()
                .into_iter()
                .filter(|command| {
                    command.chord == Some(Chord::new(Modifiers::NONE, Key::Letter(key)))
                })
                .count()
        };

        assert_eq!(taken_by(&taker, 'b'), 0);

        dragged(&mut taker, (20.0, 20.0), (220.0, 120.0));

        for key in ['v', 'p', 'h', 'a', 'l', 'b', 'e', 't', 'n', 'x', 'u'] {
            assert_eq!(taken_by(&taker, key), 1, "{key}");
        }
    }

    #[test]
    fn shift_makes_the_part_square_at_once_and_frees_it_again() {
        let (mut taker, _said) = taker(&Pictures::default());
        let mut desk = Desk::default();
        let shift = |taker: &mut Taker, held, desk: &mut Desk<Message>| {
            taker.hears(
                Input::Held(held),
                widgets::Rect::default(),
                &Measure::like(1.0, 8.0, 17.0),
                desk,
            )
        };
        let shared = Arc::clone(&taker.selection);

        {
            let mut selection = shared.lock();

            taker.begin_to_drag(&mut selection, At::new(20.0, 20.0));
            selection.over = Some(At::new(100.0, 60.0));
            taker.go(&mut selection, At::new(100.0, 60.0), &desk);
        }

        assert_eq!(shift(&mut taker, Modifiers::SHIFT, &mut desk), Heeded::Anew);
        assert_eq!(framed(&taker), Some(Rect::new(20, 20, 80, 80)));

        shift(&mut taker, Modifiers::NONE, &mut desk);

        assert_eq!(framed(&taker), Some(Rect::new(20, 20, 80, 40)));
    }

    fn spoken(taker: &Taker) -> String {
        taker.told(&taker.selection.lock())
    }

    #[test]
    fn a_part_is_begun_moved_sized_and_taken_by_the_keys_alone() {
        let (mut taker, said) = taker(&Pictures::default());

        assert_eq!(spoken(&taker), "");

        told(&mut taker, [Message::Move(1, 0)]);

        assert_eq!(framed(&taker), Some(Rect::new(100, 50, 200, 100)));

        told(&mut taker, [Message::Move(-10, 0), Message::Size(0, 10)]);

        assert_eq!(framed(&taker), Some(Rect::new(90, 50, 200, 110)));
        assert_eq!(spoken(&taker), "200 × 110 at 90, 50, of 400 × 200");
        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::Enter]);

        assert_eq!(taken(&said).area, Rect::new(90, 50, 200, 110));
    }

    #[test]
    fn a_part_goes_by_the_keys_from_one_screen_to_the_other_and_only_who_led_it_speaks() {
        let ([mut left, mut right], _said) = two_screens(&Pictures::default());

        told(
            &mut left.taker,
            [Message::Move(1, 0), Message::Move(150, 0)],
        );

        assert_eq!(framed(&left.taker), Some(Rect::new(250, 50, 200, 100)));
        assert_eq!(spoken(&left.taker), "200 × 100, across 2 screens");
        assert_eq!(spoken(&right.taker), "");

        told(&mut right.taker, [Message::Move(150, 0)]);

        assert_eq!(
            spoken(&right.taker),
            "200 × 100 at 0, -10, on screen 2 of 2"
        );
        assert_eq!(spoken(&left.taker), "");
    }

    #[test]
    fn a_part_that_is_moved_by_the_keys_leaps_over_where_no_screen_is() {
        let captured = captured(&[Rect::new(0, 0, 400, 200), Rect::new(600, 0, 400, 200)]);
        let (says, _said) = channel();

        let mut taker = Taker::over(
            (0, captured),
            Shared::new(Mutex::new(Selection::new(&Pictures::default()))),
            &Pictures::default(),
            says,
            Others::default(),
        );

        dragged(&mut taker, (350.0, 20.0), (390.0, 60.0));
        told(&mut taker, [Message::Move(20, 0)]);

        assert_eq!(framed(&taker), Some(Rect::new(370, 20, 40, 40)));

        told(&mut taker, [Message::Move(20, 0), Message::Move(20, 0)]);

        assert_eq!(framed(&taker), Some(Rect::new(570, 20, 40, 40)));
    }

    #[test]
    fn a_mark_is_put_down_and_shaped_by_the_keys_and_enter_keeps_it_before_it_takes() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (20.0, 20.0), (220.0, 120.0));
        opened(&mut taker);
        told(&mut taker, [Message::Pick(Tool::Box), Message::Draw]);

        assert!(taker.selection.lock().drawing.is_put_down());
        assert_eq!(spoken(&taker), "Rectangle, 50 × 25 at 95, 58");

        told(&mut taker, [Message::Move(10, 0), Message::Size(10, 5)]);

        assert_eq!(framed(&taker), Some(Rect::new(20, 20, 200, 100)));
        assert_eq!(spoken(&taker), "Rectangle, 60 × 30 at 105, 58");

        told(&mut taker, [Message::Enter]);

        assert!(!taker.selection.lock().drawing.is_put_down());
        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::Move(-10, 0)]);

        assert_eq!(framed(&taker), Some(Rect::new(20, 20, 200, 100)));
        assert!(spoken(&taker).starts_with("Rectangle, "));

        told(&mut taker, [Message::Enter]);

        assert!(taken(&said).marked.is_some());
    }

    #[test]
    fn escape_drops_a_mark_that_was_put_down_and_takes_nothing() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (20.0, 20.0), (220.0, 120.0));
        opened(&mut taker);
        told(
            &mut taker,
            [Message::Pick(Tool::Arrow), Message::Draw, Message::StepBack],
        );

        assert!(!taker.selection.lock().drawing.is_put_down());
        assert!(!taker.selection.lock().drawing.has_marks());
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn a_mark_is_put_down_on_the_screen_that_shows_the_most_of_the_part() {
        let ([mut left, _right], _said) = two_screens(&Pictures::default());

        dragged(&mut left.taker, (300.0, 100.0), (700.0, 200.0));
        opened(&mut left.taker);
        told(&mut left.taker, [Message::Pick(Tool::Box), Message::Draw]);

        assert_eq!(
            left.taker.selection.lock().drawing.marked(),
            Some((Tool::Box, Rect::new(513, 138, 75, 25)))
        );
    }

    #[test]
    fn the_windows_are_gone_through_by_the_page_keys() {
        let (mut taker, _said) = taker(&Pictures::default());

        told(&mut taker, [Message::Next(true)]);

        assert_eq!(framed(&taker), Some(WINDOW));

        told(&mut taker, [Message::Next(false)]);

        assert_eq!(framed(&taker), Some(WINDOW));
        assert_eq!(spoken(&taker), "Window of , 200 × 100");
    }

    fn strikes(taker: &Taker, key: Key) -> bool {
        taker
            .commands()
            .iter()
            .any(|command| command.chord == Some(Chord::new(Modifiers::NONE, key)))
    }

    #[test]
    fn the_pointer_is_put_into_the_picture_or_left_out_before_a_part_is_chosen() {
        let bare = captured(&[Rect::new(0, 0, SIZE.width, SIZE.height)]);
        let mut with = striped(SIZE);

        with.bytes[..4].copy_from_slice(&[9, 8, 7, 255]);

        let captured = Arc::into_inner(bare)
            .unwrap()
            .pointed_at(vec![Some(with.into())]);
        let (says, said) = channel();

        let mut taker = Taker::over(
            (0, Arc::new(captured)),
            Shared::new(Mutex::new(Selection::new(&Pictures::default()))),
            &Pictures::default(),
            says,
            Others::default(),
        );
        let first_dot = |taker: &Taker| {
            let shown = taker.selection.lock().has_the_pointer;

            taker.captured.put_together(shown).bytes[..4].to_vec()
        };

        assert!(strikes(&taker, Key::Letter('p')));
        assert_ne!(first_dot(&taker), [9, 8, 7, 255]);

        told(&mut taker, [Message::WithThePointer(true)]);

        assert_eq!(first_dot(&taker), [9, 8, 7, 255]);

        dragged(&mut taker, (0.0, 0.0), (100.0, 100.0));
        told(&mut taker, [Message::WithThePointer(false), Message::Enter]);

        assert!(taken(&said).has_the_pointer);
    }

    #[test]
    fn where_no_pointer_was_none_is_offered() {
        let (taker, _said) = taker(&Pictures::default());

        assert!(!strikes(&taker, Key::Letter('p')));
    }
}
