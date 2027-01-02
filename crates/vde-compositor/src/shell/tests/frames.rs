use std::{
    fs::File,
    os::{fd::AsFd, unix::fs::FileExt},
};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_config::{SideBySide, Tiles, TitleBarClick};
use vde_core::{Point, Rect, Size};
use vde_protocol::client::{
    vde_icons_v1::{self, VdeIconsV1},
    vde_shell_v1::VdeShellV1,
    vde_window_actions_v1::VdeWindowActionsV1,
};
use vde_widgets::{Measure, Part, Thickness};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_region::WlRegion,
        wl_shm::{Format, WlShm},
    },
};
use wayland_protocols::xdg::{
    decoration::zv1::client::{
        zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
        zxdg_toplevel_decoration_v1::{Mode, ZxdgToplevelDecorationV1},
    },
    shell::client::xdg_toplevel::State,
    toplevel_icon::v1::client::{
        xdg_toplevel_icon_manager_v1::{self, XdgToplevelIconManagerV1},
        xdg_toplevel_icon_v1::{self, XdgToplevelIconV1},
    },
};

use super::{Desk, Heard, LEFT, Look, MENU, Pane, Program, arranging::Shown, watcher::watching};
use crate::shell::{BarClicks, Bars, Guest, Order, Piece, Placed, SIDE_OF_AN_ICON, Shape};

const HIGH: i32 = 40;

impl Dispatch<VdeIconsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeIconsV1,
        event: vde_icons_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_icons_v1::Event::Wanted { app_id, side } => {
                heard.icons_wanted.push((app_id, side));
            }

            vde_icons_v1::Event::Met { app_id } => heard.programs_met.push(app_id),
            _ => {}
        }
    }
}

impl Dispatch<XdgToplevelIconManagerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgToplevelIconManagerV1,
        event: xdg_toplevel_icon_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel_icon_manager_v1::Event::IconSize { size } => heard.icon_sizes.push(size),
            xdg_toplevel_icon_manager_v1::Event::Done => heard.icon_done += 1,
            _ => {}
        }
    }
}

delegate_noop!(Heard: XdgToplevelIconV1);
delegate_noop!(Heard: VdeWindowActionsV1);

struct Titled {
    desk: Desk,
    program: Program,
    pane: Pane,
    decoration: ZxdgToplevelDecorationV1,
    bar: i32,
}

pub fn with_bars() -> (Desk, i32) {
    let mut desk = Desk::new();

    desk.shell.has_bars(Bars {
        measure: Measure::like(1.0, 8.0, 17.0),
        thickness: Thickness::Usual,
        shows_icons: true,
        order: Order::default(),
    });

    let bar = desk.shell.height_of_a_bar();

    assert!((HIGH - 8..HIGH + 8).contains(&bar), "{bar}");
    (desk, bar)
}

fn titled(width: i32, height: i32) -> Titled {
    let (mut desk, bar) = with_bars();
    let mut program = desk.enter();

    let _pointer = program.seat();
    let pane = program.pane();
    let decoration = program
        .global::<ZxdgDecorationManagerV1>()
        .get_toplevel_decoration(&pane.toplevel, &program.handle, ());

    pane.toplevel.set_title("Notes".to_owned());
    desk.talk(&mut program);
    program.show(&pane, width, height);
    desk.talk(&mut program);

    Titled {
        desk,
        program,
        pane,
        decoration,
        bar,
    }
}

impl Titled {
    fn pieces(&self) -> Vec<(Piece, Rect)> {
        self.desk
            .shell
            .placed()
            .iter()
            .map(|Placed { piece, area, .. }| (*piece, *area))
            .collect()
    }

    fn frame(&self) -> Rect {
        self.desk.shell.placed()[0].round.unwrap().area
    }

    fn told(&self) -> (i32, i32) {
        let (width, height, _) = self.program.heard.configured.last().unwrap();

        (*width, *height)
    }
}

fn filled_buffer(
    program: &Program,
    width: i32,
    height: i32,
    stride: i32,
    format: Format,
    pixel: [u8; 4],
) -> WlBuffer {
    let length = stride * height;
    let memory = File::from(memfd_create("icon", MemfdFlags::CLOEXEC).unwrap());
    let mut row = vec![0_u8; stride as usize];

    for chunk in row[..width as usize * 4].as_chunks_mut::<4>().0 {
        *chunk = pixel;
    }

    for line in 0..height {
        memory
            .write_all_at(&row, line as u64 * stride as u64)
            .unwrap();
    }

    let pool = program
        .global::<WlShm>()
        .create_pool(memory.as_fd(), length, &program.handle, ());

    pool.create_buffer(0, width, height, stride, format, &program.handle, ())
}

#[test]
fn a_program_that_leaves_its_frame_to_us_gets_a_bar_above_what_it_draws() {
    let mut titled = titled(300, 200);

    let bar = titled.bar;
    let frame = titled.frame();

    assert_eq!(titled.program.heard.decorated, [Mode::ServerSide]);
    assert_eq!((frame.size.width, frame.size.height), (300, 200 + bar));

    let Rect { origin, .. } = frame;
    let below = Rect::new(origin.x, origin.y + bar, 300, 200);

    assert_eq!(
        titled.pieces()[1..],
        [
            (Piece::Picture, below),
            (Piece::Bar, Rect::new(origin.x, origin.y, 300, bar)),
            (Piece::Line, frame),
        ]
    );

    titled.pane.toplevel.set_maximized();
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (1000, 800 - bar));

    titled.program.show(&titled.pane, 1000, 800 - bar);
    titled.desk.talk(&mut titled.program);

    assert_eq!(
        titled.pieces(),
        [
            (Piece::Picture, Rect::new(0, bar, 1000, 800 - bar)),
            (Piece::Bar, Rect::new(0, 0, 1000, bar)),
        ]
    );

    titled.pane.toplevel.set_fullscreen(None);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (1000, 800));

    titled.program.show(&titled.pane, 1000, 800);
    titled.desk.talk(&mut titled.program);

    assert_eq!(
        titled.pieces(),
        [(Piece::Picture, Rect::new(0, 0, 1000, 800))]
    );
}

#[test]
fn a_window_with_a_bar_is_told_the_room_below_it() {
    let mut titled = titled(300, 200);
    let slimmer = Bars {
        measure: Measure::like(1.0, 8.0, 17.0),
        thickness: Thickness::Small,
        shows_icons: true,
        order: Order::default(),
    };

    assert_eq!(
        titled.program.heard.bounds.last(),
        Some(&(1000, 800 - titled.bar))
    );

    titled.desk.shell.has_bars(slimmer);
    titled.desk.talk(&mut titled.program);

    let bar = titled.desk.shell.height_of_a_bar();

    assert_ne!(bar, titled.bar);
    assert_eq!(titled.program.heard.bounds.last(), Some(&(1000, 800 - bar)));
}

#[test]
fn an_arranged_window_has_no_bar_or_a_strip_with_its_name_beside_others() {
    let mut titled = titled(300, 200);

    titled.desk.shell.arranges_windows(true);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (1000, 800));

    titled
        .desk
        .shell
        .dresses_the_arranged(SideBySide::of(Tiles::WithNames));
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (1000, 800));

    let _other = Shown::on(&mut titled.desk);

    titled.desk.talk(&mut titled.program);

    let (width, height) = titled.told();

    assert_eq!((width, height), (491, 788 - 24));

    titled.program.show(&titled.pane, width, height);
    titled.desk.talk(&mut titled.program);

    assert!(
        titled
            .pieces()
            .contains(&(Piece::Bar, Rect::new(6, 6, 491, 24)))
    );

    titled.desk.shell.dresses_the_arranged(SideBySide {
        has_title_bars: true,
        ..SideBySide::default()
    });
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (488, 784 - titled.bar));
}

#[test]
fn a_program_that_draws_its_own_frame_and_shadow_is_left_alone() {
    let mut titled = titled(300, 200);

    titled.decoration.set_mode(Mode::ClientSide);
    titled.desk.talk(&mut titled.program);
    titled.pane.shell.set_window_geometry(10, 10, 280, 220);
    titled.program.show(&titled.pane, 300, 240);
    titled.desk.talk(&mut titled.program);

    assert_eq!(
        titled.program.heard.decorated,
        [Mode::ServerSide, Mode::ClientSide]
    );
    assert!(
        titled
            .pieces()
            .iter()
            .all(|(piece, _)| *piece == Piece::Picture)
    );
}

#[test]
fn a_window_that_gives_its_bar_away_or_takes_it_back_draws_as_much_as_before() {
    let mut titled = titled(300, 200);

    titled.decoration.set_mode(Mode::ClientSide);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (300, 200));

    titled.program.show(&titled.pane, 300, 200);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.desk.sizes(), [(300, 200)]);

    titled.decoration.set_mode(Mode::ServerSide);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (300, 200));

    titled.program.show(&titled.pane, 300, 200);
    titled.desk.talk(&mut titled.program);

    let Size { width, height } = titled.frame().size;

    assert_eq!((width, height), (300, 200 + titled.bar));
}

#[test]
fn a_window_that_gives_its_bar_away_while_it_fills_the_screen_comes_back_as_large_as_it_drew() {
    let mut titled = titled(300, 200);

    titled.pane.toplevel.set_fullscreen(None);
    titled.desk.talk(&mut titled.program);
    titled.program.show(&titled.pane, 1000, 800);
    titled.decoration.set_mode(Mode::ClientSide);
    titled.desk.talk(&mut titled.program);
    titled.pane.toplevel.unset_fullscreen();
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (300, 200));
}

#[test]
fn a_window_is_led_closed_and_enlarged_by_its_bar() {
    let mut titled = titled(300, 200);

    let frame = titled.frame();
    let (x, y) = (frame.origin.x, frame.origin.y);
    let middle = y + titled.bar / 2;

    titled.desk.point_at(x + 100, middle);
    titled.desk.press(LEFT);
    titled.desk.point_at(x + 130, middle + 20);
    titled.desk.release(LEFT);

    assert_eq!(
        titled.frame().origin,
        Point {
            x: x + 30,
            y: y + 20
        }
    );
    assert_eq!(titled.program.heard.pointed, []);

    let right = x + 30 + 300;

    titled.desk.point_at(right - 20, middle + 20);
    titled.desk.press(LEFT);
    titled.desk.point_at(right - 150, middle + 20);
    titled.desk.release(LEFT);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.program.heard.closed, 0);

    titled.desk.point_at(right - 20, middle + 20);
    titled.desk.press(LEFT);
    titled.desk.release(LEFT);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.program.heard.closed, 1);

    titled.desk.point_at(x + 130, middle + 20);

    for _ in 0..2 {
        titled.desk.press(LEFT);
        titled.desk.release(LEFT);
    }

    titled.desk.talk(&mut titled.program);

    let (.., states) = titled.program.heard.configured.last().unwrap();

    assert!(states.contains(&State::Maximized));
}

#[test]
fn a_window_is_resized_from_around_it_unless_it_is_of_one_size() {
    let mut titled = titled(300, 200);

    let frame = titled.frame();
    let (right, bottom) = (frame.right(), frame.bottom());

    titled.desk.point_at(right + 3, bottom + 3);

    assert_eq!(
        titled.desk.shell.pointer().unwrap().look,
        Look::Shape(Shape::SeResize)
    );

    titled.desk.press(LEFT);
    titled.desk.point_at(right + 53, bottom + 33);
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.told(), (350, 230));

    titled.desk.release(LEFT);

    titled.program.show(&titled.pane, 350, 230);
    titled.pane.toplevel.set_min_size(350, 230);
    titled.pane.toplevel.set_max_size(350, 230);
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.point_at(right + 53, bottom + 33);

    assert_eq!(
        titled.desk.shell.pointer().unwrap().look,
        Look::Shape(Shape::Default)
    );
}

#[test]
fn a_window_without_corners_of_its_own_is_cut_round_and_one_with_margins_is_not() {
    let (mut desk, _) = with_bars();
    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let rounds = |desk: &Desk| {
        desk.shell
            .placed()
            .iter()
            .filter(|placed| placed.round.is_some_and(|round| round.corner > 0.0))
            .count()
    };

    assert_eq!(rounds(&desk), 0);

    let whole: WlRegion = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    whole.add(0, 0, 300, 200);
    pane.surface.set_opaque_region(Some(&whole));
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(rounds(&desk), 3);

    pane.shell.set_window_geometry(10, 10, 280, 180);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(rounds(&desk), 0);
}

#[test]
fn a_window_that_draws_its_own_bar_and_no_shadow_is_cut_round_unless_it_has_one_size() {
    let mut titled = titled(300, 200);
    let rounds = |titled: &Titled| {
        titled
            .desk
            .shell
            .placed()
            .iter()
            .filter(|placed| placed.round.is_some_and(|round| round.corner > 0.0))
            .count()
    };

    titled.decoration.set_mode(Mode::ClientSide);
    titled.desk.talk(&mut titled.program);
    titled.program.show(&titled.pane, 300, 200);
    titled.desk.talk(&mut titled.program);

    assert_eq!(rounds(&titled), 3);

    titled.pane.toplevel.set_min_size(300, 200);
    titled.pane.toplevel.set_max_size(300, 200);
    titled.program.show(&titled.pane, 300, 200);
    titled.desk.talk(&mut titled.program);

    assert_eq!(rounds(&titled), 0);
}

#[test]
fn a_menu_opens_below_what_it_belongs_to_and_not_below_the_bar() {
    let mut titled = titled(300, 200);

    let Point { x, y } = titled.frame().origin;

    titled
        .program
        .opened_menu(&mut titled.desk, &titled.pane.shell, false);

    let (_, menu) = *titled.pieces().last().unwrap();

    assert_eq!(menu.size, MENU);
    assert_eq!(
        menu.origin,
        Point {
            x: x + 10,
            y: y + titled.bar + 20
        }
    );
}

#[test]
fn a_bar_shows_the_name_and_what_is_pointed_at() {
    let mut titled = titled(300, 200);

    let frame = titled.desk.shell.placed()[0].surface;
    let area = titled.frame();

    titled
        .desk
        .point_at(area.right() - 20, area.origin.y + titled.bar / 2);

    let told = titled.desk.shell.frame_of(frame).unwrap();

    assert_eq!(told.title, "Notes");
    assert_eq!(told.pointed, Some(Part::Close));
    assert!(told.look.is_active && told.look.can_maximize);

    titled.pane.toplevel.destroy();
    titled.pane.shell.destroy();
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.desk.shell.frame_of(frame), None);
    assert!(titled.desk.shell.forgotten().contains(&frame));
}

#[test]
fn the_icon_of_a_program_is_asked_for_once_and_shown_once_it_is_found() {
    const SIDE: u32 = 18;

    let mut titled = titled(300, 200);

    let mut finder = titled.desk.let_in(Guest::Part);

    let icons = finder.global::<VdeShellV1>().get_icons(&finder.handle, ());

    titled.pane.toplevel.set_app_id("notes".to_owned());
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut finder);

    assert_eq!(
        finder.heard.icons_wanted,
        [SIDE, 16, 32].map(|side| ("notes".to_owned(), side))
    );

    let frame = titled.desk.shell.placed()[0].surface;
    let has_a_place = |desk: &Desk| desk.shell.frame_of(frame).unwrap().look.has_an_icon;

    assert!(has_a_place(&titled.desk));
    assert_eq!(titled.desk.shell.icon_of_frame(frame, SIDE), None);

    let pixels = Program::memory(SIDE as usize * 4);

    icons.show("notes".to_owned(), SIDE, SIDE as i32, 1, pixels.as_fd());
    titled.desk.talk(&mut finder);

    let found = titled.desk.shell.icon_of_frame(frame, SIDE).unwrap();

    assert_eq!(
        found.size,
        Size {
            width: SIDE as i32,
            height: 1
        }
    );

    icons.forget();
    titled.desk.talk(&mut finder);

    assert_eq!(finder.heard.icons_wanted.len(), 6);

    icons.show_none("notes".to_owned(), SIDE);
    titled.desk.talk(&mut finder);

    assert!(!has_a_place(&titled.desk));
}

#[test]
fn the_overview_shows_the_icon_a_window_brought_itself() {
    const SIDE: u32 = SIDE_OF_AN_ICON as u32;

    let mut titled = titled(300, 200);

    let manager: XdgToplevelIconManagerV1 = titled.program.global();
    let icon = manager.create_icon(&titled.program.handle, ());
    let own = filled_buffer(
        &titled.program,
        48,
        48,
        192,
        Format::Argb8888,
        [7, 6, 5, 255],
    );

    titled.pane.toplevel.set_app_id("notes".to_owned());
    icon.add_buffer(&own, 1);
    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.shell.show_all_windows_or_not();

    let frame = titled.desk.shell.placed()[0].surface;
    let shown = titled.desk.shell.icon_of_frame(frame, SIDE).unwrap();

    assert_eq!(shown.bytes[..4], [7, 6, 5, 255]);
}

#[test]
fn a_window_icon_by_name_replaces_its_programs_icon_on_the_bar_and_the_panel() {
    const SIDE: u32 = 18;

    let mut titled = titled(300, 200);

    let mut finder = titled.desk.let_in(Guest::Part);
    let mut panel = watching(&mut titled.desk);

    let icons = finder.global::<VdeShellV1>().get_icons(&finder.handle, ());

    titled.pane.toplevel.set_app_id("notes".to_owned());
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut finder);

    let app_pixels = Program::memory(SIDE as usize * 4);

    icons.show("notes".to_owned(), SIDE, SIDE as i32, 1, app_pixels.as_fd());
    titled.desk.talk(&mut finder);

    let manager: XdgToplevelIconManagerV1 = titled.program.global();

    titled.desk.talk(&mut titled.program);

    assert!(!titled.program.heard.icon_sizes.is_empty());
    assert_eq!(titled.program.heard.icon_done, 1);

    let icon = manager.create_icon(&titled.program.handle, ());

    icon.set_name("document-edit".to_owned());
    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    icon.destroy();
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut finder);
    titled.desk.talk(&mut panel);

    assert_eq!(
        finder.heard.icons_wanted,
        [SIDE, 16, 32].map(|side| ("notes".to_owned(), side))
    );
    assert_eq!(panel.heard.windows[0].icon_name(), None);

    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut finder);
    titled.desk.talk(&mut panel);

    assert_eq!(
        finder.heard.icons_wanted,
        ["notes", "document-edit"]
            .map(|name| [SIDE, 16, 32].map(|side| (name.to_owned(), side)))
            .concat()
    );
    assert_eq!(panel.heard.windows[0].icon_name(), Some("document-edit"));

    let frame = titled.desk.shell.placed()[0].surface;

    assert!(titled.desk.shell.frame_of(frame).unwrap().look.has_an_icon);
    assert_eq!(titled.desk.shell.icon_of_frame(frame, SIDE), None);

    let custom_pixels = Program::memory(4 * 4);

    icons.show(
        "document-edit".to_owned(),
        SIDE,
        2,
        2,
        custom_pixels.as_fd(),
    );
    titled.desk.talk(&mut finder);

    let shown = titled.desk.shell.icon_of_frame(frame, SIDE).unwrap();

    assert_eq!(
        shown.size,
        Size {
            width: 2,
            height: 2
        }
    );

    manager.set_icon(&titled.pane.toplevel, None);
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut panel);

    let reverted = titled.desk.shell.icon_of_frame(frame, SIDE).unwrap();

    assert_eq!(
        reverted.size,
        Size {
            width: SIDE as i32,
            height: 1
        }
    );
    assert_eq!(panel.heard.windows[0].icon_name(), None);
}

#[test]
fn a_window_icon_by_pictures_picks_the_best_size_and_reaches_the_panel() {
    let mut titled = titled(300, 200);

    let mut panel = watching(&mut titled.desk);
    let manager: XdgToplevelIconManagerV1 = titled.program.global();

    let icon = manager.create_icon(&titled.program.handle, ());
    let small = filled_buffer(
        &titled.program,
        16,
        16,
        64,
        Format::Argb8888,
        [10, 20, 30, 40],
    );
    let old_medium = filled_buffer(&titled.program, 32, 32, 128, Format::Argb8888, [1, 1, 1, 1]);
    let medium = filled_buffer(
        &titled.program,
        32,
        32,
        140,
        Format::Xrgb8888,
        [50, 60, 70, 0],
    );
    let large = filled_buffer(
        &titled.program,
        64,
        64,
        256,
        Format::Argb8888,
        [9, 8, 7, 255],
    );

    icon.add_buffer(&small, 1);
    icon.add_buffer(&old_medium, 2);
    icon.add_buffer(&medium, 2);
    old_medium.destroy();
    icon.add_buffer(&large, 1);
    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    icon.destroy();
    small.destroy();
    medium.destroy();
    large.destroy();
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut panel);

    let frame = titled.desk.shell.placed()[0].surface;

    assert!(titled.desk.shell.frame_of(frame).unwrap().look.has_an_icon);

    let for_bar = titled.desk.shell.icon_of_frame(frame, 18).unwrap();

    assert_eq!(
        for_bar.size,
        Size {
            width: 32,
            height: 32
        }
    );
    assert_eq!(&for_bar.bytes[..4], &[50, 60, 70, 255]);

    let for_small_bar = titled.desk.shell.icon_of_frame(frame, 16).unwrap();

    assert_eq!(
        for_small_bar.size,
        Size {
            width: 16,
            height: 16
        }
    );
    assert_eq!(&for_small_bar.bytes[..4], &[10, 20, 30, 40]);

    let on_panel = panel.heard.windows[0].icon().unwrap();

    assert_eq!(
        on_panel.size,
        Size {
            width: 64,
            height: 64
        }
    );
    assert_eq!(&on_panel.bytes[..4], &[9, 8, 7, 255]);

    let empty = manager.create_icon(&titled.program.handle, ());

    manager.set_icon(&titled.pane.toplevel, Some(&empty));
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut panel);

    assert_eq!(titled.desk.shell.icon_of_frame(frame, 18), None);
    assert_eq!(panel.heard.windows[0].icon(), None);
}

#[test]
fn a_missing_icon_name_falls_back_to_its_picture_and_sandboxed_programs_may_set_icons() {
    const SIDE: u32 = 18;

    let mut titled = titled(300, 200);

    let mut finder = titled.desk.let_in(Guest::Part);

    let icons = finder.global::<VdeShellV1>().get_icons(&finder.handle, ());
    let manager: XdgToplevelIconManagerV1 = titled.program.global();
    let icon = manager.create_icon(&titled.program.handle, ());
    let picture = filled_buffer(
        &titled.program,
        24,
        24,
        96,
        Format::Argb8888,
        [7, 6, 5, 255],
    );

    icon.set_name("no-such-icon".to_owned());
    icon.add_buffer(&picture, 1);
    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut finder);

    icons.show_none("no-such-icon".to_owned(), SIDE);
    titled.desk.talk(&mut finder);

    let frame = titled.desk.shell.placed()[0].surface;
    let shown = titled.desk.shell.icon_of_frame(frame, SIDE).unwrap();

    assert_eq!(
        shown.size,
        Size {
            width: 24,
            height: 24
        }
    );

    let mut sandboxed = titled.desk.let_in(Guest::Sandboxed);

    let pane = sandboxed.opened(&mut titled.desk, 100, 100);
    let manager: XdgToplevelIconManagerV1 = sandboxed.global();
    let icon = manager.create_icon(&sandboxed.handle, ());

    icon.set_name("sandbox-app".to_owned());
    manager.set_icon(&pane.toplevel, Some(&icon));
    pane.surface.commit();
    titled.desk.talk(&mut sandboxed);
}

#[test]
fn a_program_with_a_huge_icon_or_very_many_of_them_goes_on_living() {
    const SIDE: u32 = 18;
    const MANY: i32 = 40;

    let mut titled = titled(300, 200);

    let manager: XdgToplevelIconManagerV1 = titled.program.global();
    let icon = manager.create_icon(&titled.program.handle, ());
    let large = filled_buffer(
        &titled.program,
        1024,
        1024,
        4096,
        Format::Argb8888,
        [7, 6, 5, 255],
    );

    icon.add_buffer(&large, 1);
    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);

    let frame = titled.desk.shell.placed()[0].surface;
    let shown = titled.desk.shell.icon_of_frame(frame, SIDE).unwrap();

    assert_eq!(
        shown.size,
        Size {
            width: 512,
            height: 512
        }
    );
    assert_eq!(&shown.bytes[..4], &[7, 6, 5, 255]);

    let icon = manager.create_icon(&titled.program.handle, ());
    let huge = titled.program.buffer(4096, 4096);

    icon.add_buffer(&huge, 1);
    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);

    assert_eq!(titled.desk.shell.icon_of_frame(frame, SIDE), None);

    let icon = manager.create_icon(&titled.program.handle, ());
    let pictures: Vec<_> = (1..=MANY)
        .map(|side| titled.program.buffer(side, side))
        .collect();

    for picture in &pictures {
        icon.add_buffer(picture, 1);
    }

    manager.set_icon(&titled.pane.toplevel, Some(&icon));
    titled.pane.surface.commit();
    titled.desk.talk(&mut titled.program);

    assert!(titled.desk.shell.icon_of_frame(frame, SIDE).is_some());
}

#[test]
fn a_bad_toplevel_icon_is_refused_and_a_client_that_dies_leaves_no_trace() {
    let mut desk = Desk::with_a_gpu(None);

    let mut immutable = desk.enter();

    let pane = immutable.opened(&mut desk, 100, 100);
    let manager: XdgToplevelIconManagerV1 = immutable.global();
    let icon = manager.create_icon(&immutable.handle, ());

    manager.set_icon(&pane.toplevel, Some(&icon));
    icon.set_name("too-late".to_owned());

    assert!(!desk.is_heard_by(&mut immutable));
    assert_eq!(
        immutable.fault(),
        Some((
            "xdg_toplevel_icon_v1".to_owned(),
            xdg_toplevel_icon_v1::Error::Immutable as u32
        ))
    );

    let mut non_square = desk.enter();

    let icon = non_square
        .global::<XdgToplevelIconManagerV1>()
        .create_icon(&non_square.handle, ());
    let buffer = non_square.buffer(32, 16);

    icon.add_buffer(&buffer, 1);

    assert!(!desk.is_heard_by(&mut non_square));
    assert_eq!(
        non_square.fault(),
        Some((
            "xdg_toplevel_icon_v1".to_owned(),
            xdg_toplevel_icon_v1::Error::InvalidBuffer as u32
        ))
    );

    let mut bad_scale = desk.enter();

    let icon = bad_scale
        .global::<XdgToplevelIconManagerV1>()
        .create_icon(&bad_scale.handle, ());
    let buffer = bad_scale.buffer(16, 16);

    icon.add_buffer(&buffer, 0);

    assert!(!desk.is_heard_by(&mut bad_scale));
    assert_eq!(
        bad_scale.fault(),
        Some((
            "xdg_toplevel_icon_v1".to_owned(),
            xdg_toplevel_icon_v1::Error::InvalidBuffer as u32
        ))
    );

    let mut dmabuf = desk.enter();

    let icon = dmabuf
        .global::<XdgToplevelIconManagerV1>()
        .create_icon(&dmabuf.handle, ());
    let buffer = dmabuf.drawn(16, 16);

    icon.add_buffer(&buffer, 1);

    assert!(!desk.is_heard_by(&mut dmabuf));
    assert_eq!(
        dmabuf.fault(),
        Some((
            "xdg_toplevel_icon_v1".to_owned(),
            xdg_toplevel_icon_v1::Error::InvalidBuffer as u32
        ))
    );

    let mut truncated = desk.enter();

    let icon = truncated
        .global::<XdgToplevelIconManagerV1>()
        .create_icon(&truncated.handle, ());
    let short = File::from(memfd_create("short", MemfdFlags::CLOEXEC).unwrap());
    let pool = truncated
        .global::<WlShm>()
        .create_pool(short.as_fd(), 64, &truncated.handle, ());
    let buffer = pool.create_buffer(0, 4, 4, 16, Format::Argb8888, &truncated.handle, ());

    icon.add_buffer(&buffer, 1);

    assert!(!desk.is_heard_by(&mut truncated));
    assert_eq!(
        truncated.fault(),
        Some((
            "xdg_toplevel_icon_v1".to_owned(),
            xdg_toplevel_icon_v1::Error::InvalidBuffer as u32
        ))
    );

    let mut dropped_buffer = desk.enter();

    let icon = dropped_buffer
        .global::<XdgToplevelIconManagerV1>()
        .create_icon(&dropped_buffer.handle, ());
    let buffer = dropped_buffer.buffer(16, 16);

    icon.add_buffer(&buffer, 1);
    buffer.destroy();

    assert!(!desk.is_heard_by(&mut dropped_buffer));
    assert_eq!(
        dropped_buffer.fault(),
        Some((
            "xdg_toplevel_icon_v1".to_owned(),
            xdg_toplevel_icon_v1::Error::NoBuffer as u32
        ))
    );

    let mut dying = desk.enter();

    let icon = dying
        .global::<XdgToplevelIconManagerV1>()
        .create_icon(&dying.handle, ());
    let buffer = dying.buffer(16, 16);

    icon.add_buffer(&buffer, 1);
    desk.talk(&mut dying);
    drop(dying);

    let mut survivor = desk.enter();

    let _pane = survivor.opened(&mut desk, 100, 100);

    desk.talk(&mut survivor);
}

#[test]
fn every_choice_of_double_middle_and_right_click_works_on_a_compositor_title_bar() {
    use std::time::Duration;

    use vde_wm::Placement;

    const MIDDLE: u16 = 0x112;
    const RIGHT: u16 = 0x111;

    let run = |action: TitleBarClick, button: u16, is_double: bool| {
        let mut titled = titled(300, 200);

        let top_id = titled.desk.shell.desktop.focused().unwrap().id;
        let mut panel = watching(&mut titled.desk);

        panel.shown_part(&mut titled.desk, super::parts::bottom_panel);

        let mut lower = titled.desk.enter();

        let _below = lower.opened(&mut titled.desk, 300, 200);

        titled.desk.talk(&mut lower);
        titled.desk.talk(&mut titled.program);

        let other_id = titled.desk.shell.desktop.focused().unwrap().id;

        titled.desk.shell.bring(top_id);
        titled.desk.talk(&mut titled.program);
        titled.desk.talk(&mut panel);

        let bar = titled.desk.shell.bar_of_a_window(top_id).unwrap().area;
        let at = Point {
            x: bar.origin.x + bar.size.width / 2,
            y: bar.origin.y + bar.size.height / 2,
        };

        titled.desk.shell.bar_clicks(BarClicks {
            double_click: action,
            middle_click: action,
            right_click: action,
        });
        titled.desk.point_at(at.x, at.y);

        if is_double {
            titled.desk.shell.time_is(Duration::from_millis(100));
            titled.desk.press(LEFT);
            titled.desk.release(LEFT);
            titled.desk.shell.time_is(Duration::from_millis(200));
            titled.desk.press(LEFT);
            titled.desk.release(LEFT);
        } else {
            titled.desk.press(button);
            titled.desk.release(button);
        }

        titled.desk.talk(&mut titled.program);
        titled.desk.talk(&mut panel);

        let window = titled.desk.shell.desktop.window(top_id).unwrap();
        let menus: usize = panel
            .heard
            .windows
            .iter()
            .map(|window| window.menus.len())
            .sum();

        match action {
            TitleBarClick::Maximize => assert_eq!(window.placement, Placement::Maximized),
            TitleBarClick::Minimize => assert!(window.is_minimized),

            TitleBarClick::SendBehind => {
                assert_eq!(titled.desk.shell.desktop.focused().unwrap().id, other_id);
                assert_eq!(
                    titled.desk.shell.desktop.lowest_first().next().unwrap().id,
                    top_id
                );
            }

            TitleBarClick::StayOnTop => assert!(window.stays_on_top),
            TitleBarClick::Close => assert!(titled.program.heard.closed > 0),
            TitleBarClick::Menu => assert_eq!(menus, 1),

            TitleBarClick::Nothing => {
                assert_eq!(window.placement, Placement::Floating);
                assert!(!window.is_minimized);
                assert!(!window.stays_on_top);
                assert_eq!(titled.program.heard.closed, 0);
                assert_eq!(menus, 0);
            }
        }
    };

    for action in [
        TitleBarClick::Maximize,
        TitleBarClick::Minimize,
        TitleBarClick::SendBehind,
        TitleBarClick::StayOnTop,
        TitleBarClick::Close,
        TitleBarClick::Menu,
        TitleBarClick::Nothing,
    ] {
        run(action, LEFT, true);
        run(action, MIDDLE, false);
        run(action, RIGHT, false);
    }
}

#[test]
fn every_guest_can_send_its_window_behind_or_keep_it_on_top_without_vde_shell() {
    use wayland_client::Proxy;

    for guest in [
        super::parts::PART,
        Guest::Helper,
        Guest::Program,
        Guest::Sandboxed,
    ] {
        let mut desk = Desk::new();

        let mut first = desk.let_in(guest);
        let mut second = desk.let_in(guest);
        let one = first.opened(&mut desk, 200, 200);
        let two = second.opened(&mut desk, 200, 200);

        desk.talk(&mut first);
        desk.talk(&mut second);

        let has_shell = first
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == VdeShellV1::interface().name);

        assert_eq!(has_shell, guest == super::parts::PART, "{guest:?}");

        let first_id = desk.shell.desktop.lowest_first().next().unwrap().id;
        let second_id = desk.shell.desktop.focused().unwrap().id;

        second
            .global::<VdeWindowActionsV1>()
            .send_behind(&two.surface);
        desk.talk(&mut second);

        assert_eq!(
            desk.shell.desktop.focused().unwrap().id,
            first_id,
            "{guest:?}"
        );
        assert_eq!(
            desk.shell.desktop.lowest_first().next().unwrap().id,
            second_id,
            "{guest:?}"
        );

        first
            .global::<VdeWindowActionsV1>()
            .toggle_on_top(&one.surface);
        desk.talk(&mut first);

        assert!(
            desk.shell.desktop.window(first_id).unwrap().stays_on_top,
            "{guest:?}"
        );

        first
            .global::<VdeWindowActionsV1>()
            .toggle_on_top(&one.surface);
        desk.talk(&mut first);

        assert!(
            !desk.shell.desktop.window(first_id).unwrap().stays_on_top,
            "{guest:?}"
        );
    }
}

#[test]
fn middle_and_right_click_on_compositor_title_bar_buttons_do_not_run_the_empty_bar_action() {
    const MIDDLE: u16 = 0x112;
    const RIGHT: u16 = 0x111;

    let mut titled = titled(300, 200);

    let top_id = titled.desk.shell.desktop.focused().unwrap().id;
    let mut panel = watching(&mut titled.desk);

    panel.shown_part(&mut titled.desk, super::parts::bottom_panel);
    titled.desk.talk(&mut titled.program);
    titled.desk.talk(&mut panel);

    titled.desk.shell.bar_clicks(BarClicks {
        double_click: TitleBarClick::Close,
        middle_click: TitleBarClick::Close,
        right_click: TitleBarClick::Close,
    });

    let bar = titled.desk.shell.bar_of_a_window(top_id).unwrap();

    for (part, rect) in bar.parts {
        let at = Point {
            x: rect.origin.x + rect.size.width / 2,
            y: rect.origin.y + rect.size.height / 2,
        };
        let menus_before: usize = panel
            .heard
            .windows
            .iter()
            .map(|window| window.menus.len())
            .sum();

        titled.desk.point_at(at.x, at.y);
        titled.desk.press(MIDDLE);
        titled.desk.release(MIDDLE);
        titled.desk.talk(&mut titled.program);
        titled.desk.talk(&mut panel);

        assert_eq!(titled.program.heard.closed, 0, "middle on {part:?}");

        let menus_after_middle: usize = panel
            .heard
            .windows
            .iter()
            .map(|window| window.menus.len())
            .sum();

        assert_eq!(menus_after_middle, menus_before, "middle on {part:?}");

        titled.desk.press(RIGHT);
        titled.desk.release(RIGHT);
        titled.desk.talk(&mut titled.program);
        titled.desk.talk(&mut panel);

        assert_eq!(titled.program.heard.closed, 0, "right on {part:?}");

        let menus_after_right: usize = panel
            .heard
            .windows
            .iter()
            .map(|window| window.menus.len())
            .sum();

        assert_eq!(menus_after_right, menus_before + 1, "right on {part:?}");
    }
}
