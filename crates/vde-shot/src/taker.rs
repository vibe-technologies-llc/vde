use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, mpsc::Sender},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{
    Chord, Key, Modifiers, Picture, Rect, Rgb, Size,
    frame::{Sides, Spot, moved, sized, spot_of},
};
use vde_toolkit::{
    Afloat, App, BarButton, Command, Desk, Drawn, Element, Heeded, Input, Leads, Leaf, Place, Post,
    Stroke, Tone, Written,
    config::{Afterwards, Films, Pictures},
    widgets::{self, Icon, Ink, Measure, Sketch},
};
use vde_words::common;

use crate::{
    bar::{self, Act, Choice, Offered},
    board::Flat,
    drawing::{Drawing, Opened},
    loupe,
    marks::{At, Tool, between},
    outline::{self, Scene},
    part::Lit,
    placing,
    signs::{Sign, Signs},
    straight::square,
    tools::{self, Keeps, Rack, Turn},
    words,
};

const OPTIONS: f32 = 54.0;

pub type Others = Arc<Mutex<Vec<(usize, Post<Message>)>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    AsUsual,
    Copy,
    Save,
    SaveAs,
    Edit,
    Film(Films),
}

#[derive(Debug)]
pub struct Take {
    pub screen: usize,
    pub area: Rect,
    pub window: Option<String>,
    pub marked: Option<Flat>,
    pub how: How,
}

#[derive(Debug)]
pub enum Answer {
    Take(Take),
    Again { delay: u32, films: bool },
}

#[derive(Clone)]
pub enum Message {
    Stroke(Stroke),
    Opened(Arc<Opened>),
    Elsewhere,
    PointedElsewhere,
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
    TheLast,
    Move(i32, i32),
    Size(i32, i32),
    Films(bool),
    Wish(Films),
    Take(How),
    TakeWhatIsChosen(How),
    Again(u32),
    Leave,
    StepBack,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Draws { from: At, was: Option<Rect> },
    Moves { from: At, was: Rect },
    Sizes { sides: Sides, from: At, was: Rect },
    Marks,
}

struct Here {
    area: Rect,
    program: String,
    identifier: String,
}

pub struct Taker {
    screen: usize,
    picture: Picture,
    windows: Vec<Here>,
    signs: Signs,
    last: Option<Rect>,
    is_adjusted: bool,
    is_chosen_elsewhere: bool,
    films: bool,
    wishes: Films,
    afterwards: Afterwards,
    delay: u32,
    rack: Rack,
    keeps: Keeps,
    says: Sender<Option<Answer>>,
    others: Others,
    over: Option<At>,
    frame: Option<Rect>,
    held: Option<Held>,
    drawing: Drawing,
    is_opening: bool,
    clicked: Option<Instant>,
    bar_at: Rc<Cell<widgets::Rect>>,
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
            Act::Usual => Self::Take(How::AsUsual),
            Act::Leave => Self::Leave,
        }
    }
}

impl Taker {
    pub fn over(
        (screen, picture): (usize, Picture),
        windows: &[Lit],
        pictures: &Pictures,
        says: Sender<Option<Answer>>,
        others: Others,
    ) -> Self {
        let windows = windows
            .iter()
            .map(|window| Here {
                area: window.share.of(picture.size),
                program: window.program.clone(),
                identifier: window.identifier.clone(),
            })
            .collect();

        Self {
            screen,
            picture,
            windows,
            signs: Signs::default(),
            last: None,
            is_adjusted: pictures.is_adjusted,
            is_chosen_elsewhere: false,
            films: false,
            wishes: Films::default(),
            afterwards: pictures.afterwards,
            delay: pictures.delay.min(Pictures::LONGEST_DELAY),
            rack: Rack::of(pictures),
            keeps: tools::keeps_nothing,
            says,
            others,
            over: None,
            frame: None,
            held: None,
            drawing: Drawing::by(pictures, Tool::Select),
            is_opening: false,
            clicked: None,
            bar_at: Rc::default(),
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
        let last = last.and_then(|last| last.shared_with(&self.whole()));

        Self { last, ..self }
    }

    #[must_use]
    pub fn naming(self, signs: Signs) -> Self {
        Self { signs, ..self }
    }

    #[must_use]
    pub fn kept_by(self, keeps: Keeps) -> Self {
        Self { keeps, ..self }
    }

    fn whole(&self) -> Rect {
        let Size { width, height } = self.picture.size;

        Rect::new(0, 0, width, height)
    }

    fn at(&self, across: f32, down: f32) -> At {
        let Size { width, height } = self.picture.size;

        At::new(across * width as f32, down * height as f32)
    }

    fn window_under_the_pointer(&self) -> Option<&Here> {
        let at = self.over?;
        let at = vde_core::Point {
            x: at.x as i32,
            y: at.y as i32,
        };

        self.windows.iter().find(|window| window.area.holds(at))
    }

    fn under_the_pointer(&self) -> Option<Rect> {
        self.over?;

        Some(
            self.window_under_the_pointer()
                .map_or(self.whole(), |window| window.area),
        )
    }

    fn window_that_is_framed(&self) -> Option<&Here> {
        let frame = self.frame.filter(|frame| *frame != self.whole())?;

        self.windows
            .iter()
            .find(|window| window.area == frame && !window.identifier.is_empty())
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

    fn say(&self, answer: Option<Answer>, desk: &mut Desk<Message>) {
        self.tell_the_others(&Message::Over);

        let _ = self.says.send(answer);

        desk.close();
    }

    fn take(&mut self, how: How, desk: &mut Desk<Message>) {
        self.drawing.settle();

        let how = if self.films {
            How::Film(self.wishes)
        } else {
            how
        };

        if self.frame.is_none() && self.is_chosen_elsewhere {
            self.tell_the_others(&Message::TakeWhatIsChosen(how));
            return;
        }

        let area = self.frame.unwrap_or(self.whole());
        let marked = self.drawing.board.as_mut().and_then(|board| {
            board.look_at(area);
            board.can_undo().then(|| board.flat())
        });

        if area.is_empty() {
            return;
        }

        self.say(
            Some(Answer::Take(Take {
                screen: self.screen,
                area,
                window: self
                    .window_that_is_framed()
                    .map(|window| window.identifier.clone()),
                marked,
                how,
            })),
            desk,
        );
    }

    fn settle_on(&mut self, frame: Rect, desk: &mut Desk<Message>) {
        self.frame = Some(frame);

        if !self.is_adjusted {
            self.take(How::AsUsual, desk);
            return;
        }

        if self.drawing.board.is_none() && !self.is_opening {
            let picture = self.picture.clone();
            let post = desk.post();

            self.is_opening = true;

            thread::spawn(move || {
                post.send(Message::Opened(Arc::new(Opened::of(&picture.copied()))))
            });
        }
    }

    fn begin(&mut self, at: At) {
        let spot = self.spot(at);

        let is_in_the_drawing = spot != Spot::Outside && self.drawing.begin(at);
        let draws = self.drawing.brush.tool != Tool::Select;

        self.held = match (spot, self.frame) {
            _ if is_in_the_drawing => Some(Held::Marks),

            (Spot::Edge(sides), Some(was)) => {
                self.drawing.settle();
                Some(Held::Sizes {
                    sides,
                    from: at,
                    was,
                })
            }

            (Spot::Inside, Some(was)) => Some(Held::Moves { from: at, was }),

            (Spot::Outside, Some(_)) if draws || self.drawing.is_under_way() => {
                self.drawing.settle();
                self.drawing.choose_nothing();
                None
            }

            (_, was) => {
                self.is_chosen_elsewhere = false;
                self.tell_the_others(&Message::Elsewhere);
                Some(Held::Draws { from: at, was })
            }
        };
    }

    fn go(&mut self, at: At, desk: &Desk<Message>) {
        const LEAST: f32 = 4.0;

        let whole = self.picture.size;
        let by = |from: At| {
            (
                (at.x - from.x).round() as i32,
                (at.y - from.y).round() as i32,
            )
        };

        match self.held {
            Some(Held::Draws { from, was }) => {
                let at = if self.drawing.is_held_straight() {
                    square(from, at, whole)
                } else {
                    at
                };
                let is_large = (at.x - from.x).abs() > LEAST || (at.y - from.y).abs() > LEAST;

                self.frame = if is_large {
                    between(from.rounded(), at.rounded()).shared_with(&self.whole())
                } else {
                    was
                };
            }

            Some(Held::Moves { from, was }) => self.frame = Some(moved(was, by(from), whole)),

            Some(Held::Sizes { sides, from, was }) => {
                self.frame = Some(sized(was, sides, by(from), whole));
            }

            Some(Held::Marks) => {
                self.drawing.go(at, || desk.post().send(Message::Paint));
            }

            None => {}
        }
    }

    fn end(&mut self, desk: &mut Desk<Message>) {
        const AGAIN_WITHIN: Duration = Duration::from_millis(400);

        match self.held.take() {
            Some(Held::Draws { was, .. }) => {
                let frame = match self.frame {
                    Some(frame) => Some(frame),
                    None if was.is_none() => self.under_the_pointer(),
                    None => was,
                };

                if let Some(frame) = frame {
                    self.settle_on(frame, desk);
                }
            }

            Some(Held::Moves { was, .. }) if self.frame == Some(was) => {
                let now = Instant::now();
                let is_again = self
                    .clicked
                    .replace(now)
                    .is_some_and(|before| now.duration_since(before) < AGAIN_WITHIN);

                if is_again {
                    self.take(How::AsUsual, desk);
                }
            }

            Some(Held::Marks) => self.drawing.end(),
            Some(Held::Moves { .. } | Held::Sizes { .. }) | None => {}
        }
    }

    fn step_back(&mut self, desk: &mut Desk<Message>) {
        if self.drawing.is_under_way() {
            self.drawing.cancel();
            self.held = None;
        } else if self.drawing.brush.tool == Tool::Select {
            self.say(None, desk);
        } else {
            self.drawing.pick(Tool::Select);
        }
    }

    fn change_the_frame(&mut self, change: impl FnOnce(Rect, Size) -> Rect) {
        if let Some(frame) = self.frame.filter(|_| self.held.is_none()) {
            self.frame = Some(change(frame, self.picture.size));
        }
    }

    fn first_bar(&self) -> Element<Message> {
        const DELAYS: [u32; 4] = [0, 3, 5, 10];
        const BESIDE_THE_WORDS: f32 = 10.0;

        let told = if self.windows.is_empty() {
            words::drag_for_a_part()
        } else {
            words::drag_or_click_a_window()
        };
        let named = |delay: u32| match delay {
            0 => words::no_delay().to_owned(),
            _ => words::delay_seconds(delay),
        };
        let mut delays = DELAYS.to_vec();

        if !delays.contains(&self.delay) {
            delays.push(self.delay);
            delays.sort_unstable();
        }

        let delays = delays
            .into_iter()
            .map(|delay| Choice::checked(named(delay), delay == self.delay, Message::Again(delay)))
            .collect();
        let worded = |icon, text: String, leads, means, menu| {
            Element::BarButton(BarButton {
                icon: Some(icon),
                swatch: None,
                text,
                is_chosen: false,
                is_main: false,
                is_small: false,
                leads,
                means,
                menu,
            })
        };

        let [camera, film] = self.camera_or_film(true);

        let last = self.last.map(|_| {
            worded(
                Icon::History,
                words::last_part().to_owned(),
                Leads::Nowhere,
                Some(Message::TheLast),
                None,
            )
            .told(format!("{}\tCtrl+R", words::the_part_taken_last()))
        });

        let choosing = [
            camera,
            film,
            bar::separator(),
            Element::around(BESIDE_THE_WORDS, 0.0, Element::toned(told, Tone::Faint)),
            bar::separator(),
            worded(
                Icon::Screen,
                words::whole_screen().to_owned(),
                Leads::Nowhere,
                Some(Message::Whole),
                None,
            ),
        ];
        let later = [
            worded(
                Icon::Timer,
                named(self.delay),
                Leads::ToAList,
                None,
                Some(bar::list(delays)),
            )
            .told(words::take_again_later()),
            bar::separator(),
            Element::bar_button(Icon::Close, Some(Message::Leave))
                .told(format!("{}\tEsc", words::take_nothing())),
        ];

        Element::Bar(choosing.into_iter().chain(last).chain(later).collect())
    }

    fn moves() -> impl Iterator<Item = Command<Message>> {
        type Word = fn() -> &'static str;
        type Way = (Key, Icon, [Word; 3], (i32, i32));

        const WAYS: [Way; 4] = [
            (
                Key::Left,
                Icon::Left,
                [
                    words::move_left,
                    words::move_far_left,
                    words::move_corner_left,
                ],
                (-1, 0),
            ),
            (
                Key::Right,
                Icon::Right,
                [
                    words::move_right,
                    words::move_far_right,
                    words::move_corner_right,
                ],
                (1, 0),
            ),
            (
                Key::Up,
                Icon::Up,
                [words::move_up, words::move_far_up, words::move_corner_up],
                (0, -1),
            ),
            (
                Key::Down,
                Icon::Down,
                [
                    words::move_down,
                    words::move_far_down,
                    words::move_corner_down,
                ],
                (0, 1),
            ),
        ];
        const FAR: i32 = 10;

        WAYS.into_iter()
            .flat_map(|(key, icon, [moved, far, corner], (across, down))| {
                [
                    Command::new(icon, moved(), Message::Move(across, down))
                        .on(Chord::new(Modifiers::NONE, key)),
                    Command::new(icon, far(), Message::Move(across * FAR, down * FAR))
                        .on(Chord::new(Modifiers::SHIFT, key)),
                    Command::new(icon, corner(), Message::Size(across, down))
                        .on(Chord::new(Modifiers::CONTROL, key)),
                ]
            })
    }

    fn camera_or_film(&self, is_named: bool) -> [Element<Message>; 2] {
        [
            (Icon::Camera, words::picture(), false),
            (Icon::Film, words::begin_the_film(), true),
        ]
        .map(|(icon, told, films)| {
            Element::BarButton(BarButton {
                icon: Some(icon),
                swatch: None,
                text: if is_named {
                    told.to_owned()
                } else {
                    String::new()
                },
                is_chosen: self.films == films,
                is_main: false,
                is_small: false,
                leads: Leads::Nowhere,
                means: Some(Message::Films(films)),
                menu: None,
            })
            .told(if is_named { "" } else { told })
        })
    }

    fn bar_of_a_film(&self) -> Element<Message> {
        let [camera, film] = self.camera_or_film(false);
        let wishes = self.wishes;
        let records = if self.window_that_is_framed().is_some() {
            words::record_this_window()
        } else {
            words::begin_the_film()
        };
        let [sound, microphone, pointer] = [
            (
                Icon::Loud,
                words::film_the_sound(),
                wishes.has_the_sound,
                Films {
                    has_the_sound: !wishes.has_the_sound,
                    ..wishes
                },
            ),
            (
                Icon::Microphone,
                words::film_the_microphone(),
                wishes.has_the_microphone,
                Films {
                    has_the_microphone: !wishes.has_the_microphone,
                    ..wishes
                },
            ),
            (
                Icon::Pointer,
                words::film_the_pointer(),
                wishes.shows_the_pointer,
                Films {
                    shows_the_pointer: !wishes.shows_the_pointer,
                    ..wishes
                },
            ),
        ]
        .map(|(icon, told, is_chosen, turned)| {
            Element::BarButton(BarButton {
                icon: Some(icon),
                swatch: None,
                text: String::new(),
                is_chosen,
                is_main: false,
                is_small: false,
                leads: Leads::Nowhere,
                means: Some(Message::Wish(turned)),
                menu: None,
            })
            .told(told)
        });

        Element::Bar(vec![
            camera,
            film,
            bar::separator(),
            sound,
            microphone,
            pointer,
            bar::separator(),
            Element::bar_button(Icon::Close, Some(Message::Leave))
                .told(format!("{}\tEsc", words::take_nothing())),
            Element::BarButton(BarButton {
                icon: Some(Icon::Film),
                swatch: None,
                text: records.to_owned(),
                is_chosen: false,
                is_main: true,
                is_small: false,
                leads: Leads::Nowhere,
                means: Some(Message::Take(How::AsUsual)),
                menu: None,
            })
            .told(format!("{records}\tEnter")),
        ])
    }

    fn offered(&self) -> Offered {
        Offered {
            usual: match self.afterwards {
                Afterwards::SaveAndCopy => (Icon::Check, words::save_and_copy()),
                Afterwards::Copy => (Icon::Copy, common::copy()),
                Afterwards::Save => (Icon::Save, common::save()),
                Afterwards::Edit => (Icon::Edit, words::open_in_the_editor()),
            },
            copies: self.afterwards != Afterwards::Copy,
            saves: self.afterwards != Afterwards::Save,
            opens_the_editor: self.afterwards != Afterwards::Edit,
            is_ready: true,
        }
    }

    fn afloat(&self) -> Vec<Afloat<Message>> {
        const FROM_THE_TOP: f32 = 16.0;

        if self.is_being_framed() {
            return Vec::new();
        }

        let bar_at = Rc::clone(&self.bar_at);
        let Some(frame) = self.frame else {
            if self.is_chosen_elsewhere {
                return Vec::new();
            }

            return vec![Afloat {
                place: Rc::new(move |screen, (width, height), measure| {
                    let left = (screen.x + (screen.width - width) / 2.0).round();
                    let top = screen.y + measure.of(FROM_THE_TOP).round();

                    bar_at.set(widgets::Rect::new(left, top, width, height));
                    (left, top)
                }),
                inner: self.first_bar(),
            }];
        };

        if !self.is_adjusted {
            return Vec::new();
        }

        let size = self.picture.size;
        let mut all = vec![Afloat {
            place: Rc::new(move |screen, (width, height), measure| {
                let (left, top) = placing::of_the_bar(
                    on_the_screen(frame, size, screen),
                    screen,
                    (width, height),
                    measure.of(OPTIONS),
                    measure,
                );

                bar_at.set(widgets::Rect::new(left, top, width, height));
                (left, top)
            }),
            inner: if self.films {
                self.bar_of_a_film()
            } else {
                let films = Element::bar_button(Icon::Film, Some(Message::Films(true)))
                    .told(words::record_this_part());

                bar::tools(&self.rack, &self.drawing, self.offered(), Some(films))
            },
        }];

        let mark = self.drawing.chosen_area();
        let is_being_moved = mark.is_none() && self.drawing.has_chosen();

        if !is_being_moved && let Some(options) = bar::options(&self.drawing) {
            let bar_at = Rc::clone(&self.bar_at);
            let whole = self.whole();

            all.push(Afloat {
                place: Rc::new(move |screen, size_of_them, measure| match mark {
                    Some(mark) => {
                        let scene = Scene {
                            picture: whole,
                            on_the_screen: screen,
                        };

                        placing::of_the_options(
                            scene.area(mark),
                            bar_at.get(),
                            screen,
                            size_of_them,
                            measure,
                        )
                    }

                    None => placing::of_the_options_at_the_bar(
                        bar_at.get(),
                        on_the_screen(frame, size, screen),
                        screen,
                        size_of_them,
                        measure,
                    ),
                }),
                inner: options,
            });
        }

        all
    }

    const fn is_being_framed(&self) -> bool {
        matches!(
            self.held,
            Some(Held::Draws { .. } | Held::Moves { .. } | Held::Sizes { .. })
        )
    }

    fn pixel_under_the_loupe(&self) -> Option<(At, (i32, i32))> {
        let is_choosing = matches!(self.held, Some(Held::Draws { .. } | Held::Sizes { .. }))
            || self.frame.is_none() && self.held.is_none();
        let at = self.over.filter(|_| is_choosing)?;
        let Size { width, height } = self.picture.size;

        Some((
            at,
            (
                (at.x as i32).clamp(0, width - 1),
                (at.y as i32).clamp(0, height - 1),
            ),
        ))
    }

    fn drawn(&self) -> Element<Message> {
        let picture = self.picture.clone();
        let size = picture.size;
        let frame = self.frame;
        let pointed_at = self.under_the_pointer().filter(|_| frame.is_none());
        let sign = self
            .window_under_the_pointer()
            .and_then(|window| self.signs.of(&window.program))
            .cloned();
        let has_handles = self.is_adjusted;
        let marked = self
            .drawing
            .board
            .as_ref()
            .map(|board| board.marked())
            .unwrap_or_default();
        let shown = self.drawing.shown();
        let whole = self.whole();
        let glass = self.pixel_under_the_loupe();
        let kept_clear = (frame.is_none() && self.held.is_none()).then(|| Rc::clone(&self.bar_at));

        Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(move |screen, on| {
                on.picture(screen, &picture);

                for (area, tile) in &marked {
                    on.picture(on_the_screen(*area, size, screen), tile);
                }

                match (frame, pointed_at) {
                    (Some(frame), _) => {
                        let part = on_the_screen(frame, size, screen);
                        let scene = Scene {
                            picture: whole,
                            on_the_screen: screen,
                        };

                        draw_what_is_left_out(screen, part, on);
                        draw_the_frame(part, on);
                        outline::draw(&shown, scene, on);

                        if has_handles {
                            draw_the_handles(part, on);
                        }

                        let told = format!("{} × {}", frame.size.width, frame.size.height);

                        draw_the_tag(part, screen, on, &told);
                    }

                    (None, Some(window)) if window != whole => {
                        let part = on_the_screen(window, size, screen);
                        let told = format!("{} × {}", window.size.width, window.size.height);

                        draw_what_is_left_out(screen, part, on);
                        draw_a_lit_window(part, on, sign.as_ref(), &told);
                    }

                    (None, _) => dim(screen, on),
                }

                if let Some((at, pixel)) = glass {
                    let pointer = (
                        screen.x + at.x / size.width.max(1) as f32 * screen.width,
                        screen.y + at.y / size.height.max(1) as f32 * screen.height,
                    );
                    let is_on_the_bar = kept_clear.as_ref().is_some_and(|bar| {
                        bar.get().inset(-on.of(24.0)).holds(pointer.0, pointer.1)
                    });

                    if !is_on_the_bar {
                        loupe::draw(screen, on, &picture, pixel, pointer);
                    }
                }
            }),
        })
        .stroked(Message::Stroke)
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
        match (self.held, self.over) {
            (Some(Held::Moves { .. }), _) => "grabbing",
            (Some(Held::Sizes { sides, .. }), _) => sides.shape(),
            (Some(_), _) | (None, None) => "crosshair",

            (None, Some(at)) => match self.spot(at) {
                Spot::Inside if let Some(shape) = self.drawing.pointer(at) => shape,
                Spot::Edge(sides) => self.drawing.pointer(at).unwrap_or(sides.shape()),
                Spot::Inside if self.drawing.brush.tool == Tool::Select => "grab",
                Spot::Outside if self.drawing.brush.tool != Tool::Select => "default",
                Spot::Inside | Spot::Outside => "crosshair",
            },
        }
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        self.others.lock().push((self.screen, desk.post()));
    }

    fn view(&self) -> Element<Message> {
        let whole = self.whole();
        let scene = move |on_the_screen| Scene {
            picture: whole,
            on_the_screen,
        };

        outline::typed_on(
            &self.drawing,
            self.drawn(),
            scene,
            Message::Typed,
            Message::Written,
        )
        .under(self.afloat())
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        (name == bar::PALETTE && self.frame.is_some()).then(|| bar::palette(&self.drawing))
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

        if self.drawing.hold(held.has(Modifiers::SHIFT), || {
            desk.post().send(Message::Paint)
        }) && let Some(at) = self
            .over
            .filter(|_| matches!(self.held, Some(Held::Draws { .. })))
        {
            self.go(at, desk);
        }
        Heeded::Anew
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Stroke(Stroke::Over { across, down }) => {
                if self.over.is_none() {
                    self.tell_the_others(&Message::PointedElsewhere);
                }

                self.over = Some(self.at(across, down));
            }

            Message::Stroke(Stroke::Begins { across, down }) => {
                let at = self.at(across, down);

                self.over = Some(at);
                self.begin(at);
            }

            Message::Stroke(Stroke::Goes { across, down }) => {
                let at = self.at(across, down);

                self.over = Some(at);
                self.go(at, desk);
            }

            Message::Stroke(Stroke::Ends) => self.end(desk),

            Message::Opened(opened) => {
                self.is_opening = false;
                self.drawing.take(&opened);
            }

            Message::Elsewhere => {
                self.drawing.settle();
                self.is_chosen_elsewhere = true;
                self.frame = None;
                self.over = None;
                self.held = None;
                self.drawing.pick(Tool::Select);
            }

            Message::PointedElsewhere => self.over = None,
            Message::Over => desk.close(),

            Message::Pick(tool) => {
                self.drawing.pick(tool);

                if self.rack.used(tool) {
                    (self.keeps)(self.drawing.brush, self.rack.recent());
                }
            }

            Message::Turn(turn) => {
                self.drawing.change_the_brush(|brush| turn.make(brush));
                (self.keeps)(self.drawing.brush, self.rack.recent());
            }

            Message::Paint => self.drawing.paint(),
            Message::Erase => self.drawing.erase(),
            Message::Typed(Written { field, composing }) => self.drawing.write(field, composing),
            Message::Written => self.drawing.settle(),
            Message::Undo => self.drawing.undo(),
            Message::Redo => self.drawing.redo(),

            Message::Whole => {
                self.is_chosen_elsewhere = false;
                self.tell_the_others(&Message::Elsewhere);
                self.settle_on(self.whole(), desk);
            }

            Message::TheLast => {
                if let Some(last) = self.last {
                    self.is_chosen_elsewhere = false;
                    self.tell_the_others(&Message::Elsewhere);
                    self.settle_on(last, desk);
                }
            }

            Message::Move(across, down) => {
                self.change_the_frame(|frame, whole| moved(frame, (across, down), whole));
            }

            Message::Size(across, down) => {
                const FAR_SIDES: Sides = Sides {
                    left: false,
                    top: false,
                    right: true,
                    bottom: true,
                };

                self.change_the_frame(|frame, whole| {
                    let across = across.max(1 - frame.size.width);
                    let down = down.max(1 - frame.size.height);

                    sized(frame, FAR_SIDES, (across, down), whole)
                });
            }

            Message::Films(films) => {
                if films == self.films {
                    return;
                }

                self.films = films;
                self.drawing.settle();
                self.drawing.pick(Tool::Select);
                self.tell_the_others(&Message::Films(films));
            }

            Message::Wish(wishes) => {
                if wishes == self.wishes {
                    return;
                }

                self.wishes = wishes;
                self.tell_the_others(&Message::Wish(wishes));
            }

            Message::Take(how) => self.take(how, desk),
            Message::TakeWhatIsChosen(how) if self.frame.is_some() => self.take(how, desk),
            Message::TakeWhatIsChosen(_) => {}

            Message::Again(delay) => {
                let films = self.films;

                self.say(Some(Answer::Again { delay, films }), desk);
            }

            Message::Leave => self.say(None, desk),
            Message::StepBack => self.step_back(desk),
        }
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.say(None, desk);
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let plain = |key| Chord::new(Modifiers::NONE, key);
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let both = |key| Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key);
        let new = Command::new;

        let mut commands = vec![
            new(
                Icon::Close,
                words::back_or_take_nothing(),
                Message::StepBack,
            )
            .on(plain(Key::Escape)),
            new(Icon::Check, words::take_it(), Message::Take(How::AsUsual)).on(plain(Key::Enter)),
        ];

        if !self.is_adjusted {
            return commands;
        }

        if self.last.is_some() && self.frame.is_none() {
            commands.push(
                new(
                    Icon::History,
                    words::the_part_taken_last(),
                    Message::TheLast,
                )
                .on(control(Key::Letter('r'))),
            );
        }

        if self.films {
            commands.extend(Self::moves());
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
            new(Icon::Maximize, words::the_whole_screen(), Message::Whole)
                .on(control(Key::Letter('a'))),
            new(Icon::Undo, common::undo(), Message::Undo).on(control(Key::Letter('z'))),
            new(Icon::Redo, common::redo(), Message::Redo).on(both(Key::Letter('z'))),
        ]);

        if self.drawing.has_chosen() {
            commands.extend([
                new(Icon::Trash, words::remove_chosen(), Message::Erase).on(plain(Key::Delete)),
                new(Icon::Trash, words::remove_it(), Message::Erase).on(plain(Key::Backspace)),
            ]);
        }

        if self.drawing.writing.is_some() {
            return commands;
        }

        if self.frame.is_some() {
            for tool in self
                .rack
                .groups(self.drawing.brush.tool)
                .into_iter()
                .flat_map(|group| group.members)
            {
                let (icon, name, key) = tools::told(tool);

                commands.push(new(icon, name, Message::Pick(tool)).on(plain(Key::Letter(key))));
            }
        }

        commands.extend(Self::moves());
        commands
    }
}

fn on_the_screen(area: Rect, picture: Size, screen: widgets::Rect) -> widgets::Rect {
    let across =
        |at: i32| (screen.x + at as f32 * screen.width / picture.width.max(1) as f32).round();
    let down =
        |at: i32| (screen.y + at as f32 * screen.height / picture.height.max(1) as f32).round();

    let (left, top) = (across(area.origin.x), down(area.origin.y));

    widgets::Rect::new(
        left,
        top,
        across(area.right()) - left,
        down(area.bottom()) - top,
    )
}

fn dim(part: widgets::Rect, on: &mut Sketch<'_>) {
    const DIM: f32 = 0.52;

    on.faded(part, Rgb::new(0, 0, 0), DIM, 0.0);
}

fn draw_what_is_left_out(screen: widgets::Rect, part: widgets::Rect, on: &mut Sketch<'_>) {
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
            dim(left_out, on);
        }
    }
}

fn draw_the_frame(part: widgets::Rect, on: &mut Sketch<'_>) {
    let accent = on.wear.accent;
    let width = on.of(1.5).max(1.0);

    on.border(part.inset(-width), accent, 0.0, width);
}

fn draw_a_lit_window(part: widgets::Rect, on: &mut Sketch<'_>, sign: Option<&Sign>, told: &str) {
    const ROUND: f32 = 10.0;
    const LIT: f32 = 0.03;
    const TALL: f32 = 32.0;
    const ASIDE: f32 = 12.0;
    const AWAY: f32 = 16.0;
    const ICON: f32 = 18.0;
    const APART: f32 = 8.0;

    let wear = *on.wear;
    let radius = on.of(ROUND);
    let width = on.of(2.5).max(1.0);

    on.faded(part, wear.accent, LIT, radius);
    on.border(part, wear.accent, radius, width);

    let apart = on.of(APART);
    let icon = sign.and_then(|sign| sign.icon.as_ref());
    let name = sign.map_or("", |sign| sign.name.as_str());

    let icon_wide = icon.map_or(0.0, |_| on.of(ICON) + apart);
    let name_wide = if name.is_empty() {
        0.0
    } else {
        on.measure.width_as(widgets::Size::Plain, true, name) + apart
    };

    let (wide, tall) = (
        (icon_wide + name_wide + on.measure.width_of(told) + on.of(2.0 * ASIDE)).ceil(),
        on.of(TALL).round(),
    );
    let away = on.of(AWAY);

    if wide + 2.0 * away > part.width || tall + 2.0 * away > part.height {
        return;
    }

    let at = widgets::Rect::new(part.x + away, part.bottom() - away - tall, wide, tall);

    on.card(at, wear.ground, on.of(9.0));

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

    on.left(named, name, Ink::of(wear.text, wear.ground).bold_if(true));
    on.left(sized, told, Ink::of(quiet, wear.ground));
}

fn draw_the_handles(part: widgets::Rect, on: &mut Sketch<'_>) {
    const RADIUS: f32 = 5.0;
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
    const ASIDE: f32 = 8.0;

    let wear = *on.wear;
    let small = Ink::of(wear.text, wear.ground).small();
    let width = on.measure.width_in(widgets::Size::Small, text) + on.of(2.0 * ASIDE);
    let height = on.of(placing::TAG).round();
    let away = on.of(placing::TAG_AWAY);

    let above = part.y - height - away;

    let (left, top) = if above >= screen.y + away {
        (part.x, above)
    } else {
        (part.x + away, part.y.max(screen.y) + away)
    };

    let at = widgets::Rect::new(
        left.clamp(screen.x, (screen.right() - width).max(screen.x))
            .round(),
        top.round(),
        width.ceil(),
        height,
    );

    on.card(at, wear.ground, on.of(7.0));
    on.middle(at, text, small);
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            mpsc::{Receiver, channel},
        },
        time::Duration,
    };

    use vde_core::{Chord, Key, Modifiers, Rect, Size};
    use vde_toolkit::{
        App, Desk, Element, Heeded, Input, Stroke,
        config::Pictures,
        widgets::{self, Measure},
    };

    use super::{Answer, How, Message, Others, Take, Taker};
    use crate::{
        board::tests::striped,
        drawing::Opened,
        marks::{At, Tool},
        part::{Lit, Share},
    };

    const SIZE: Size = Size {
        width: 400,
        height: 200,
    };
    const WINDOW: Rect = Rect::new(100, 50, 200, 100);

    fn taker(pictures: &Pictures) -> (Taker, Receiver<Option<Answer>>) {
        let (says, said) = channel();
        let window = Share {
            left: 0.25,
            top: 0.25,
            right: 0.75,
            bottom: 0.75,
        };
        let lit = Lit {
            share: window,
            program: String::new(),
            identifier: "vde-3-7".to_owned(),
            is_active: true,
        };
        let picture = striped(SIZE).into();

        (
            Taker::over((1, picture), &[lit], pictures, says, Others::default()),
            said,
        )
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

    fn dragged(taker: &mut Taker, from: (f32, f32), to: (f32, f32)) {
        let share = |(x, y): (f32, f32)| (x / SIZE.width as f32, y / SIZE.height as f32);
        let ((across, down), (to_across, to_down)) = (share(from), share(to));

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

    #[test]
    fn what_is_dragged_over_stays_until_it_is_taken_and_can_be_moved_and_sized() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (20.0, 20.0), (120.0, 80.0));

        assert_eq!(taker.frame, Some(Rect::new(20, 20, 100, 60)));

        dragged(&mut taker, (70.0, 50.0), (80.0, 60.0));

        assert_eq!(taker.frame, Some(Rect::new(30, 30, 100, 60)));

        dragged(&mut taker, (130.0, 90.0), (150.0, 100.0));

        assert_eq!(taker.frame, Some(Rect::new(30, 30, 120, 70)));

        told(&mut taker, [Message::Move(-1, 0), Message::Size(1, 0)]);

        assert_eq!(taker.frame, Some(Rect::new(29, 30, 121, 70)));
        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::Take(How::AsUsual)]);

        let take = taken(&said);

        assert_eq!((take.screen, take.area), (1, Rect::new(29, 30, 121, 70)));
        assert!(take.marked.is_none());
    }

    #[test]
    fn keys_that_come_to_another_screen_take_what_was_chosen_and_not_that_screen() {
        let pictures = Pictures::default();
        let (mut chosen_on, said) = taker(&pictures);
        let (mut heard_by, said_by_the_other) = taker(&pictures);
        let mut desk = Desk::default();

        heard_by.screen = 0;
        heard_by.others = Arc::clone(&chosen_on.others);
        chosen_on.others.lock().push((1, desk.post()));
        dragged(&mut chosen_on, (20.0, 20.0), (120.0, 80.0));
        told(
            &mut heard_by,
            [Message::Elsewhere, Message::Take(How::Copy)],
        );

        assert!(said_by_the_other.try_recv().is_err());

        let handed_on = desk.next_posted(Duration::ZERO).unwrap();

        chosen_on.update(handed_on, &mut desk);

        let take = taken(&said);

        assert_eq!((take.screen, take.area), (1, Rect::new(20, 20, 100, 60)));
        assert_eq!(take.how, How::Copy);
    }

    #[test]
    fn a_click_takes_the_window_and_one_beside_what_was_chosen_changes_nothing() {
        let (mut taker, _said) = taker(&Pictures::default());

        dragged(&mut taker, (150.0, 100.0), (151.0, 100.0));

        assert_eq!(taker.frame, Some(WINDOW));

        dragged(&mut taker, (10.0, 10.0), (11.0, 10.0));

        assert_eq!(taker.frame, Some(WINDOW));

        told(&mut taker, [Message::Elsewhere]);

        assert_eq!(taker.frame, None);

        dragged(&mut taker, (10.0, 10.0), (10.0, 10.0));

        assert_eq!(taker.frame, Some(Rect::new(0, 0, 400, 200)));
    }

    #[test]
    fn a_window_that_was_clicked_is_told_until_the_frame_is_another() {
        let (mut taker, said) = taker(&Pictures::default());

        dragged(&mut taker, (150.0, 100.0), (151.0, 100.0));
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
        told(
            &mut taker,
            [
                Message::Opened(Arc::new(Opened::of(&striped(SIZE)))),
                Message::Pick(Tool::Line),
            ],
        );
        dragged(&mut taker, (40.0, 60.0), (200.0, 60.0));

        assert_eq!(taker.frame, Some(Rect::new(20, 20, 200, 100)));

        told(&mut taker, [Message::StepBack]);

        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::StepBack]);

        assert_eq!(taker.drawing.brush.tool, Tool::Select);
        assert!(said.try_recv().is_err());

        told(&mut taker, [Message::Take(How::Copy)]);

        let take = taken(&said);
        let pixels = take.marked.unwrap().pixels();
        let middle = (40 * 200 + 100) * 4;

        assert_eq!(take.how, How::Copy);
        assert_eq!(pixels.size, take.area.size);
        assert_eq!(pixels.bytes[middle..middle + 3], [0x24, 0x1b, 0xe0]);

        told(&mut taker, [Message::StepBack]);

        assert!(said.try_recv().unwrap().is_none());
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

    #[test]
    fn what_floats_is_the_first_line_then_the_bar_and_what_the_tool_in_hand_can_do() {
        let (mut taker, _said) = taker(&Pictures::default());

        assert_eq!(floating(&taker), 1);

        told(&mut taker, [Message::Elsewhere]);

        assert_eq!(floating(&taker), 0);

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

        assert_eq!(floating(&taker), 1);

        told(&mut taker, [Message::Pick(Tool::Box)]);

        assert_eq!(floating(&taker), 2);
    }

    #[test]
    fn the_part_taken_last_is_offered_again_where_it_still_fits() {
        let (taker, _said) = taker(&Pictures::default());
        let whole = taker.whole();

        let beyond = Rect::new(whole.right() + 5, 0, 10, 10);
        let mut taker = taker.offering_again(Some(beyond));

        assert_eq!(taker.last, None);

        taker = taker.offering_again(Some(Rect::new(10, 20, 30, whole.size.height)));
        told(&mut taker, [Message::TheLast]);

        assert_eq!(
            taker.frame,
            Some(Rect::new(10, 20, 30, whole.size.height - 20))
        );
    }

    #[test]
    fn a_wait_that_is_chosen_has_the_screen_taken_again_after_it() {
        let (mut taker, said) = taker(&Pictures::default());

        told(&mut taker, [Message::Again(5)]);

        assert!(matches!(
            said.try_recv(),
            Ok(Some(Answer::Again {
                delay: 5,
                films: false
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

        taker.begin(At::new(20.0, 20.0));
        taker.over = Some(At::new(100.0, 60.0));
        taker.go(At::new(100.0, 60.0), &desk);

        assert_eq!(shift(&mut taker, Modifiers::SHIFT, &mut desk), Heeded::Anew);
        assert_eq!(taker.frame, Some(Rect::new(20, 20, 80, 80)));

        shift(&mut taker, Modifiers::NONE, &mut desk);

        assert_eq!(taker.frame, Some(Rect::new(20, 20, 80, 40)));
    }
}
