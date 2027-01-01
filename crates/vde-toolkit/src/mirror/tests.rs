use std::{rc::Rc, sync::Arc, time::Instant};

use vde_config::Settings;
use vde_core::{Edge, Key, KeyEvent, Keypad, Modifiers, Rgb, Stroke as KeyStroke};
use vde_wayland::{Along, Margins, Pointed, PointerButton, PointerShape, Sides};
use vde_widgets::{
    Coming, Entrance, Gaps, Glider, Hop, Icon, Lettered, Measure, Moving, Number, Rect, Shape,
    Size, TabId, Tint, Word,
};
use vde_words::{Language, settle};

use super::{Mirror, along, edge, icon, is_leftward_now, key_event, margins, pointer_shape, sides};
use crate::{
    app::App,
    desk::Desk,
    element::{Button, Drawn, Element, Setting, Stroke, Typing},
    extent::Extent,
    face::{Face, Rise},
    news::News,
    raised::spot_of,
};

fn key(key: Key, modifiers: Modifiers) -> KeyEvent {
    KeyEvent {
        key,
        on_a_latin_layout: None,
        modifiers,
        text: String::new(),
        shifted: None,
        stroke: KeyStroke::Press,
    }
}

fn measure() -> Measure {
    Measure::like(1.0, 8.0, 16.0)
}

fn sample_shapes() -> Vec<Shape> {
    let tint = Tint::solid(Rgb::new(100, 120, 140));
    let behind = Rgb::new(15, 15, 17);
    let now = Instant::now();
    let lettered = Lettered {
        family: Arc::from(""),
        points: 13.0,
        weight: 400,
        bold_weight: 700,
        bold: None,
        features: Arc::from([]),
        letter_spacing: 0.0,
        line_spacing: 0.0,
        joins: false,
    };

    vec![
        Shape::Fill {
            rect: Rect::new(10.0, 20.0, 80.0, 30.0),
            tint,
            radius: 4.0,
        },
        Shape::Light {
            rect: Rect::new(20.0, 30.0, 60.0, 10.0),
            tint,
            radius: 2.0,
            middle: 0.5,
            reach: 8.0,
            gaps: Some(Gaps {
                shown: 4.0,
                step: 8.0,
            }),
        },
        Shape::Border {
            rect: Rect::new(30.0, 40.0, 100.0, 50.0),
            tint,
            radius: 6.0,
            width: 1.0,
        },
        Shape::Shadow {
            rect: Rect::new(40.0, 50.0, 120.0, 60.0),
            reach: 12.0,
            tint,
        },
        Shape::Text {
            x: 25.0,
            y: 15.0,
            text: "Hello".to_owned(),
            size: Size::Plain,
            tint,
            behind,
            is_bold: false,
        },
        Shape::Icon {
            rect: Rect::new(15.0, 15.0, 16.0, 16.0),
            icon: Icon::Left,
            tint,
            behind,
        },
        Shape::Icon {
            rect: Rect::new(35.0, 15.0, 16.0, 16.0),
            icon: Icon::Play,
            tint,
            behind,
        },
        Shape::Icon {
            rect: Rect::new(55.0, 15.0, 16.0, 16.0),
            icon: Icon::Forward,
            tint,
            behind,
        },
        Shape::Named {
            rect: Rect::new(60.0, 70.0, 90.0, 20.0),
            family: Arc::from("Inter"),
            tint,
            behind,
        },
        Shape::Specimen {
            rect: Rect::new(70.0, 80.0, 110.0, 40.0),
            words: vec![Word {
                row: 0,
                column: 0,
                text: "let".to_owned(),
                colour: Rgb::new(200, 180, 220),
                is_bold: true,
            }],
            lettered,
            behind,
            opacity: 1.0,
        },
        Shape::ClipTo(Some(Rect::new(5.0, 5.0, 150.0, 100.0))),
        Shape::ClipTo(None),
        Shape::Moving(Moving::Gliding {
            who: Glider::Lens,
            along: vde_widgets::Along::Across,
            rect: Rect::new(12.0, 14.0, 40.0, 20.0),
            tint,
            radius: 3.0,
            is_held: false,
        }),
        Shape::Moving(Moving::Joined {
            joint: vde_widgets::Joint::Body,
            who: Glider::Section,
            rect: Rect::new(22.0, 24.0, 50.0, 22.0),
            tint,
            behind,
            radius: 5.0,
            is_held: false,
        }),
        Shape::Moving(Moving::Ring {
            who: Glider::Ring,
            rect: Rect::new(32.0, 34.0, 60.0, 24.0),
            tint,
            radius: 6.0,
            width: 2.0,
        }),
        Shape::Moving(Moving::Glow {
            who: 7,
            rect: Rect::new(42.0, 44.0, 70.0, 26.0),
            tint,
            radius: 4.0,
            is_on: true,
        }),
        Shape::Moving(Moving::Orbit {
            rect: Rect::new(52.0, 54.0, 24.0, 24.0),
            tint,
        }),
        Shape::Moving(Moving::Card {
            who: Glider::Answer,
            along: vde_widgets::Along::Down,
            rect: Rect::new(62.0, 64.0, 100.0, 80.0),
            tint,
            edge: behind,
            radius: 8.0,
            width: 1.0,
            reach: 12.0,
        }),
        Shape::Moving(Moving::ClipTo(Glider::Lens)),
        Shape::Moving(Moving::ShownOn(Some(Glider::Lens))),
        Shape::Moving(Moving::Drain {
            rect: Rect::new(72.0, 74.0, 90.0, 4.0),
            tint,
            from: now,
            until: now,
        }),
        Shape::Moving(Moving::Hop {
            stops: vec![
                Rect::new(10.0, 10.0, 20.0, 20.0),
                Rect::new(40.0, 10.0, 20.0, 20.0),
            ],
            tint,
            motion: Hop::Glide,
            speed: 1.0,
        }),
        Shape::Moving(Moving::Enter(
            Coming::from(Entrance::Menu, (16.0, 8.0)).at((4.0, 2.0)),
        )),
        Shape::Moving(Moving::Entered),
        Shape::Wedge {
            rect: Rect::new(20.0, 20.0, 80.0, 80.0),
            inner: 15.0,
            outer: 38.0,
            start: 0.0,
            sweep: std::f32::consts::PI,
            edge: 0.0,
            dash: 0.0,
            tint,
        },
    ]
}

#[test]
fn turning_each_kind_of_shape_mirrors_it_about_the_window_middle() {
    let measure = measure();
    let mut mirror = Mirror::for_window(true, 400.0);
    let original = sample_shapes();

    let turned = mirror.shapes(&original, &measure);

    match &turned[0] {
        Shape::Fill { rect, .. } => assert_eq!(rect.x, 400.0 - 10.0 - 80.0),
        other => panic!("unexpected shape: {other:?}"),
    }

    match &turned[4] {
        Shape::Text { x, text, .. } => {
            let wide = measure.width_as(Size::Plain, false, text);

            assert_eq!(text, "Hello");
            assert_eq!(*x, 400.0 - 25.0 - wide);
        }

        other => panic!("unexpected shape: {other:?}"),
    }

    match &turned[5] {
        Shape::Icon { rect, icon, .. } => {
            assert_eq!(rect.x, 400.0 - 15.0 - 16.0);
            assert_eq!(*icon, Icon::Right);
        }

        other => panic!("unexpected shape: {other:?}"),
    }

    match &turned[6] {
        Shape::Icon { icon, .. } => assert_eq!(*icon, Icon::Play),
        other => panic!("unexpected shape: {other:?}"),
    }

    match &turned[7] {
        Shape::Icon { icon, .. } => assert_eq!(*icon, Icon::Backward),
        other => panic!("unexpected shape: {other:?}"),
    }

    match &turned[22] {
        Shape::Moving(Moving::Enter(coming)) => {
            assert_eq!(coming.from, (-16.0, 8.0));
            assert_eq!(coming.at, (-4.0, 2.0));
        }

        other => panic!("unexpected shape: {other:?}"),
    }
}

#[test]
fn what_unfolds_in_a_turned_window_does_so_where_it_is_seen() {
    let tab = Coming::from(Entrance::Tab(TabId::another()), (0.0, 0.0))
        .at((10.0, 6.0))
        .unfolding(110.0);

    let turned =
        Mirror::for_window(true, 800.0).shapes(&[Shape::Moving(Moving::Enter(tab))], &measure());

    assert_eq!(
        turned,
        [Shape::Moving(Moving::Enter(Coming {
            at: (680.0, 6.0),
            from: (-0.0, 0.0),
            hangs_from_its_end: true,
            ..tab
        }))]
    );
}

#[test]
fn turning_twice_gives_the_original_back() {
    let measure = measure();
    let mut mirror = Mirror::for_window(true, 400.0);
    let mut shapes = sample_shapes();

    shapes.push(Shape::Island(Some(Rect::new(20.0, 10.0, 120.0, 30.0))));
    shapes.push(Shape::Text {
        x: 28.0,
        y: 16.0,
        text: "abc".to_owned(),
        size: Size::Plain,
        tint: Tint::solid(Rgb::new(255, 255, 255)),
        behind: Rgb::new(0, 0, 0),
        is_bold: false,
    });
    shapes.push(Shape::Icon {
        rect: Rect::new(120.0, 12.0, 14.0, 14.0),
        icon: Icon::Left,
        tint: Tint::solid(Rgb::new(255, 255, 255)),
        behind: Rgb::new(0, 0, 0),
    });
    shapes.push(Shape::Island(None));
    shapes.push(Shape::Mainland(Rect::new(30.0, 20.0, 80.0, 40.0)));

    let once = mirror.shapes(&shapes, &measure);
    let twice = mirror.shapes(&once, &measure);

    assert_eq!(twice, shapes);
    assert_eq!(icon(icon(Icon::Forward)), Icon::Forward);
    assert_eq!(icon(icon(Icon::Left)), Icon::Left);
    assert_eq!(icon(icon(Icon::Undo)), Icon::Undo);
    assert_eq!(edge(edge(Edge::Left)), Edge::Left);
    assert_eq!(along(along(Along::Start)), Along::Start);
    assert_eq!(
        sides(sides(Sides {
            left: true,
            top: true,
            ..Sides::default()
        })),
        Sides {
            left: true,
            top: true,
            ..Sides::default()
        }
    );
    assert_eq!(
        margins(margins(Margins {
            left: 24,
            right: 0,
            top: 24,
            bottom: 24,
        })),
        Margins {
            left: 24,
            right: 0,
            top: 24,
            bottom: 24,
        }
    );
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Pressed,
    Typed(String),
    Slid(f64),
}

struct Demo {
    pressed: bool,
    text: String,
    value: f64,
}

impl App for Demo {
    type Message = Action;

    fn title(&self) -> String {
        "Demo".to_owned()
    }

    fn size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 400,
            height: 240,
        }
    }

    fn view(&self) -> Element<Self::Message> {
        Element::column(vec![
            Element::Button(Button {
                text: "Run".to_owned(),
                icon: None,
                is_main: false,
                means: Some(Action::Pressed),
            }),
            Element::Typing(Typing {
                key: "name".to_owned(),
                text: self.text.clone(),
                unless_typed: String::new(),
                icon: None,
                takes_the_keys: false,
                is_wide: false,
                selects: None,
                typed: Rc::new(Action::Typed),
                entered: None,
            }),
            Element::Setting {
                name: "Level".to_owned(),
                about: String::new(),
                control: Setting::Slider {
                    of: String::new(),
                    number: Number {
                        value: self.value,
                        least: 0.0,
                        most: 100.0,
                        step: 10.0,
                        unit: "",
                        is_whole: false,
                        is_slid: true,
                        is_said_at_the_end: false,
                    },
                    slid: Rc::new(Action::Slid),
                },
                before: None,
            },
        ])
    }

    fn update(&mut self, message: Self::Message, _: &mut Desk<Self::Message>) {
        match message {
            Action::Pressed => self.pressed = true,
            Action::Typed(text) => self.text = text,
            Action::Slid(value) => self.value = value,
        }
    }
}

#[derive(Default)]
struct Painting {
    strokes: Vec<Stroke>,
}

impl App for Painting {
    type Message = Stroke;

    fn title(&self) -> String {
        "Painting".to_owned()
    }

    fn view(&self) -> Element<Stroke> {
        const WIDE: f32 = 100.0;

        let paper = Element::Drawn(Drawn {
            wide: Some(WIDE),
            tall: WIDE,
            draw: Rc::new(|_, _| {}),
        });

        Element::row(vec![paper.stroked(|stroke| stroke), Element::Spread])
    }

    fn update(&mut self, stroke: Stroke, _: &mut Desk<Stroke>) {
        self.strokes.push(stroke);
    }
}

#[test]
fn what_is_drawn_in_is_not_turned_but_only_changes_place() {
    let mut face = face_of(Painting::default());
    let now = Instant::now();
    let mut mirror = Mirror::for_window(true, face.extent.window().width);

    mirror.shapes(&face.shapes, &face.measure);

    let paper = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, crate::page::Deed::Stroke { .. }))
        .expect("paper target")
        .rect;
    let seen = mirror.seen(paper);
    let (x, y) = (seen.x + seen.width / 4.0, seen.y + seen.height / 2.0);
    let margins = face.extent.margins();

    assert!(seen.x > paper.right());

    mirror.press_at(x, y);
    face.point(
        Pointed::Moved {
            x: mirror.x_in(f64::from(x), f64::from(y), 400.0, 1.0) + f64::from(margins.left),
            y: f64::from(y) + f64::from(margins.top),
        },
        now,
    );
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 3,
        },
        now,
    );
    face.settle(now);

    assert!(face.app.strokes.contains(&Stroke::Begins {
        across: 0.25,
        down: 0.5
    }));
    assert!(mirror.is_on_an_island(face.pointed_at()));
}

fn demo_face() -> Face<Demo> {
    face_of(Demo {
        pressed: false,
        text: "abcdef".to_owned(),
        value: 20.0,
    })
}

fn face_of<A: App>(app: A) -> Face<A> {
    let mut face = Face::new(app, &Settings::default(), Desk::default(), measure());
    let now = Instant::now();

    face.fits(
        Extent {
            width: 400,
            height: 240,
            scale: 120,
            states: Default::default(),
            can: Default::default(),
            is_see_through: true,
        },
        None,
    );
    face.settle(now);
    face
}

#[test]
fn a_pointer_pressed_on_a_button_where_it_is_seen_presses_it() {
    let mut face = demo_face();
    let now = Instant::now();
    let mut mirror = Mirror::for_window(true, face.extent.window().width);

    let turned = mirror.shapes(&face.shapes, &face.measure);

    let button = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, crate::page::Deed::Say(Action::Pressed)))
        .expect("button target")
        .rect;
    let seen = mirror.rect(button);
    let seen_x = f64::from(seen.x + seen.width / 2.0);
    let seen_y = f64::from(seen.y + seen.height / 2.0);

    assert!(!turned.is_empty());

    let face_x = mirror.x_in(seen_x, seen_y, f64::from(face.extent.width), 1.0);
    let margins = face.extent.margins();

    face.point(
        Pointed::Moved {
            x: face_x + f64::from(margins.left),
            y: seen_y + f64::from(margins.top),
        },
        now,
    );
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 1,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );

    assert!(face.app.pressed);
}

#[test]
fn a_popup_beside_a_button_opens_on_the_mirrored_side() {
    let rise = Rise {
        number: 1,
        card: Rect::new(0.0, 0.0, 120.0, 80.0),
        along: Along::Start,
        beside: Some((Rect::new(20.0, 40.0, 60.0, 28.0), Edge::Right)),
        at: None,
        takes_the_keys: true,
    };

    let ltr = spot_of(&rise, 1.0, 1.0, &Mirror::for_window(false, 400.0));
    let rtl = spot_of(&rise, 1.0, 1.0, &Mirror::for_window(true, 400.0));

    assert_eq!(ltr.beside.origin.x, 20);
    assert_eq!(ltr.toward, Some(Edge::Right));
    assert_eq!(ltr.along, Along::Start);

    assert_eq!(rtl.beside.origin.x, 400 - 20 - 60);
    assert_eq!(rtl.toward, Some(Edge::Left));
    assert_eq!(rtl.along, Along::End);
}

#[test]
fn a_clip_given_back_within_a_field_is_that_of_the_page_again() {
    let mut mirror = Mirror::for_window(true, 400.0);
    let page = Rect::new(100.0, 0.0, 300.0, 200.0);
    let field = Rect::new(120.0, 50.0, 100.0, 30.0);

    let shapes = vec![
        Shape::ClipTo(Some(page)),
        Shape::Island(Some(field)),
        Shape::ClipTo(Some(field)),
        Shape::ClipTo(Some(page)),
        Shape::Island(None),
    ];

    let turned = mirror.shapes(&shapes, &measure());

    assert_eq!(turned[2], Shape::ClipTo(Some(mirror.rect(field))));
    assert_eq!(turned[3], turned[0]);
    assert_eq!(turned[3], Shape::ClipTo(Some(mirror.rect(page))));
}

#[test]
fn a_click_inside_a_mirrored_field_sets_the_cursor_where_it_is_seen() {
    let mut mirror = Mirror::for_window(true, 400.0);
    let field = Rect::new(20.0, 50.0, 160.0, 30.0);
    let shapes = vec![
        Shape::Island(Some(field)),
        Shape::Text {
            x: 24.0,
            y: 56.0,
            text: "hello".to_owned(),
            size: Size::Plain,
            tint: Tint::solid(Rgb::new(255, 255, 255)),
            behind: Rgb::new(0, 0, 0),
            is_bold: false,
        },
        Shape::Island(None),
    ];

    let turned = mirror.shapes(&shapes, &measure());
    let seen_field = mirror.rect(field);

    match &turned[1] {
        Shape::Text { x, text, .. } => {
            assert_eq!(text, "hello");
            assert_eq!(*x, seen_field.x + 4.0);
        }

        other => panic!("unexpected shape: {other:?}"),
    }

    let seen_click = f64::from(seen_field.x + 12.0);
    let face_x = mirror.x_in(seen_click, 60.0, 400.0, 1.0);

    assert!((face_x - 32.0).abs() < 0.01);

    mirror.press_at(seen_field.x + 12.0, 60.0);

    let dragged_outside = mirror.x_in(f64::from(seen_field.x - 10.0), 60.0, 400.0, 1.0);

    assert!((dragged_outside - 10.0).abs() < 0.01);

    mirror.release();
}

#[test]
fn a_slider_dragged_in_a_mirrored_window_follows_the_pointer() {
    let mut face = demo_face();
    let now = Instant::now();
    let mirror = Mirror::for_window(true, face.extent.window().width);
    let track = face
        .page
        .targets
        .iter()
        .find_map(|target| match target.deed {
            crate::page::Deed::Slide { track, .. } => Some(track),
            _ => None,
        })
        .expect("slider target");

    let seen = mirror.rect(track);
    let margins = face.extent.margins();

    let near_left_seen = f64::from(seen.x + 4.0);
    let face_x = mirror.x_in(
        near_left_seen,
        f64::from(seen.y + seen.height / 2.0),
        f64::from(face.extent.width),
        1.0,
    );

    face.point(
        Pointed::Moved {
            x: face_x + f64::from(margins.left),
            y: f64::from(seen.y + seen.height / 2.0) + f64::from(margins.top),
        },
        now,
    );
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 2,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );

    assert!(face.app.value > 80.0);
}

#[test]
fn resize_edges_and_pointer_shapes_swap_left_and_right() {
    let left = Sides {
        left: true,
        top: true,
        ..Sides::default()
    };
    let right = Sides {
        right: true,
        top: true,
        ..Sides::default()
    };

    assert_eq!(sides(left), right);
    assert_eq!(
        pointer_shape(PointerShape::Resize(left)),
        PointerShape::Resize(right)
    );
    assert_eq!(pointer_shape(PointerShape::Arrow), PointerShape::Arrow);
}

#[test]
fn arrow_keys_swap_where_they_move_among_elements_and_nowhere_else() {
    let left = key(Key::Left, Modifiers::NONE);

    assert_eq!(key_event(left.clone(), true).key, Key::Right);
    assert_eq!(
        key_event(key(Key::Right, Modifiers::SHIFT), true).key,
        Key::Left
    );
    assert_eq!(
        key_event(key(Key::Keypad(Keypad::Left), Modifiers::NONE), true).key,
        Key::Keypad(Keypad::Right)
    );
    assert_eq!(key_event(left, false).key, Key::Left);

    let mut face = demo_face();

    assert!(face.turns_its_arrows(Modifiers::NONE));
    assert!(face.turns_its_arrows(Modifiers::SHIFT));
    assert!(!face.turns_its_arrows(Modifiers::ALT));

    let field = typed_field(&face);

    click(&mut face, field);

    assert!(!face.turns_its_arrows(Modifiers::NONE));
}

fn typed_field(face: &Face<Demo>) -> Rect {
    face.page
        .targets
        .iter()
        .find(|target| matches!(target.deed, crate::page::Deed::Type { .. }))
        .expect("field target")
        .rect
}

fn click(face: &mut Face<Demo>, rect: Rect) {
    let margins = face.extent.margins();
    let now = Instant::now();
    let button = PointerButton::Left;

    face.point(
        Pointed::Moved {
            x: f64::from(rect.x + rect.width / 2.0) + f64::from(margins.left),
            y: f64::from(rect.y + rect.height / 2.0) + f64::from(margins.top),
        },
        now,
    );
    face.point(Pointed::Pressed { button, at: 3 }, now);
    face.point(Pointed::Released { button }, now);
    face.settle(now);
}

fn mirror_over(shapes: &[Shape]) -> Mirror {
    let mut mirror = Mirror::for_window(true, 400.0);

    mirror.shapes(shapes, &measure());
    mirror
}

#[test]
fn an_island_as_wide_as_the_window_keeps_the_pointer_where_it_is() {
    let whole = Rect::new(0.0, 0.0, 400.0, 240.0);
    let mirror = mirror_over(&[Shape::Island(Some(whole)), Shape::Island(None)]);

    assert_eq!(mirror.x_in(30.0, 20.0, 400.0, 1.0), 30.0);
}

#[test]
fn what_lies_over_an_island_is_pointed_at_as_the_rest_of_the_window() {
    let whole = Rect::new(0.0, 0.0, 400.0, 240.0);
    let mirror = mirror_over(&[
        Shape::Island(Some(whole)),
        Shape::Island(None),
        Shape::Mainland(Rect::new(300.0, 10.0, 80.0, 40.0)),
    ]);

    assert_eq!(mirror.x_in(30.0, 20.0, 400.0, 1.0), 370.0);
    assert_eq!(mirror.x_in(30.0, 60.0, 400.0, 1.0), 30.0);
}

#[test]
fn an_island_scrolled_out_of_sight_does_not_take_the_pointer() {
    let mirror = mirror_over(&[
        Shape::ClipTo(Some(Rect::new(0.0, 50.0, 400.0, 100.0))),
        Shape::Island(Some(Rect::new(20.0, 30.0, 160.0, 40.0))),
        Shape::Island(None),
    ]);

    assert_eq!(mirror.x_in(230.0, 40.0, 400.0, 1.0), 170.0);
    assert_eq!(mirror.x_in(230.0, 60.0, 400.0, 1.0), 30.0);
}

#[test]
fn a_drag_begun_outside_an_island_does_not_jump_when_it_crosses_one() {
    let mut mirror = mirror_over(&[
        Shape::Island(Some(Rect::new(20.0, 50.0, 160.0, 30.0))),
        Shape::Island(None),
    ]);

    mirror.press_at(230.0, 10.0);

    assert_eq!(mirror.x_in(230.0, 60.0, 400.0, 1.0), 170.0);

    mirror.release();

    assert_eq!(mirror.x_in(230.0, 60.0, 400.0, 1.0), 30.0);
}

#[test]
fn a_menu_asked_for_in_an_island_opens_where_it_was_asked_for() {
    let mirror = mirror_over(&[
        Shape::Island(Some(Rect::new(20.0, 50.0, 160.0, 100.0))),
        Shape::Island(None),
    ]);
    let rise = Rise {
        number: 1,
        card: Rect::new(0.0, 0.0, 120.0, 80.0),
        along: Along::Start,
        beside: None,
        at: Some((30.0, 60.0)),
        takes_the_keys: true,
    };

    assert_eq!(spot_of(&rise, 1.0, 1.0, &mirror).beside.origin.x, 230);
}

#[test]
fn nothing_changes_in_english() {
    settle(Some(Language::English));

    assert!(!is_leftward_now());

    let mirror = Mirror::for_window(is_leftward_now(), 400.0);

    assert_eq!(mirror.x_in(42.0, 10.0, 400.0, 1.0), 42.0);
}

#[test]
fn arabic_is_leftward_and_an_arabic_notice_is_not_turned_twice() {
    settle(Some(Language::Arabic));

    assert!(is_leftward_now());

    let mut news = News::of(1, "إشعار", ());

    news.body = "مرحبا".to_owned();
    news.age = "1m".to_owned();

    let mut mirror = Mirror::for_window(true, 400.0);
    let shapes = vec![Shape::Text {
        x: 20.0,
        y: 10.0,
        text: "مرحبا".to_owned(),
        size: Size::Plain,
        tint: Tint::solid(Rgb::new(255, 255, 255)),
        behind: Rgb::new(0, 0, 0),
        is_bold: false,
    }];

    let turned = mirror.shapes(&shapes, &measure());

    assert_ne!(
        match &turned[0] {
            Shape::Text { x, .. } => *x,
            _ => unreachable!(),
        },
        20.0
    );
}

#[test]
fn the_paper_plane_of_an_answer_flies_the_other_way_where_a_layout_is_turned() {
    let sent = |rect: Rect| Shape::Icon {
        rect,
        icon: Icon::Send,
        tint: Tint::solid(Rgb::new(255, 255, 255)),
        behind: Rgb::new(0, 0, 0),
    };
    let flies_to = |shapes: &[Shape]| match shapes {
        [.., Shape::Icon { rect, .. }] => (rect.x.min(rect.right()), rect.width),
        other => panic!("unexpected shapes: {other:?}"),
    };
    let mut mirror = Mirror::for_window(true, 400.0);
    let plain = Rect::new(20.0, 10.0, 14.0, 14.0);

    assert_eq!(
        flies_to(&mirror.shapes(&[sent(plain)], &measure())),
        (366.0, -14.0)
    );
    assert_eq!(
        flies_to(&mirror.shapes(&[sent(plain.turned_round())], &measure())),
        (366.0, 14.0)
    );
    assert_eq!(
        flies_to(&mirror.shapes(
            &[
                Shape::Island(Some(Rect::new(0.0, 0.0, 400.0, 40.0))),
                sent(plain)
            ],
            &measure()
        ))
        .1,
        14.0
    );
}
