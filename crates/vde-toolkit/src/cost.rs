use std::{
    cell::Cell as Counted,
    env, fmt,
    hint::black_box,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use allocation_counter::measure;
use rustix::event::{PollFd, PollFlags, poll};
use vde_color::Display;
use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers, Rgb, Size};
use vde_document::{Action, Document, Ending};
use vde_render::{
    Canvas, CellCursor, CellCursorShape, CellLetter, CellPlace, CellRow, CellText, Cells, Framed,
    Half, Onto, Renderer,
};
use vde_wayland::{Margins, Pointed, PointerButton, Shown};
use vde_widgets::{Entry, Icon, Lettered, Measure, Mover, POINTS_OF_A_CELL, Shape, Stand, Tiles};

use crate::{
    app::App,
    desk::Desk,
    element::{Aside, Cell, Column, Element, Frame, Item, Line, Many, Setting, Tone},
    extent::Extent,
    face::Face,
    grid::{Grid, GridDown, GridSaid, GridScroll},
    offscreen::Offscreen,
    page::Page,
    picking::{Chosen, Picks},
    stage::{Picture, Staged, staged},
};

const FRAMES: usize = 90;
const WARMING: usize = 10;
const A_FRAME: Duration = Duration::from_micros(6944);
const A_WINDOW: (u32, u32) = (1280, 800);
const SEEN_THROUGH: f32 = 0.25;

#[derive(Clone, Debug)]
enum Said {
    Nothing,
    Typed(String),
    Edit(Action),
    Fits(GridSaid),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Settings,
    Few,
    AHundredThousand,
    Icons,
    Table,
    Editor,
    Terminal,
}

type Happens = fn(&mut Face<Costed>, usize, Instant);

struct Costed {
    kind: Kind,
    typed: String,
    document: Document,
    place: CellPlace,
    cells: Rc<Cells>,
    views: Counted<usize>,
}

struct Camera {
    renderer: Renderer,
    canvas: Canvas,
    size: Size,
    mover: Mover,
    half: Half,
    can_be_shown: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Took {
    event: Duration,
    view: Duration,
    layout: Duration,
    staging: Duration,
    drawing: Duration,
    card: Duration,
    made_by_the_event: u64,
    made_by_the_frame: u64,
}

struct Row<'a> {
    name: &'a str,
    took: &'a [Took],
}

impl Took {
    fn on_the_processor(&self) -> Duration {
        self.event + self.staging + self.drawing
    }
}

fn median_and_worst<T: Copy + Ord>(all: impl Iterator<Item = T>) -> (T, T) {
    let mut all: Vec<T> = all.collect();

    all.sort_unstable();
    (all[all.len() / 2], all[all.len() - 1])
}

impl fmt::Display for Row<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, took } = self;

        write!(formatter, "{name:30}")?;

        for of in [
            |took: &Took| took.view,
            |took: &Took| took.layout,
            |took: &Took| took.event,
            |took: &Took| took.staging,
            |took: &Took| took.drawing,
            |took: &Took| took.card,
        ] {
            let (median, _) = median_and_worst(took.iter().map(of));

            write!(formatter, "{:>8}", median.as_micros())?;
        }

        let (median, worst) = median_and_worst(took.iter().map(Took::on_the_processor));
        let (by_the_event, _) = median_and_worst(took.iter().map(|took| took.made_by_the_event));
        let (by_the_frame, _) = median_and_worst(took.iter().map(|took| took.made_by_the_frame));

        write!(
            formatter,
            " |{:>8}{:>8} |{by_the_event:>8}{by_the_frame:>8}",
            median.as_micros(),
            worst.as_micros()
        )
    }
}

fn lettered() -> Lettered {
    Lettered {
        family: Arc::from(""),
        points: POINTS_OF_A_CELL,
        weight: 400,
        bold_weight: 700,
        bold: None,
        features: Arc::default(),
        letter_spacing: 0.0,
        line_spacing: 0.0,
        joins: false,
    }
}

fn flooded(nth: usize) -> Cells {
    const ROWS: usize = 46;
    const COLUMNS: u16 = 150;

    let letters = |row: usize| {
        (0..COLUMNS).filter_map(move |column| {
            let letter = char::from(b'!' + ((row * 7 + usize::from(column) * 3) % 90) as u8);

            (column % 9 != 0).then(|| CellLetter {
                columns: column..column + 1,
                text: CellText::Letter(letter),
                colour: Rgb::new((row * 40 % 255) as u8, 200, 90),
                behind: Rgb::new(0, 0, 0),
                is_bold: row.is_multiple_of(5),
                is_slanted: false,
                has_room_beside: false,
            })
        })
    };

    Cells {
        rows: (0..ROWS)
            .map(|row| {
                Arc::new(CellRow {
                    letters: letters(row + nth * ROWS).collect(),
                    ..CellRow::default()
                })
            })
            .collect(),
        columns: COLUMNS,
        lettered: lettered(),
        shift: 0.0,
        cursor: Some(CellCursor {
            row: 2,
            columns: 3..4,
            shape: CellCursorShape::Block,
            colour: Rgb::new(255, 255, 255),
            letter: Rgb::new(0, 0, 0),
        }),
        pictures: Vec::new(),
    }
}

impl Costed {
    fn of(kind: Kind) -> Self {
        const LINE: &str = "    let value = call(\"text\", 42); // and some words beside it\n";

        let text = if kind == Kind::Editor {
            LINE.repeat(20_000)
        } else {
            String::new()
        };

        Self {
            kind,
            typed: String::new(),
            document: Document::of(text.as_str().into(), Ending::default()),
            place: CellPlace::new(),
            cells: Rc::new(flooded(0)),
            views: Counted::new(0),
        }
    }

    fn groups(&self) -> Vec<Element<Said>> {
        const ABOUT: &str = "What this does is told here in a sentence of some length";

        let row = |group: usize, nth: usize| {
            let name = format!("Setting {group}.{nth} of the page");
            let control = match nth % 5 {
                0 => Setting::Switch {
                    is_on: group.is_multiple_of(2),
                    turned: Said::Nothing,
                },

                1 => Setting::Choice {
                    options: ["Small", "Usual", "Large"]
                        .map(|name| (name.to_owned(), Said::Nothing))
                        .to_vec(),
                    chosen: Some(1),
                },

                2 => Setting::Press {
                    text: "Choose a folder".to_owned(),
                    means: Some(Said::Nothing),
                },

                3 => Setting::Told("As the desktop has it".to_owned()),

                _ => Setting::Switch {
                    is_on: true,
                    turned: Said::Nothing,
                },
            };

            Element::setting(name, ABOUT, control, None)
        };

        (0..8)
            .map(|group| {
                let rows = (0..7).map(|nth| row(group, nth)).collect();

                Element::gliding(
                    format!("group {group}"),
                    Element::column(vec![
                        Element::heading(format!("Group {group}")),
                        Element::prose(ABOUT.repeat(3), Tone::Faint),
                        Element::Rows(rows),
                    ]),
                )
            })
            .collect()
    }

    fn many(
        count: usize,
        (wide, tall): (Option<f32>, f32),
        made: fn(usize) -> Element<Said>,
    ) -> Element<Said> {
        Element::Many(Many {
            count,
            wide,
            tall,
            is_a_table: false,
            made: Rc::new(made),
            picks: Some(Picks {
                chosen: Rc::new(Chosen::only(1)),
                has_the_keys: true,
                said: Rc::new(|_| Said::Nothing),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: Some(Rc::new(|place| place as u64)),
        })
    }

    fn item(place: usize) -> Element<Said> {
        Element::Item(Item {
            icon: Some(Icon::File),
            picture: None,
            text: format!("Entry {place} of the list"),
            tone: Tone::Plain,
            about: format!("{place} kB"),
            is_chosen: place == 1,
            means: Some(Said::Nothing),
            menu: None,
        })
    }

    fn line(place: usize) -> Element<Said> {
        Element::Line(Line {
            icon: Icon::File,
            picture: None,
            side: 20.0,
            text: format!("A file with the number {place}.txt"),
            tone: Tone::Plain,
            after: None,
            ends_with: None,
            columns: vec![
                Column {
                    text: format!("{} kB", place * 3),
                    tone: Tone::Plain,
                    wide: 90.0,
                    is_at_the_end: true,
                },
                Column {
                    text: format!("{}. May 2026, 12:{:02}", place % 28, place % 60),
                    tone: Tone::Faint,
                    wide: 180.0,
                    is_at_the_end: false,
                },
            ],
            is_chosen: false,
            means: None,
            menu: None,
        })
    }

    fn cell(place: usize) -> Element<Said> {
        Element::Cell(Cell {
            name: format!("Picture number {place} of a holiday.jpg"),
            icon: Icon::Image,
            picture: None,
            side: 64.0,
            tone: Tone::Plain,
            is_chosen: false,
            means: None,
            menu: None,
        })
    }

    fn body(&self) -> Element<Said> {
        const A_LOT: usize = 100_000;

        let listed = |count, room, made| Element::scrolled("list", Self::many(count, room, made));

        match self.kind {
            Kind::Settings => Element::scrolled(
                "page",
                Element::around(36.0, 24.0, Element::page(Element::column(self.groups()))),
            ),

            Kind::Few => listed(10, (None, 34.0), Self::item),
            Kind::AHundredThousand => listed(A_LOT, (None, 34.0), Self::item),
            Kind::Table => listed(A_LOT, (None, 28.0), Self::line),
            Kind::Icons => listed(A_LOT, (Some(110.0), 120.0), Self::cell),

            Kind::Editor => Element::editor("text", self.document.snapshot(), Said::Edit),

            Kind::Terminal => Element::Grid(Box::new(Grid {
                key: "screen".to_owned(),
                name: "Screen".to_owned(),
                place: self.place.clone(),
                cells: Rc::clone(&self.cells),
                ground: Rgb::new(0, 0, 0),
                around: (4.0, 4.0),
                down: GridDown::default(),
                tall: None,
                scroll: GridScroll::default(),
                glides: false,
                takes_the_keys: true,
                takes_the_pointer: false,
                follows_the_pointer: false,
                pointer: "text",
                said: Rc::new(Said::Fits),
                menu: None,
                beneath: None,
                over: None,
                aloud: None,
            })),
        }
    }
}

impl App for Costed {
    type Message = Said;

    fn title(&self) -> String {
        "What it costs".to_owned()
    }

    fn view(&self) -> Element<Said> {
        self.views.update(|views| views + 1);

        if matches!(self.kind, Kind::Editor | Kind::Terminal) {
            return self.body();
        }

        let page = |nth: usize| {
            Element::Item(Item {
                icon: Some(Icon::Settings),
                picture: None,
                text: format!("Page {nth}"),
                tone: Tone::Plain,
                about: String::new(),
                is_chosen: nth == 2,
                means: Some(Said::Nothing),
                menu: None,
            })
        };
        let pages = Element::close((0..18).map(page).collect());

        Element::framed(Frame {
            aside: Some(Aside {
                foot: None,
                is_a_rail: false,
                view: Element::column(vec![
                    Element::typing("sought", self.typed.clone(), Said::Typed),
                    Element::scrolled("pages", pages),
                ]),
                wide: None,
                resized: Rc::new(|_| Said::Nothing),
            }),
            head: None,
            body: self.body(),
            foot: None,
        })
    }

    fn update(&mut self, said: Said, _: &mut Desk<Said>) {
        match said {
            Said::Typed(text) => self.typed = text,
            Said::Edit(action) => self.document.apply(action),

            Said::Fits(said) => {
                if let GridSaid::Key(_) = said {
                    self.typed.push('k');
                }
            }

            Said::Nothing => {}
        }
    }
}

impl Camera {
    fn new() -> Self {
        let size = Size {
            width: 1,
            height: 1,
        };
        let (renderer, can_be_shown) = Renderer::open(None).map_or_else(
            |_| (Renderer::open_to_draw().unwrap(), false),
            |renderer| (renderer, true),
        );

        Self {
            canvas: Self::canvas(&renderer, size, can_be_shown),
            renderer,
            size,
            mover: Mover::default(),
            half: Half::First,
            can_be_shown,
        }
    }

    fn canvas(renderer: &Renderer, size: Size, can_be_shown: bool) -> Canvas {
        if can_be_shown {
            let modifiers = renderer.modifiers(size).unwrap();

            renderer.canvas(size, &modifiers, &Display::SRGB).unwrap()
        } else {
            renderer
                .canvas_to_read(Onto::plain(size), &Display::SRGB)
                .unwrap()
        }
    }

    fn face(&self, kind: Kind) -> Face<Costed> {
        let settings = Settings::default();

        face_of(
            kind,
            Offscreen::<Costed>::measure_of(&self.renderer, &settings),
        )
    }

    fn takes(&mut self, face: &mut Face<Costed>, now: Instant, took: &mut Took) {
        let tiles = face.tiles();
        let picture = picture_of(face, &tiles);
        let size = picture.size;

        let made = measure(|| {
            let begun = Instant::now();
            let Staged { scene, .. } = staged(&mut self.mover, &picture, now);

            took.staging = begun.elapsed();

            let begun = Instant::now();

            if self.size != size {
                self.canvas = Self::canvas(&self.renderer, size, self.can_be_shown);
                self.size = size;
            }

            self.half = self.half.other();

            let done = if self.can_be_shown {
                self.canvas.draw(&scene, self.half)
            } else {
                self.canvas.draw_to_read(&scene)
            }
            .unwrap();

            took.drawing = begun.elapsed();

            let begun = Instant::now();

            if let Some(done) = done {
                poll(&mut [PollFd::new(&done, PollFlags::IN)], None).unwrap();
            }

            took.card = begun.elapsed();
        });

        took.made_by_the_frame = made.count_total;
        face.is_seen();
    }

    fn costs(
        &mut self,
        name: &str,
        kind: Kind,
        mut happens: impl FnMut(&mut Face<Costed>, usize, Instant),
    ) -> Vec<Took> {
        let mut face = self.face(kind);
        let mut now = Instant::now();
        let mut all = Vec::with_capacity(FRAMES);

        self.mover = Mover::default();

        for nth in 0..WARMING + FRAMES {
            let mut took = Took::default();

            now += A_FRAME;

            let made = measure(|| {
                let begun = Instant::now();

                happens(&mut face, nth, now);
                face.go_on(now);
                face.settle(now);
                took.event = begun.elapsed();
            });

            took.made_by_the_event = made.count_total;

            let begun = Instant::now();

            black_box(face.app.view());
            took.view = begun.elapsed();

            let body = face.app.body();
            let begun = Instant::now();

            black_box(Page::height_unscrolled(
                &body,
                A_WINDOW.0 as f32,
                (0.0, 0.0),
                &face.measure,
            ));
            took.layout = begun.elapsed();
            self.takes(&mut face, now, &mut took);

            if nth >= WARMING {
                all.push(took);
            }
        }

        println!("{}", Row { name, took: &all });
        all
    }
}

fn face_of(kind: Kind, measure: Measure) -> Face<Costed> {
    let settings = Settings::default();
    let mut face = Face::new(Costed::of(kind), &settings, Desk::default(), measure);

    face.raises_menus = true;
    face.fits(
        Extent {
            width: A_WINDOW.0,
            height: A_WINDOW.1,
            ..face.extent
        },
        None,
    );
    face.is_settled(&settings, Instant::now());
    face
}

fn picture_of<'a>(face: &'a Face<Costed>, tiles: &'a Tiles) -> Picture<'a> {
    let extent = face.extent;
    let window = extent.window();
    let is_raised = face.to_raise().is_some();

    Picture {
        shapes: if is_raised { &face.risen } else { &face.shapes },
        cells: &face.cells,
        tiles,
        from: (window.x, window.y),
        framed: Some(Framed {
            window,
            corner: extent.radius(),
            shadow: extent.shadow(),
        }),
        size: extent.whole(),
        stand: Stand {
            size: (window.width as u32, window.height as u32),
            scale: extent.factor(),
        },
        grows_from: None,
        is_still: false,
        only_fades: false,
        pace: 1.0,
        shown: Shown {
            serial: None,
            width: extent.width,
            height: extent.height,
            margins: Margins::default(),
            grip: 0,
            scale: extent.scale,
            is_opaque: false,
            blur_radius: None,
        },
        seen_through: Some(SEEN_THROUGH),
    }
}

fn moves_to(face: &mut Face<Costed>, x: f64, y: f64, now: Instant) {
    face.point(Pointed::Moved { x, y }, now);
    face.settle(now);
}

fn letter(nth: usize) -> KeyEvent {
    const WORD: [char; 6] = ['a', 'n', 'd', 's', 'o', ' '];

    let letter = WORD[nth % WORD.len()];

    KeyEvent {
        text: letter.to_string(),
        ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
    }
}

fn hovers(face: &mut Face<Costed>, nth: usize, now: Instant) {
    moves_to(face, 700.0, 100.0 + (nth * 170 % 600) as f64, now);
}

fn hovers_the_pages(face: &mut Face<Costed>, nth: usize, now: Instant) {
    moves_to(face, 120.0, 150.0 + (nth * 170 % 500) as f64, now);
}

fn moves_a_little(face: &mut Face<Costed>, nth: usize, now: Instant) {
    moves_to(face, 700.0 + (nth % 2) as f64 * 0.3, 300.0, now);
}

fn scrolls(face: &mut Face<Costed>, nth: usize, now: Instant) {
    if nth == 0 {
        moves_to(face, 700.0, 300.0, now);
    }

    face.point(
        Pointed::Scrolled {
            across: 0.0,
            down: if nth / 45 % 2 == 0 { 2.5 } else { -2.5 },
            is_smooth: true,
        },
        now,
    );
}

fn resizes(face: &mut Face<Costed>, nth: usize, now: Instant) {
    let wider = (nth % 40) as u32 * 4;

    face.fits(
        Extent {
            width: A_WINDOW.0 + wider,
            height: A_WINDOW.1 + wider / 2,
            ..face.extent
        },
        None,
    );
    face.settle(now);
}

fn types(face: &mut Face<Costed>, nth: usize, now: Instant) {
    face.typed(&letter(nth), now);
}

fn types_into_the_field(face: &mut Face<Costed>, nth: usize, now: Instant) {
    if nth == 0 {
        face.settle(now);

        let field = face
            .page
            .targets
            .iter()
            .find(|target| target.takes_text())
            .unwrap()
            .rect;

        let margins = face.extent.margins();
        let at = (
            f64::from(field.x + field.width / 2.0) + f64::from(margins.left),
            f64::from(field.y + field.height / 2.0) + f64::from(margins.top),
        );

        moves_to(face, at.0, at.1, now);

        for pointed in [
            Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            },
            Pointed::Released {
                button: PointerButton::Left,
            },
        ] {
            face.point(pointed, now);
        }
    }

    types(face, nth, now);
}

fn floods(face: &mut Face<Costed>, nth: usize, now: Instant) {
    face.app.cells = Rc::new(flooded(nth));
    face.take_back(now);
}

fn opens_a_menu(face: &mut Face<Costed>, nth: usize, now: Instant) {
    if nth.is_multiple_of(10) {
        let entry = |nth: usize| Entry {
            means: Said::Nothing,
            icon: Icon::Copy,
            text: format!("Entry {nth} of the menu"),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        moves_to(face, 700.0, 300.0, now);
        face.desk.offer(vec![(0..12).map(entry).collect()]);
        face.take_back(now);
    }

    moves_to(face, 720.0, 320.0 + (nth % 10) as f64 * 31.0, now);
}

fn opens_a_menu_each_time(face: &mut Face<Costed>, nth: usize, now: Instant) {
    let entry = |place: usize| Entry {
        means: Said::Nothing,
        icon: Icon::Copy,
        text: format!("Entry {place} of menu {nth}"),
        about: String::new(),
        chords: vec!["ctrl+shift+c".to_owned()],
        marked: None,
    };

    face.typed(&KeyEvent::pressed(Key::Escape, Modifiers::NONE), now);
    face.desk.offer(vec![(0..12).map(entry).collect()]);
    face.take_back(now);
}

fn is_drawn_anew(face: &mut Face<Costed>, _: usize, _: Instant) {
    face.is_stale = true;
}

fn is_read_aloud(face: &mut Face<Costed>, _: usize, now: Instant) {
    face.is_told_of_the_screen_reader(true);
    face.is_stale = true;
    face.settle(now);
    black_box(face.heard(true));
}

fn the_first_window() {
    const TIMES: usize = 7;

    let parts = (0..TIMES).map(|_| {
        let begun = Instant::now();
        let mut camera = Camera::new();
        let opened = begun.elapsed();

        let begun = Instant::now();
        let mut face = camera.face(Kind::Settings);
        let now = Instant::now();

        face.settle(now);

        let laid_out = begun.elapsed();
        let begun = Instant::now();

        camera.takes(&mut face, now, &mut Took::default());
        [opened, laid_out, begun.elapsed()]
    });
    let parts: Vec<_> = parts.collect();

    for (place, name) in ["renderer", "fonts and page", "first picture"]
        .into_iter()
        .enumerate()
    {
        let (median, worst) = median_and_worst(parts.iter().map(|parts| parts[place]));

        println!(
            "  a first window, {name:16} first {:?}, median {median:?}, worst {worst:?}",
            parts[0][place]
        );
    }
}

#[test]
#[ignore = "times what a window costs, on a graphics card: run with --release and --nocapture, and COST_OF=terminal for some of it"]
fn what_a_window_costs() {
    the_first_window();

    let mut camera = Camera::new();

    println!(
        "{}, {FRAMES} frames each, medians in µs; the last two are medians of allocations",
        camera.renderer.adapter().name
    );
    println!(
        "{:30}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8} |{:>8}{:>8} |{:>8}{:>8}",
        "",
        "view",
        "layout",
        "event",
        "staging",
        "drawing",
        "card",
        "all",
        "worst",
        "event",
        "frame"
    );

    let cases: [(&str, Kind, Happens); 21] = [
        ("settings, drawn anew", Kind::Settings, is_drawn_anew),
        ("settings, read aloud", Kind::Settings, is_read_aloud),
        ("settings, hovered", Kind::Settings, hovers_the_pages),
        (
            "settings, pointer within a row",
            Kind::Settings,
            moves_a_little,
        ),
        ("settings, scrolled", Kind::Settings, scrolls),
        ("settings, resized", Kind::Settings, resizes),
        ("settings, typed into", Kind::Settings, types_into_the_field),
        ("settings, a menu", Kind::Settings, opens_a_menu),
        (
            "settings, opening a menu",
            Kind::Settings,
            opens_a_menu_each_time,
        ),
        ("10 entries, drawn anew", Kind::Few, is_drawn_anew),
        (
            "100 000 entries, drawn anew",
            Kind::AHundredThousand,
            is_drawn_anew,
        ),
        ("100 000 entries, hovered", Kind::AHundredThousand, hovers),
        ("100 000 entries, scrolled", Kind::AHundredThousand, scrolls),
        ("table, scrolled", Kind::Table, scrolls),
        ("table, hovered", Kind::Table, hovers),
        ("icons, drawn anew", Kind::Icons, is_drawn_anew),
        ("icons, scrolled", Kind::Icons, scrolls),
        ("editor, typed into", Kind::Editor, types),
        ("editor, scrolled", Kind::Editor, scrolls),
        ("terminal, drawn anew", Kind::Terminal, is_drawn_anew),
        ("terminal, flooded", Kind::Terminal, floods),
    ];

    let asked = env::var("COST_OF").unwrap_or_default();

    for (name, kind, happens) in cases {
        if name.contains(&asked) {
            camera.costs(name, kind, happens);
        }
    }
}

#[test]
fn a_window_in_which_nothing_happens_builds_nothing_and_wakes_nobody_up() {
    for kind in [Kind::Settings, Kind::Table, Kind::Editor, Kind::Terminal] {
        let mut face = face_of(kind, Measure::like(1.0, 8.0, 17.0));
        let began = Instant::now();

        face.settle(began);
        face.is_seen();

        let built = face.app.views.get();

        for frames in 0..100 {
            let now = began + frames * A_FRAME;

            face.go_on(now);
            face.settle(now);

            assert!(!face.has_news(), "{kind:?}");
            assert_eq!(face.until(now), None, "{kind:?}");
        }

        assert_eq!(face.app.views.get(), built, "{kind:?}");
    }
}

#[test]
fn a_pointer_that_stays_over_one_thing_has_no_page_built() {
    let mut face = face_of(Kind::Settings, Measure::like(1.0, 8.0, 17.0));
    let now = Instant::now();

    moves_to(&mut face, 700.0, 300.0, now);
    face.is_seen();

    let built = face.app.views.get();

    for nth in 0..100 {
        moves_a_little(&mut face, nth, now);

        assert!(!face.has_news());
    }

    assert_eq!(face.app.views.get(), built);
}

#[test]
fn a_frame_of_a_movement_copies_none_of_the_words_of_its_page() {
    let mut face = face_of(Kind::Settings, Measure::like(1.0, 8.0, 17.0));
    let mut mover = Mover::default();
    let now = Instant::now();

    face.settle(now);

    let tiles = face.tiles();
    let picture = picture_of(&face, &tiles);
    let texts = picture
        .shapes
        .iter()
        .filter(|shape| matches!(shape, Shape::Text { .. }))
        .count() as u64;

    for frames in 1..3 {
        staged(&mut mover, &picture, now + frames * A_FRAME);
    }

    let made = measure(|| {
        black_box(staged(&mut mover, &picture, now + 3 * A_FRAME));
    });

    assert!(
        texts > 50 && made.count_total < texts / 2,
        "{texts} texts, {} allocations",
        made.count_total
    );
}
