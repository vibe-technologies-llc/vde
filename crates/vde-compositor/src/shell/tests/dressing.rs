use std::{fs, path::Path, time::Duration};

use vde_color::Display;
use vde_config::{Motion, Settings, SideBySide, Tiles};
use vde_core::{Pixels, Rect, Rgb, Scale, Size};
use vde_render::{Framed, Half, Renderer, Scene, Sketched, Writing};
use vde_theme::{Appearance, Wear};
use vde_widgets::{Measure, Sketch, Thickness};
use vde_wm::{Placement, WindowId};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
};

use super::{
    Desk, LEFT, Pane, Program,
    answering::types_a_letter,
    arranging::{Shown, arranging},
};
use crate::{
    shell::{Bars, Order, Piece, Placed, Subject},
    titles::{Letterhead, Titles, cut_of},
};

const LEFT_CARD: Rect = Rect::new(8, 8, 488, 784);
const RIGHT_CARD: Rect = Rect::new(504, 8, 488, 784);

fn dressed(look: Tiles) -> Desk {
    let mut desk = arranging();

    desk.shell.dresses_the_arranged(SideBySide::of(look));
    desk
}

fn two_on(desk: &mut Desk) -> [Shown; 2] {
    let mut windows = [Shown::on(desk), Shown::on(desk)];

    for window in &mut windows {
        window.follows(desk);
    }

    windows
}

fn pieces_of(desk: &Desk, area: Rect) -> Vec<(Piece, f32)> {
    desk.shell
        .placed()
        .iter()
        .filter(|placed| placed.area == area)
        .map(|Placed { piece, opacity, .. }| (*piece, *opacity))
        .collect()
}

#[test]
fn cards_lie_apart_and_the_one_that_is_used_has_a_ring_while_the_others_are_paler() {
    let mut desk = dressed(Tiles::Cards);

    let [first, second] = two_on(&mut desk);

    assert_eq!(first.area(&desk), LEFT_CARD);
    assert_eq!(second.area(&desk), RIGHT_CARD);
    assert_eq!(
        pieces_of(&desk, LEFT_CARD),
        [(Piece::Picture, 0.86), (Piece::Line, 0.86)]
    );
    assert_eq!(
        pieces_of(&desk, RIGHT_CARD),
        [(Piece::Picture, 1.0), (Piece::Ring, 1.0)]
    );
    assert!(
        desk.shell
            .placed()
            .iter()
            .filter_map(|placed| placed.round)
            .all(|round| round.corner.total_cmp(&10.0).is_eq())
    );
}

#[test]
fn a_window_alone_fills_the_screen_and_has_nothing_around_it() {
    let mut desk = dressed(Tiles::Cards);

    let first = Shown::on(&mut desk);
    let whole = Rect::new(0, 0, 1000, 800);

    assert_eq!(first.area(&desk), whole);
    assert_eq!(pieces_of(&desk, whole), [(Piece::Picture, 1.0)]);

    let mut second = Shown::on(&mut desk);

    assert_eq!(first.area(&desk), LEFT_CARD);

    desk.shell.put(second.window, Placement::Floating);
    second.follows(&mut desk);

    assert_eq!(first.area(&desk), whole);
    assert_eq!(pieces_of(&desk, whole), [(Piece::Picture, 1.0)]);
}

#[test]
fn windows_without_gaps_share_one_line_and_the_one_that_is_used_has_a_crown() {
    let mut desk = dressed(Tiles::NoGaps);

    let _windows = two_on(&mut desk);
    let kinds = |area| -> Vec<Piece> {
        pieces_of(&desk, area)
            .into_iter()
            .map(|(piece, _)| piece)
            .collect()
    };

    assert_eq!(
        kinds(Rect::new(0, 0, 500, 800)),
        [Piece::Picture, Piece::Seam]
    );
    assert_eq!(
        kinds(Rect::new(500, 0, 500, 800)),
        [Piece::Picture, Piece::Seam, Piece::Crown]
    );
}

#[test]
fn nothing_marks_the_window_that_is_used_where_that_is_not_wished() {
    let mut desk = dressed(Tiles::Cards);

    let _windows = two_on(&mut desk);

    desk.shell.dresses_the_arranged(SideBySide {
        marks_the_used: false,
        ..SideBySide::default()
    });

    assert!(
        desk.shell
            .placed()
            .iter()
            .all(|placed| placed.piece != Piece::Ring)
    );
}

#[test]
fn the_line_is_seen_and_taken_in_the_gap() {
    let mut desk = dressed(Tiles::Cards);

    let [first, second] = two_on(&mut desk);
    let handles = |desk: &Desk| -> Vec<Rect> {
        desk.shell
            .placed()
            .iter()
            .filter(|placed| placed.piece == Piece::Handle)
            .map(|placed| placed.area)
            .collect()
    };

    desk.point_at(300, 300);

    assert_eq!(handles(&desk), []);

    desk.point_at(500, 300);

    assert_eq!(handles(&desk), [Rect::new(498, 8, 4, 784)]);

    desk.press(LEFT);
    desk.point_at(600, 300);

    assert_eq!(handles(&desk), [Rect::new(598, 8, 4, 784)]);
    assert_eq!(first.area(&desk), Rect::new(8, 8, 588, 784));
    assert_eq!(second.area(&desk), Rect::new(604, 8, 388, 784));

    desk.release(LEFT);
    desk.point_at(100, 300);

    assert_eq!(handles(&desk), []);
}

#[test]
fn a_maximized_window_behind_arranged_ones_is_seen_in_its_own_place_alone() {
    for placement in [Placement::Maximized, Placement::Fullscreen] {
        let mut desk = dressed(Tiles::Cards);

        let [first, mut second] = two_on(&mut desk);
        let seen = |desk: &Desk, window: WindowId| -> Vec<Rect> {
            desk.shell
                .placed()
                .iter()
                .filter(|placed| desk.shell.window_of(placed.surface) == Some(window))
                .map(|placed| placed.area)
                .collect()
        };

        desk.shell.put(second.window, placement);
        second.follows(&mut desk);

        assert_eq!(seen(&desk, second.window), [Rect::new(0, 0, 1000, 800)]);

        desk.shell.bring(first.window);

        assert_eq!(seen(&desk, second.window), [RIGHT_CARD]);

        desk.shell.bring(second.window);

        assert_eq!(seen(&desk, second.window), [Rect::new(0, 0, 1000, 800)]);
    }
}

#[test]
fn a_window_without_a_title_bar_says_on_itself_that_its_program_does_not_answer() {
    let mut desk = dressed(Tiles::Cards);

    desk.shell.has_bars(Bars {
        measure: Measure::like(1.0, 8.0, 17.0),
        thickness: Thickness::Usual,
        shows_icons: false,
        order: Order::default(),
    });

    let [_first, mut second] = two_on(&mut desk);
    let bars = |desk: &Desk| -> Vec<(Rect, String)> {
        desk.shell
            .placed()
            .iter()
            .filter(|placed| placed.piece == Piece::Bar)
            .map(|placed| {
                let frame = desk.shell.frame_of(placed.surface).unwrap();

                (placed.area, frame.title)
            })
            .collect()
    };

    second.program.seat();
    second.pane.toplevel.set_title("Letters".to_owned());
    desk.talk(&mut second.program);
    types_a_letter(&mut desk, 1);
    desk.talk(&mut second.program);

    assert_eq!(bars(&desk), []);

    desk.shell.time_is(Duration::from_secs(20));

    let (area, title) = bars(&desk).remove(0);

    assert_eq!(bars(&desk).len(), 1);
    assert_eq!(
        (area.origin, area.size.width),
        (RIGHT_CARD.origin, RIGHT_CARD.size.width)
    );
    assert!((10..40).contains(&area.size.height), "{area:?}");
    assert_eq!(title, "Not responding \u{2013} Letters");
    assert!(desk.shell.was_stale(Duration::from_secs(20)).is_on("DP-1"));

    second.program.answers(&mut desk);

    assert_eq!(bars(&desk), []);
}

fn paleness(desk: &Desk, window: WindowId) -> f32 {
    desk.shell
        .placed()
        .iter()
        .find(|placed| {
            placed.piece == Piece::Picture && desk.shell.window_of(placed.surface) == Some(window)
        })
        .unwrap()
        .opacity
}

#[test]
fn a_window_pales_little_by_little_once_another_is_used() {
    let at = Duration::from_millis;
    let mut desk = dressed(Tiles::Cards);

    desk.shell.moves_as(Motion::default());

    let [first, second] = two_on(&mut desk);

    desk.shell.time_is(at(1000));
    desk.shell.was_stale(at(1000));
    desk.shell.bring(first.window);
    desk.shell.was_stale(at(1000));

    assert_eq!(paleness(&desk, second.window), 1.0);

    desk.shell.time_is(at(1060));

    let halfway = paleness(&desk, second.window);

    assert!(halfway > 0.87 && halfway < 0.99, "{halfway}");

    desk.shell.time_is(at(1200));

    assert_eq!(paleness(&desk, second.window), 0.86);
    assert_eq!(paleness(&desk, first.window), 1.0);
}

#[test]
fn a_window_that_is_filmed_alone_is_not_pale() {
    let mut desk = dressed(Tiles::Cards);

    let [first, _second] = two_on(&mut desk);

    let filmed = desk.shell.placed_of(Subject::Window(first.window));

    assert!(filmed.iter().any(|placed| placed.area == LEFT_CARD));
    assert!(
        filmed
            .iter()
            .all(|placed| placed.opacity.total_cmp(&1.0).is_eq())
    );
}

fn named(desk: &mut Desk, title: &str) -> (Program, Pane, ZxdgToplevelDecorationV1) {
    let mut program = desk.enter();

    let pane = program.pane();
    let decoration = program
        .global::<ZxdgDecorationManagerV1>()
        .get_toplevel_decoration(&pane.toplevel, &program.handle, ());

    pane.toplevel.set_title(title.to_owned());
    desk.talk(&mut program);
    program.show(&pane, 300, 200);
    desk.talk(&mut program);
    (program, pane, decoration)
}

fn painted(desk: &Desk, titles: &Titles, renderer: &Renderer, wear: &Wear) -> Pixels {
    const WALL: Rgb = Rgb::new(0x3a, 0x5a, 0x78);

    let size = Size {
        width: 1000,
        height: 800,
    };
    let plain = Measure::like(1.0, 1.0, 1.0);
    let filled = |area: Rect, colour, opacity| {
        let mut on = Sketch::new(wear, &plain);

        on.faded(
            vde_widgets::Rect::new(
                area.origin.x as f32,
                area.origin.y as f32,
                area.size.width as f32,
                area.size.height as f32,
            ),
            colour,
            opacity,
            0.0,
        );
        Sketched {
            shapes: on.shapes,
            from: (0.0, 0.0),
            scale: 1.0,
            stretched: (1.0, 1.0),
        }
    };
    let mut scene = Scene::default();

    scene.framed = Some(Framed::see_through(size));
    scene.sketched(filled(
        Rect {
            size,
            ..Rect::default()
        },
        WALL,
        1.0,
    ));

    for placed in desk.shell.placed() {
        let scale = Scale::ONE;
        let Placed {
            piece,
            area,
            opacity,
            round,
            ..
        } = placed;

        scene.round(round.map(|round| cut_of(round, round.area, scale, opacity)));

        match round {
            Some(round) if piece != Piece::Picture => titles.draw(
                &placed,
                (&desk.shell, renderer.letters()),
                (area, round.area, scale),
                &mut scene,
            ),

            _ => scene.sketched(filled(area, wear.ground, 1.0)),
        }
    }

    let modifiers = renderer.modifiers(size).unwrap();
    let mut canvas = renderer.canvas(size, &modifiers, &Display::SRGB).unwrap();

    canvas.draw(&scene, Half::First).unwrap();

    Pixels {
        size,
        bytes: canvas.pixels().unwrap().unwrap(),
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_look_is_drawn() {
    const INTO: &str = "../../target/h/pictures";

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open(None).unwrap();

    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let settings = Settings {
            appearance,
            ..Settings::default()
        };
        let head = Letterhead {
            wear: Wear::of(settings.theme()),
            writing: Writing {
                font: None,
                fixed_font: None,
                share: 1.0,
                fixed_share: 1.0,
                ..Writing::default()
            },
            order: Order::default(),
        };
        let titles = Titles::of(head.clone(), renderer.letters());

        for (look, by) in [
            ("cards", SideBySide::of(Tiles::Cards)),
            ("no-gaps", SideBySide::of(Tiles::NoGaps)),
            ("with-names", SideBySide::of(Tiles::WithNames)),
            (
                "title-bars",
                SideBySide {
                    has_title_bars: true,
                    ..SideBySide::default()
                },
            ),
        ] {
            let mut desk = arranging();

            desk.shell.has_bars(Bars {
                measure: renderer.letters().measure(1.0),
                thickness: Thickness::Usual,
                shows_icons: false,
                order: Order::default(),
            });
            desk.shell.dresses_the_arranged(by);

            let mut windows = ["Notes", "Letters", "A name that is much longer than most"]
                .map(|title| named(&mut desk, title));

            for (program, pane, _) in &mut windows {
                desk.talk(program);

                let (width, height, _) = program.heard.configured.last().unwrap().clone();

                program.show(pane, width, height);
                desk.talk(program);
            }

            desk.point_at(500, 300);

            let pixels = painted(&desk, &titles, &renderer, &head.wear);
            let path = Path::new(INTO).join(format!("{name}-tiles-{look}.ppm"));
            let Size { width, height } = pixels.size;
            let mut written = format!("P6 {width} {height} 255\n").into_bytes();

            for [blue, green, red, _] in pixels.bytes.as_chunks::<4>().0 {
                written.extend([red, green, blue]);
            }

            fs::write(path, written).unwrap();
        }
    }
}
