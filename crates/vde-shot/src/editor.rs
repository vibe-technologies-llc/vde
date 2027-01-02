use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
    time::Duration,
};

use vde_core::{Chord, Key, Modifiers, Picture, Rect, Rgb, Size};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, App, Area, Canvas, Command, Desk, Drawn, Element, Frame, Ground, Hand, Heeded, Input,
    Leaf, Look, Pen, Room, Stroke, Tone, Way, Wide, Written,
    config::{Afterwards, Pictures, Settings, Stroked},
    page_head::parting,
    theme::Appearance,
    widgets::{self, Entry, Icon, Ink, Measure, Question},
};
use vde_words::common;
use vde_work::{Asked, Choosing, name_of};

use crate::{
    asking,
    bar::{self, Act},
    board::Board,
    drawing::{Drawing, Opened},
    error::{Error, Result},
    kept::{self, Copied},
    marks::{At, Tool},
    outline::{self, Scene},
    parts::{self, Choice, Word, list},
    steering,
    tools::{self, Keeps, Rack, Turn},
    upload, words,
};

const PICTURE: &str = "picture";
const OPTIONS: &str = "options";
const RAIL: f32 = 48.0;

#[derive(Clone)]
pub enum Message {
    Opened(Arc<Result<Opened>>),
    Pick(Tool),
    Turn(Turn),
    Erase,
    Stroke(Stroke),
    Paint,
    Typed(Written),
    Written,
    Cancel,
    Undo,
    Redo,
    Copy,
    CopyAsAWindow(Arc<[u8]>),
    Copied(Option<Arc<Error>>),
    Dropped(Arc<Error>),
    Upload,
    HandedOver(Option<Arc<Error>>),
    Save,
    SaveAs,
    Chosen(Arc<Result<Option<PathBuf>>>),
    Saved {
        number: u64,
        kept: Arc<Result<PathBuf>>,
    },
    Usual,
    Enter,
    Move(i32, i32),
    Size(i32, i32),
    Draw,
    Next(bool),
    Close,
    Discard,
    Icons(Option<Picture>, Option<Picture>),
    Weighs(Option<u64>),
    Looks(Look),
    Nothing,
}

#[derive(Debug, PartialEq, Eq)]
enum Closing {
    Now,
    AsksFirst,
    OnceDone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeadRoom {
    Words,
    Signs,
    Narrow,
}

#[derive(Clone, Copy, Debug)]
struct Looks {
    share: f32,
    is_fitted: bool,
}

pub struct Editor {
    path: PathBuf,
    drawing: Drawing,
    rack: Rack,
    keeps: Keeps,
    afterwards: Afterwards,
    uploads: bool,
    looks: Rc<Cell<Option<Looks>>>,
    over: Option<At>,
    failed: Option<String>,
    is_saving: bool,
    copies: u32,
    is_asking_where: bool,
    closes_once_done: bool,
    asked: Asked,
    icon: Option<Picture>,
    big_icon: Option<Picture>,
    has_asked_for_the_icon: bool,
    weight: Option<u64>,
    wide: f32,
    grown: f32,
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
            Act::Copy => Self::Copy,
            Act::Save => Self::Save,
            Act::SaveAs => Self::SaveAs,
            Act::Upload => Self::Upload,
            Act::Edit | Act::Usual => Self::Usual,
            Act::Leave => Self::Close,
        }
    }
}

impl Editor {
    pub fn of(path: PathBuf, pictures: &Pictures) -> Self {
        Self {
            path,
            drawing: Drawing::by(pictures, Tool::Arrow),
            rack: Rack::of(pictures).with_the_crop(),
            keeps: tools::keeps_nothing,
            afterwards: pictures.afterwards,
            uploads: pictures.uploads,
            looks: Rc::default(),
            over: None,
            failed: None,
            is_saving: false,
            copies: 0,
            is_asking_where: false,
            closes_once_done: false,
            asked: Asked::default(),
            icon: None,
            big_icon: None,
            has_asked_for_the_icon: false,
            weight: None,
            wide: 1100.0,
            grown: 1.0,
        }
    }

    #[must_use]
    pub fn kept_by(self, keeps: Keeps) -> Self {
        Self { keeps, ..self }
    }

    fn take(&mut self, opened: &Result<Opened>) {
        match opened {
            Ok(opened) => self.drawing.take(opened),
            Err(error) => self.failed = Some(error.to_string()),
        }
    }

    fn at(&self, across: f32, down: f32) -> Option<At> {
        let Rect { origin, size } = self.drawing.board.as_ref()?.crop();

        Some(At::new(
            origin.x as f32 + across * size.width as f32,
            origin.y as f32 + down * size.height as f32,
        ))
    }

    fn stroke(&mut self, stroke: Stroke, desk: &mut Desk<Message>) {
        match stroke {
            Stroke::Over { across, down } => self.over = self.at(across, down),

            Stroke::Begins { across, down } => {
                if let Some(at) = self.at(across, down) {
                    self.drawing.begin(at);
                }
            }

            Stroke::Goes { across, down } => {
                if let Some(at) = self.at(across, down) {
                    self.drawing.go(at, || desk.post().send(Message::Paint));
                }
            }

            Stroke::Ends => self.drawing.end(),
        }
    }

    fn save(&mut self, desk: &mut Desk<Message>) {
        self.drawing.settle();

        let Some(board) = &self.drawing.board else {
            return;
        };

        if !kept::can_be_written_over(&self.path) {
            self.ask_where(desk);
        } else if !board.is_unsaved() {
            desk.say(words::nothing_new_to_save());
        } else {
            self.keep(self.path.clone(), desk);
        }
    }

    fn keep(&mut self, path: PathBuf, desk: &mut Desk<Message>) {
        if self.is_saving {
            desk.say(words::still_saving());
            return;
        }

        let Some(board) = &self.drawing.board else {
            return;
        };
        let (flat, number) = (board.flat(), board.stands_at());
        let post = desk.post();

        self.is_saving = true;

        thread::spawn(move || {
            let kept = Arc::new(kept::saved(&flat.pixels(), &path));

            post.send(Message::Saved { number, kept });
        });
    }

    fn ask_where(&mut self, desk: &mut Desk<Message>) {
        if self.drawing.board.is_none() || self.is_asking_where {
            return;
        }

        let asked = self.asked.clone();
        let post = desk.post();
        let choosing = Choosing {
            parent: post.name_of_the_window(),
            ..asking::beside(&self.path)
        };

        self.is_asking_where = true;

        thread::spawn(move || {
            post.send(Message::Chosen(Arc::new(asking::chosen(&choosing, &asked))));
        });
    }

    fn copy(&mut self, desk: &mut Desk<Message>) {
        const UNTIL_THE_HISTORY_HAS_IT: Duration = Duration::from_millis(500);

        self.drawing.settle();

        let Some(board) = &self.drawing.board else {
            return;
        };
        let flat = board.flat();
        let post = desk.post();

        self.copies += 1;

        thread::spawn(move || match kept::copied(&flat.pixels()) {
            Ok(Copied::ByTheWindow(png)) => {
                post.send(Message::CopyAsAWindow(png));
                thread::sleep(UNTIL_THE_HISTORY_HAS_IT);
                post.send(Message::Copied(None));
            }

            Ok(Copied::Held(holder)) => {
                post.send(Message::Copied(None));

                if let Err(error) = kept::waited_for(holder) {
                    post.send(Message::Dropped(Arc::new(error)));
                }
            }

            Err(error) => {
                post.send(Message::Copied(Some(Arc::new(error))));
            }
        });
    }

    fn upload(&mut self, desk: &mut Desk<Message>) {
        self.drawing.settle();

        let Some(board) = self.drawing.board.as_ref().filter(|_| self.uploads) else {
            return;
        };
        let flat = board.flat();
        let post = desk.post();

        self.copies += 1;

        thread::spawn(move || match kept::for_a_program(&flat.pixels()) {
            Ok(path) => {
                let begun = upload::begins(&path);

                post.send(Message::HandedOver(None));

                if let Some(mut begun) = begun {
                    let _ = begun.wait();
                }
            }

            Err(error) => {
                post.send(Message::HandedOver(Some(Arc::new(error))));
            }
        });
    }

    fn closing(&self) -> Closing {
        if self.is_saving || self.copies > 0 {
            Closing::OnceDone
        } else if self.drawing.has_text()
            || self.drawing.board.as_ref().is_some_and(Board::is_unsaved)
        {
            Closing::AsksFirst
        } else {
            Closing::Now
        }
    }

    fn close_if_it_was_waiting(&mut self, desk: &mut Desk<Message>) {
        if std::mem::take(&mut self.closes_once_done) {
            self.asked_to_close(desk);
        }
    }

    fn leave(&self, desk: &mut Desk<Message>) {
        self.asked.stop();
        desk.close();
    }

    fn usual(&mut self, desk: &mut Desk<Message>) {
        match self.afterwards {
            Afterwards::SaveAndCopy => {
                self.save(desk);
                self.copy(desk);
            }

            Afterwards::Copy => self.copy(desk),
            Afterwards::Save | Afterwards::Edit => self.save(desk),
            Afterwards::Upload => self.upload(desk),
        }
    }

    fn over(&self) -> Option<Pen> {
        let crop = self.drawing.board.as_ref()?.crop();
        let cut = (self.drawing.brush.tool == Tool::Crop)
            .then(|| self.drawing.cut_out())
            .flatten();
        let shown = self.drawing.shown();
        let looks = Rc::clone(&self.looks);

        Some(Rc::new(move |picture, on| {
            let share = picture.width / crop.size.width.max(1) as f32;
            let is_fitted = on.clip.is_some_and(|view| {
                let (beside, below) = (view.width - picture.width, view.height - picture.height);

                beside.min(below) > -1.0 && (beside.min(below) < 1.0 || share > 0.999)
            });

            looks.set(Some(Looks { share, is_fitted }));

            let across = |x: f32| {
                picture.x
                    + (x - crop.origin.x as f32) * picture.width / crop.size.width.max(1) as f32
            };
            let down = |y: f32| {
                picture.y
                    + (y - crop.origin.y as f32) * picture.height / crop.size.height.max(1) as f32
            };

            if let Some(area) = cut {
                const DIM: f32 = 0.55;
                const BLACK: Rgb = Rgb::new(0, 0, 0);

                let left = across(area.origin.x as f32).round();
                let top = down(area.origin.y as f32).round();
                let right = across(area.right() as f32).round();
                let bottom = down(area.bottom() as f32).round();

                let part = vde_toolkit::widgets::Rect::new(left, top, right - left, bottom - top);

                for left_out in [
                    (picture.x, picture.y, picture.width, part.y - picture.y),
                    (
                        picture.x,
                        part.bottom(),
                        picture.width,
                        picture.bottom() - part.bottom(),
                    ),
                    (picture.x, part.y, part.x - picture.x, part.height),
                    (
                        part.right(),
                        part.y,
                        picture.right() - part.right(),
                        part.height,
                    ),
                ] {
                    let (x, y, width, height) = left_out;

                    if width > 0.0 && height > 0.0 {
                        let rect = vde_toolkit::widgets::Rect::new(x, y, width, height);

                        on.faded(rect, BLACK, DIM, 0.0);
                    }
                }

                let (accent, width) = (on.wear.accent, on.of(2.0).max(1.0));

                on.border(part, accent, 0.0, width);
            }

            let scene = Scene {
                picture: crop,
                on_the_screen: picture,
            };

            outline::draw(&shown, scene, on);
        }))
    }

    fn typed_on(&self, canvas: Canvas<Message>, crop: Rect) -> Element<Message> {
        let scene = move |on_the_screen| Scene {
            picture: crop,
            on_the_screen,
        };

        outline::typed_on(
            &self.drawing,
            Element::Canvas(canvas),
            scene,
            Message::Typed,
            Message::Written,
        )
    }

    fn head_room(&self) -> HeadRoom {
        const ALWAYS: f32 = RAIL + 590.0;
        const DEEDS: f32 = 122.0;
        const A_DEED: f32 = 34.0;
        const A_VALUE: f32 = 37.0;
        const WORDS_LEFT_OUT: f32 = 92.0;
        const ROOM_LEFT_OUT: f32 = 28.0;

        let (values, words) = match self.drawing.brush_for_options().tool {
            Tool::Box => (4.0, 233.0),
            Tool::Ellipse => (3.0, 125.0),
            Tool::Pen | Tool::Arrow | Tool::Line => (2.0, 110.0),
            _ => (1.0, 90.0),
        };

        let always = ALWAYS + if self.uploads { A_DEED } else { 0.0 };
        let in_words = always + values * A_VALUE + (DEEDS + words) * self.grown;
        let in_signs = in_words - ROOM_LEFT_OUT - WORDS_LEFT_OUT * self.grown;

        if self.wide >= in_words {
            HeadRoom::Words
        } else if self.wide >= in_signs {
            HeadRoom::Signs
        } else {
            HeadRoom::Narrow
        }
    }

    fn rail(&self) -> Element<Message> {
        const ABOVE: f32 = 8.0;

        Area {
            ground: Ground::Bar,
            wide: Wide::Fixed(RAIL),
            around: ((RAIL - parts::TOOL.0) / 2.0, ABOVE),
            is_from_the_top: true,
            ..Area::of(
                "tools",
                Element::close(bar::tools(&self.rack, &self.drawing, false)),
            )
        }
        .into()
    }

    fn head(&self) -> Element<Message> {
        const LEAST: f32 = 48.0;
        const BEFORE: f32 = 7.0;
        const AFTER: f32 = 10.0;

        let room = self.head_room();
        let options = bar::options(&self.rack, &self.drawing, 18.0);

        let first = match options {
            Some(_) if room == HeadRoom::Narrow => self.options_when_narrow(),
            Some(options) => options.in_one_row(),
            None => Vec::new(),
        };
        let all = first
            .into_iter()
            .chain([Element::Spread])
            .chain(self.deeds(room))
            .collect();

        Area {
            least: LEAST,
            ..Area::of(
                "head",
                Element::with_room(
                    Room {
                        before: BEFORE,
                        after: AFTER,
                        ..Room::default()
                    },
                    Element::apart(2, all),
                ),
            )
        }
        .into()
    }

    fn options_when_narrow(&self) -> Vec<Element<Message>> {
        const SIDE: f32 = 18.0;

        let brush = self.drawing.brush_for_options();
        let about = words::options();
        let sign = |icon, side| Word::sign(icon, side, about, Some(Message::Nothing)).element();

        let colour = || parts::dot((brush.colour, about), SIDE, false, Message::Nothing);
        let weight = || {
            let icon = match brush.thickness {
                Stroked::Thin => Icon::SmallDot,
                Stroked::Medium => Icon::MiddleDot,
                Stroked::Thick => Icon::BigDot,
            };

            sign(icon, SIDE)
        };

        let line = if brush.is_dashed {
            Icon::Dashes
        } else {
            Icon::Minus
        };
        let all = match brush.tool {
            Tool::Pixelate | Tool::Blur => vec![sign(Icon::Sliders, 16.0)],
            Tool::Text => vec![colour(), sign(Icon::Bold, 16.0)],
            Tool::Number | Tool::Highlighter => vec![colour(), weight()],
            _ => vec![colour(), weight(), sign(line, 14.0)],
        };

        vec![Element::apart(2, all).raises(OPTIONS)]
    }

    fn deeds(&self, room: HeadRoom) -> Vec<Element<Message>> {
        let board = self.drawing.board.as_ref();
        let ready = |message: Message| board.map(|_| message);
        let worded = |text: &str| {
            if room == HeadRoom::Words {
                text.to_owned()
            } else {
                String::new()
            }
        };
        let undo = Word::sign(
            Icon::Undo,
            16.0,
            format!("{}\tCtrl+Z", common::undo()),
            board
                .is_some_and(|board| board.can_undo())
                .then_some(Message::Undo),
        );
        let redo = Word::sign(
            Icon::Redo,
            16.0,
            format!("{}\tCtrl+Shift+Z", common::redo()),
            board
                .is_some_and(|board| board.can_redo())
                .then_some(Message::Redo),
        );

        let copy = Word {
            text: worded(common::copy()),
            ..Word::sign(
                Icon::Copy,
                16.0,
                format!("{}\tCtrl+C", words::copy_the_picture()),
                ready(Message::Copy),
            )
        };
        let save = [
            Element::blank(2.0, 1.0),
            parts::main(None, (common::save(), "Ctrl+S"), ready(Message::Save)),
        ];

        if room == HeadRoom::Narrow {
            let more = Word {
                menu: Some(list(self.more())),
                ..Word::sign(Icon::More, 18.0, words::more(), None)
            };

            return [undo.element(), copy.element(), more.element()]
                .into_iter()
                .chain(save)
                .collect();
        }

        let save_as = Word {
            text: worded(words::save_as_more()),
            ..Word::sign(
                Icon::SaveAs,
                16.0,
                format!("{}\tCtrl+Shift+S", words::save_as()),
                ready(Message::SaveAs),
            )
        };

        let uploads = self.uploads.then(|| {
            Word::sign(
                Icon::Upload,
                16.0,
                format!("{}\tCtrl+U", words::upload()),
                ready(Message::Upload),
            )
            .element()
        });

        [
            undo.element(),
            redo.element(),
            parting(),
            copy.element(),
            save_as.element(),
        ]
        .into_iter()
        .chain(uploads)
        .chain(save)
        .collect()
    }

    fn more(&self) -> Vec<Choice<Message>> {
        let choice = |icon, text: &str, chord: &str, means| Choice {
            icon,
            text: text.to_owned(),
            chord: Some(chord.to_owned()),
            means,
        };

        let uploads = self
            .uploads_besides()
            .then(|| choice(Icon::Upload, words::upload(), "ctrl+u", Message::Upload));

        [
            choice(Icon::Redo, common::redo(), "ctrl+shift+z", Message::Redo),
            choice(
                Icon::SaveAs,
                words::save_as_more(),
                "ctrl+shift+s",
                Message::SaveAs,
            ),
            choice(
                self.usual_sign(),
                self.usual_told(),
                "enter",
                Message::Usual,
            ),
        ]
        .into_iter()
        .chain(uploads)
        .collect()
    }

    fn uploads_besides(&self) -> bool {
        self.uploads && self.afterwards != Afterwards::Upload
    }

    fn usual_sign(&self) -> Icon {
        if self.afterwards == Afterwards::Upload {
            Icon::Upload
        } else {
            Icon::Check
        }
    }

    fn usual_told(&self) -> &'static str {
        match self.afterwards {
            Afterwards::SaveAndCopy => words::save_and_copy(),
            Afterwards::Copy => common::copy(),
            Afterwards::Save | Afterwards::Edit => common::save(),
            Afterwards::Upload => words::upload(),
        }
    }

    fn told_of_the_picture(&self, crop: Rect) -> String {
        let size = steering::told_size(crop.size);
        let kind = self
            .path
            .extension()
            .map(|kind| kind.to_string_lossy().to_uppercase())
            .unwrap_or_default();

        let about = [Some(kind), self.weight.map(vde_words::sized)]
            .into_iter()
            .flatten()
            .filter(|told| !told.is_empty())
            .collect::<Vec<_>>()
            .join(", ");

        if about.is_empty() {
            size
        } else {
            format!("{size} · {about}")
        }
    }

    fn foot(&self, crop: Rect) -> Element<Message> {
        const LEAST: f32 = 40.0;
        const WIDE: f32 = 50.0;
        const TALL: f32 = 18.0;
        const WHOLE: f32 = 100.0;

        let seen = Rc::clone(&self.looks);
        let zoom = Element::Drawn(Drawn {
            wide: Some(WIDE * self.grown),
            tall: TALL,
            draw: Rc::new(move |rect, on| {
                let Some(Looks { share, is_fitted }) = seen.get() else {
                    return;
                };

                let told = if is_fitted {
                    words::fit().to_owned()
                } else {
                    words::percent((share * WHOLE).round())
                };
                let (text, ground) = (on.wear.text, on.wear.ground);

                on.right(rect, &told, Ink::of(text, ground));
            }),
        });
        let looks = [
            (words::fit(), Look::Fitted),
            (words::actual_size(), Look::PixelByPixel),
        ]
        .map(|(text, look)| Choice {
            icon: Icon::Blank,
            text: text.to_owned(),
            chord: None,
            means: Message::Looks(look),
        });

        Area {
            least: LEAST,
            ..Area::of(
                "foot",
                Element::with_room(
                    Room {
                        before: 14.0,
                        after: 8.0,
                        ..Room::default()
                    },
                    Element::apart(
                        2,
                        vec![
                            Element::toned(self.told_of_the_picture(crop), Tone::Faint),
                            Element::Spread,
                            parts::value_of(("zoom", words::zoom()), zoom, list(looks.into())),
                        ],
                    ),
                ),
            )
        }
        .into()
    }

    fn page(&self) -> Element<Message> {
        const AROUND: (f32, f32) = (14.0, 4.0);

        let Some(board) = &self.drawing.board else {
            let told = match &self.failed {
                Some(why) => Element::toned(why.clone(), Tone::Danger),
                None => Element::toned(words::opening_the_picture(), Tone::Faint),
            };

            return Element::stacked(vec![
                self.head(),
                Element::Spread,
                Element::middle(told),
                Element::Spread,
            ]);
        };

        let crop = board.crop();
        let canvas = Canvas {
            key: PICTURE.to_owned(),
            size: crop.size,
            tall: 0.0,
            pieces: board.pieces().into(),
            closer: None,
            under: None,
            over: self.over(),
            hand: Hand::Draws(Rc::new(Message::Stroke)),
            gives: None,
            lies_in: None,
        };
        let (beside, above) = AROUND;

        Element::stacked(vec![
            self.head(),
            Element::around(
                beside,
                above,
                self.typed_on(canvas, crop)
                    .called(words::picture_by_keys())
                    .spoken(
                        self.drawing
                            .marked()
                            .map(|(tool, area)| steering::told_of_a_mark(tool, area))
                            .unwrap_or_default(),
                    ),
            ),
            self.foot(crop),
        ])
    }

    fn weighs(path: PathBuf, desk: &Desk<Message>) {
        let post = desk.post();

        thread::spawn(move || {
            post.send(Message::Weighs(
                fs::metadata(path).ok().map(|known| known.len()),
            ))
        });
    }
}

impl App for Editor {
    type Message = Message;

    fn title(&self) -> String {
        let name = name_of(&self.path);

        if self.closing() == Closing::AsksFirst {
            words::title_not_saved(name)
        } else {
            name
        }
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::screenshot(),
            sentence: words::about_sentence(),
            picture: self.big_icon.clone(),
        })
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        const SIDE: u32 = 32;
        const BIG_SIDE: u32 = 96;

        self.grown = settings.text.size as f32;

        if self.has_asked_for_the_icon {
            return;
        }

        self.has_asked_for_the_icon = true;

        let post = desk.post();
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: None,
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };

        thread::spawn(move || {
            post.send(Message::Icons(
                vde_programs::icon_of(own_icons::SHOT, &dress, SIDE),
                vde_programs::icon_of(own_icons::SHOT, &dress, BIG_SIDE),
            ))
        });
    }

    fn pointer(&self) -> &'static str {
        self.over.and_then(|at| self.drawing.pointer(at)).unwrap_or(
            if self.drawing.brush.tool == Tool::Select {
                "default"
            } else {
                "crosshair"
            },
        )
    }

    fn size(&self) -> Size {
        Size {
            width: 1100,
            height: 760,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 520,
            height: 420,
        }
    }

    fn view(&self) -> Element<Message> {
        Element::framed(Frame {
            aside: None,
            head: None,
            body: Element::Several(Way::Joined, vec![self.rail(), self.page()]),
            foot: None,
        })
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        const WIDE: f32 = 320.0;
        const TALLEST: f32 = 160.0;

        let options = bar::options(&self.rack, &self.drawing, 20.0).filter(|_| name == OPTIONS)?;

        Some(Leaf {
            view: options.within_a_leaf(),
            wide: WIDE,
            tallest: TALLEST,
        })
    }

    fn menu(&self) -> Vec<Vec<Entry<Message>>> {
        if self.drawing.board.is_none() {
            return Vec::new();
        }

        let entry = |icon, text: &str, chord: &str, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: vec![chord.to_owned()],
            marked: None,
        };
        let chosen = self.drawing.has_chosen().then(|| {
            vec![entry(
                Icon::Trash,
                words::remove_it(),
                "delete",
                Message::Erase,
            )]
        });

        let uploads = self
            .uploads_besides()
            .then(|| entry(Icon::Upload, words::upload(), "ctrl+u", Message::Upload));

        [
            [
                entry(Icon::Copy, common::copy(), "ctrl+c", Message::Copy),
                entry(
                    Icon::SaveAs,
                    words::save_as_more(),
                    "ctrl+shift+s",
                    Message::SaveAs,
                ),
                entry(
                    self.usual_sign(),
                    self.usual_told(),
                    "enter",
                    Message::Usual,
                ),
            ]
            .into_iter()
            .chain(uploads)
            .collect(),
            vec![
                entry(Icon::Undo, common::undo(), "ctrl+z", Message::Undo),
                entry(Icon::Redo, common::redo(), "ctrl+shift+z", Message::Redo),
            ],
        ]
        .into_iter()
        .chain(chosen)
        .collect()
    }

    fn is_fitted(&mut self, width: f32, _height: f32) -> bool {
        let before = self.head_room();

        self.wide = width;
        before != self.head_room()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let path = self.path.clone();
        let post = desk.post();

        Self::weighs(path.clone(), desk);
        thread::spawn(move || post.send(Message::Opened(Arc::new(opened(&path)))));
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

        self.drawing.hold(held.has(Modifiers::SHIFT), || {
            desk.post().send(Message::Paint)
        });
        Heeded::Anew
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Opened(opened) => self.take(&opened),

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

            Message::Erase => self.drawing.erase(),
            Message::Stroke(stroke) => self.stroke(stroke, desk),
            Message::Paint => self.drawing.paint(),
            Message::Typed(Written { field, composing }) => self.drawing.write(field, composing),
            Message::Written => self.drawing.settle(),
            Message::Cancel => self.drawing.cancel(),

            Message::Move(across, down) => {
                self.drawing.steers((across, down), false);
            }

            Message::Size(across, down) => {
                self.drawing.steers((across, down), true);
            }

            Message::Draw => {
                if self.drawing.is_put_down() {
                    self.drawing.settle();
                } else if let Some(crop) = self.drawing.board.as_ref().map(Board::crop) {
                    self.drawing.puts_down(crop);
                }
            }

            Message::Next(is_forward) => self.drawing.chooses(is_forward),

            Message::Enter => {
                if self.drawing.is_put_down() {
                    self.drawing.settle();
                } else {
                    self.usual(desk);
                }
            }

            Message::Undo => self.drawing.undo(),
            Message::Redo => self.drawing.redo(),
            Message::Copy => self.copy(desk),
            Message::CopyAsAWindow(png) => desk.copy_a_picture(png),

            Message::Copied(failed) => {
                self.copies = self.copies.saturating_sub(1);

                match failed {
                    Some(error) => {
                        self.closes_once_done = false;
                        desk.say(error.to_string());
                    }

                    None => {
                        desk.say(words::copied());
                        self.close_if_it_was_waiting(desk);
                    }
                }
            }

            Message::Dropped(error) => desk.say(error.to_string()),
            Message::Upload => self.upload(desk),

            Message::HandedOver(failed) => {
                self.copies = self.copies.saturating_sub(1);

                match failed {
                    Some(error) => {
                        self.closes_once_done = false;
                        desk.say(error.to_string());
                    }

                    None => self.close_if_it_was_waiting(desk),
                }
            }

            Message::Save => self.save(desk),

            Message::SaveAs => {
                self.drawing.settle();
                self.ask_where(desk);
            }

            Message::Chosen(chosen) => {
                self.is_asking_where = false;

                match &*chosen {
                    Ok(Some(path)) => self.keep(path.clone(), desk),
                    Ok(None) => {}
                    Err(error) => desk.say(error.to_string()),
                }
            }

            Message::Saved { number, kept } => {
                self.is_saving = false;

                match &*kept {
                    Ok(path) => {
                        self.path.clone_from(path);

                        if let Some(board) = &mut self.drawing.board {
                            board.is_saved_at(number);
                        }

                        Self::weighs(path.clone(), desk);
                        desk.say(words::saved_as(name_of(path)));
                        self.close_if_it_was_waiting(desk);
                    }

                    Err(error) => {
                        self.closes_once_done = false;
                        desk.say(error.to_string());
                    }
                }
            }

            Message::Usual => self.usual(desk),
            Message::Close => self.asked_to_close(desk),
            Message::Discard => self.leave(desk),

            Message::Icons(icon, big_icon) => {
                self.icon = icon;
                self.big_icon = big_icon;
            }

            Message::Weighs(weight) => self.weight = weight,
            Message::Looks(look) => desk.look(PICTURE, look),
            Message::Nothing => {}
        }
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        match self.closing() {
            Closing::Now => self.leave(desk),

            Closing::OnceDone => {
                self.closes_once_done = true;
                desk.say(words::closing_in_a_moment());
            }

            Closing::AsksFirst => desk.ask(
                Question::new(
                    words::close_without_saving_question().to_owned(),
                    words::marks_are_lost().to_owned(),
                    words::close_without_saving(),
                    Message::Discard,
                )
                .or(words::keep_editing())
                .unless_sure(),
            ),
        }
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let shifted = |key| Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key);

        let mut commands = vec![
            Command::new(Icon::Undo, common::undo(), Message::Undo).on(control(Key::Letter('z'))),
            Command::new(Icon::Redo, common::redo(), Message::Redo).on(shifted(Key::Letter('z'))),
            Command::new(Icon::Copy, words::copy_the_picture(), Message::Copy)
                .on(control(Key::Letter('c'))),
            Command::new(Icon::Save, common::save(), Message::Save).on(control(Key::Letter('s'))),
            Command::new(Icon::SaveAs, words::save_as(), Message::SaveAs)
                .on(shifted(Key::Letter('s'))),
            Command::new(Icon::Close, words::stop_drawing(), Message::Cancel)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ];

        if self.uploads {
            commands.push(
                Command::new(Icon::Upload, words::upload(), Message::Upload)
                    .on(control(Key::Letter('u'))),
            );
        }

        if self.drawing.has_chosen() {
            for key in [Key::Delete, Key::Backspace] {
                commands.push(
                    Command::new(Icon::Trash, words::remove_chosen(), Message::Erase)
                        .on(Chord::new(Modifiers::NONE, key)),
                );
            }
        }

        if self.drawing.writing.is_some() {
            return commands;
        }

        commands.push(
            Command::new(Icon::Check, words::finish(), Message::Enter)
                .on(Chord::new(Modifiers::NONE, Key::Enter)),
        );

        if self.drawing.is_put_down() || self.drawing.has_chosen() {
            commands.extend(steering::arrows(Message::Move, Message::Size));
        }

        if self.drawing.has_marks() {
            commands.extend(steering::choosing(Message::Next));
        }

        if self.drawing.brush.tool != Tool::Select {
            commands.push(steering::putting_down(Message::Draw));
        }

        for tool in self
            .rack
            .groups(self.drawing.brush.tool)
            .into_iter()
            .flat_map(|group| group.members)
        {
            let (icon, name, key) = tools::told(tool);

            commands.push(
                Command::new(icon, name, Message::Pick(tool))
                    .on(Chord::new(Modifiers::NONE, Key::Letter(key))),
            );
        }

        commands
    }
}

pub fn run(path: PathBuf) -> Result<()> {
    let pictures = Settings::load().unwrap_or_default().pictures;
    let can_upload = upload::can_be_offered(&pictures);

    let pictures = pictures.with_uploads(can_upload);

    let editor = Editor::of(path, &pictures).kept_by(tools::remember);

    Ok(vde_toolkit::run(editor)?)
}

fn opened(path: &Path) -> Result<Opened> {
    const SIDE_OF_A_DRAWING: u32 = 4096;

    let picture = vde_picture::read_outside(path, SIDE_OF_A_DRAWING, false)?;

    Ok(Opened::of(&picture.copied()))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, sync::Arc};

    use parking_lot::Mutex;
    use vde_core::{Pixels, Rect, Size};
    use vde_toolkit::{
        App, Desk, Stroke, Written, config::Pictures, render::Fonts, widgets::TextField,
    };

    use super::{Closing, Editor, HeadRoom, Message, Opened};
    use crate::{
        board::{tests::striped, tiled},
        marks::Tool,
    };

    const SIZE: Size = Size {
        width: 400,
        height: 300,
    };

    fn editor() -> Editor {
        let mut editor = Editor::of(PathBuf::from("/nowhere/a.png"), &Pictures::default());
        let opened = Opened {
            size: SIZE,
            measured: SIZE,
            tiles: tiled(&striped(SIZE)),
            fonts: Arc::new(Mutex::new(Fonts::default())),
        };

        told(&mut editor, [Message::Opened(Arc::new(Ok(opened)))]);
        editor
    }

    fn told(editor: &mut Editor, messages: impl IntoIterator<Item = Message>) {
        let mut desk = Desk::default();

        for message in messages {
            editor.update(message, &mut desk);
        }
    }

    #[test]
    fn the_head_gives_up_its_words_before_it_gives_up_what_can_be_changed() {
        let mut editor = editor();
        let room = |editor: &mut Editor, tool, wide| {
            told(editor, [Message::Pick(tool)]);
            editor.is_fitted(wide, 700.0);
            editor.head_room()
        };

        assert_eq!(room(&mut editor, Tool::Arrow, 1100.0), HeadRoom::Words);
        assert_eq!(room(&mut editor, Tool::Box, 1100.0), HeadRoom::Signs);
        assert_eq!(room(&mut editor, Tool::Box, 1200.0), HeadRoom::Words);
        assert_eq!(room(&mut editor, Tool::Arrow, 520.0), HeadRoom::Narrow);

        editor.grown = 1.5;

        assert_eq!(room(&mut editor, Tool::Box, 1100.0), HeadRoom::Narrow);
    }

    fn typed_in(text: &str) -> Message {
        Message::Typed(Written {
            field: TextField::with(text),
            composing: String::new(),
        })
    }

    fn dragged(editor: &mut Editor, from: (f32, f32), to: (f32, f32)) {
        let shares = |(x, y): (f32, f32)| {
            let crop = editor.drawing.board.as_ref().unwrap().crop().size;

            (x / crop.width as f32, y / crop.height as f32)
        };
        let ((across, down), (to_across, to_down)) = (shares(from), shares(to));

        told(
            editor,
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

    fn shown(editor: &Editor) -> Pixels {
        editor.drawing.board.as_ref().unwrap().flat().pixels()
    }

    #[test]
    fn what_is_dragged_is_marked_and_taken_back_again() {
        let mut editor = editor();

        assert_eq!(editor.closing(), Closing::Now);
        assert_eq!(editor.title(), "a.png");

        dragged(&mut editor, (10.0, 10.0), (200.0, 150.0));

        assert_ne!(shown(&editor), striped(SIZE));
        assert_eq!(editor.closing(), Closing::AsksFirst);
        assert_eq!(editor.title(), "a.png (unsaved)");

        told(&mut editor, [Message::Undo]);

        assert_eq!(shown(&editor), striped(SIZE));
        assert_eq!(editor.closing(), Closing::Now);

        told(&mut editor, [Message::Redo]);

        assert_ne!(shown(&editor), striped(SIZE));
    }

    #[test]
    fn a_drag_with_the_crop_keeps_what_was_dragged_over_and_strokes_go_by_it() {
        let mut editor = editor();

        told(&mut editor, [Message::Pick(Tool::Crop)]);
        dragged(&mut editor, (300.0, 250.0), (100.0, 50.0));

        assert_eq!(
            editor.drawing.board.as_ref().unwrap().crop(),
            Rect::new(100, 50, 200, 200)
        );

        dragged(&mut editor, (100.0, 100.0), (101.0, 101.0));

        assert_eq!(
            shown(&editor).size,
            Size {
                width: 200,
                height: 200,
            }
        );

        told(&mut editor, [Message::Pick(Tool::Pen)]);
        dragged(&mut editor, (0.0, 100.0), (200.0, 100.0));

        let pixels = shown(&editor);
        let middle = (100 * 200 + 100) * 4;

        assert_eq!(pixels.bytes[middle..middle + 3], [0x4d, 0x48, 0xe5]);
    }

    #[test]
    fn a_picture_is_marked_and_cut_by_the_keys_alone() {
        let mut editor = editor();

        told(
            &mut editor,
            [
                Message::Pick(Tool::Line),
                Message::Draw,
                Message::Move(0, -10),
                Message::Size(10, 0),
            ],
        );

        assert_eq!(
            editor.drawing.marked(),
            Some((Tool::Line, Rect::new(150, 140, 110, 0)))
        );
        assert_eq!(editor.closing(), Closing::Now);

        told(&mut editor, [Message::Enter]);

        assert_eq!(editor.closing(), Closing::AsksFirst);
        assert_ne!(shown(&editor), striped(SIZE));

        told(
            &mut editor,
            [Message::Pick(Tool::Crop), Message::Draw, Message::Enter],
        );

        assert_eq!(
            shown(&editor).size,
            Size {
                width: 100,
                height: 75,
            }
        );
    }

    #[test]
    fn text_is_marked_as_it_is_typed_kept_by_enter_and_dropped_by_escape() {
        let mut editor = editor();
        let click = |editor: &mut Editor| {
            told(
                editor,
                [
                    Stroke::Begins {
                        across: 0.25,
                        down: 0.5,
                    },
                    Stroke::Ends,
                ]
                .map(Message::Stroke),
            );
        };

        told(&mut editor, [Message::Pick(Tool::Text)]);
        click(&mut editor);
        told(&mut editor, [typed_in("Hi")]);

        let typed = shown(&editor);

        assert_ne!(typed, striped(SIZE));
        assert_eq!(editor.closing(), Closing::AsksFirst);

        told(&mut editor, [Message::Cancel]);

        assert_eq!(shown(&editor), striped(SIZE));
        assert_eq!(editor.closing(), Closing::Now);

        click(&mut editor);
        told(&mut editor, [typed_in("Hi"), Message::Written]);

        assert_eq!(shown(&editor), typed);
        assert!(editor.drawing.writing.is_none());
        assert!(editor.drawing.board.as_ref().unwrap().can_undo());

        click(&mut editor);
        told(&mut editor, [Message::Written]);
        told(&mut editor, [Message::Undo]);

        assert_eq!(shown(&editor), striped(SIZE));
    }

    #[test]
    fn what_is_saved_is_no_longer_asked_about_and_a_window_waits_for_saving_and_copying() {
        let folder = env::temp_dir().join(format!("vde-shot-editor-{}", process::id()));
        let path = folder.join("b.png");

        fs::create_dir_all(&folder).unwrap();

        let mut editor = editor();

        editor.path.clone_from(&path);
        dragged(&mut editor, (10.0, 10.0), (200.0, 150.0));

        let number = editor.drawing.board.as_ref().unwrap().stands_at();

        editor.is_saving = true;

        assert_eq!(editor.closing(), Closing::OnceDone);

        told(
            &mut editor,
            [Message::Saved {
                number,
                kept: Arc::new(Ok(path.clone())),
            }],
        );

        assert_eq!(editor.closing(), Closing::Now);

        editor.copies = 1;
        told(&mut editor, [Message::CopyAsAWindow([7].as_slice().into())]);

        assert_eq!(editor.closing(), Closing::OnceDone);

        told(&mut editor, [Message::Copied(None)]);

        assert_eq!(editor.closing(), Closing::Now);

        fs::remove_dir_all(folder).unwrap();
    }
}
