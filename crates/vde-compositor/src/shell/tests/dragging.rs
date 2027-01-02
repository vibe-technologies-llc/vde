use vde_config::{Motion, Movement};
use vde_core::Rect;
use wayland_client::protocol::wl_data_device_manager::DndAction;
use wayland_protocols::xdg::{
    decoration::zv1::client::zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    shell::client::xdg_toplevel::ResizeEdge,
    toplevel_drag::v1::client::xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1,
};

use super::{
    Desk, LEFT, Pane, Program,
    frames::with_bars,
    layer::Layered,
    moving::STYLES,
    screen,
    tablets::{pen, touching},
};

const SUPER: u16 = 125;
const PANEL: i32 = 30;

fn under_a_panel() -> (Desk, Program, Layered, i32) {
    let (mut desk, bar) = with_bars();
    let mut shell = desk.enter();

    let panel = shell.bar(&mut desk);

    (desk, shell, panel, bar)
}

fn decorated(desk: &mut Desk, program: &mut Program, width: i32, height: i32) -> Pane {
    let pane = program.pane();
    let _decoration = program
        .global::<ZxdgDecorationManagerV1>()
        .get_toplevel_decoration(&pane.toplevel, &program.handle, ());

    desk.talk(program);
    program.show(&pane, width, height);
    desk.talk(program);
    pane
}

fn lies(desk: &Desk) -> Rect {
    desk.areas()[0]
}

fn drag_with_super(desk: &mut Desk, held: (i32, i32), to: (i32, i32)) {
    let Rect { origin, .. } = lies(desk);

    desk.key(SUPER, true, 1);
    desk.point_at(origin.x + held.0, origin.y + held.1);
    desk.press(LEFT);
    desk.point_at(to.0, to.1);
}

fn let_go(desk: &mut Desk) {
    desk.release(LEFT);
    desk.key(SUPER, false, 1);
}

#[test]
fn a_window_let_go_with_its_title_bar_under_the_panel_is_put_back_below_it() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.enter();

    let _pane = decorated(&mut desk, &mut program, 300, 200);

    drag_with_super(&mut desk, (150, 150), (400, 60));

    assert!(lies(&desk).origin.y - bar < 0, "{:?}", lies(&desk));

    let dragged = lies(&desk);

    let_go(&mut desk);

    assert_eq!(
        lies(&desk),
        Rect::new(dragged.origin.x, PANEL + bar, 300, 200)
    );
}

#[test]
fn a_window_carried_by_a_finger_is_put_back_once_the_finger_is_lifted() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.is_touchable();

    let _touch = program.touch();
    let pane = decorated(&mut desk, &mut program, 200, 100);
    let Rect { origin, .. } = lies(&desk);

    desk.lands(2, (origin.x + 100, origin.y + 50));
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.slides(2, (origin.x + 100, 40));

    assert!(lies(&desk).origin.y - bar < PANEL);

    desk.lifts(2);

    assert_eq!(lies(&desk).origin.y - bar, PANEL);
}

#[test]
fn a_window_carried_by_a_pen_is_put_back_once_the_pen_is_lifted() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();

    desk.has_a_tablet();

    let mut program = desk.enter();

    let _seat = program.knows_tablets();
    let _pointer = program.seat();
    let pane = decorated(&mut desk, &mut program, 200, 100);
    let Rect { origin, .. } = lies(&desk);

    desk.draws(touching((origin.x + 100, origin.y + 50)));
    desk.talk(&mut program);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.draws(touching((origin.x + 100, 40)));

    assert!(lies(&desk).origin.y - bar < PANEL);

    desk.draws(pen((origin.x + 100, 40)));

    assert_eq!(lies(&desk).origin.y - bar, PANEL);
}

#[test]
fn a_window_is_put_back_within_the_screen_it_is_let_go_on() {
    let (mut desk, bar) = with_bars();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut shell = desk.enter();

    let _panel = shell.bar(&mut desk);
    let mut program = desk.enter();

    let _pane = decorated(&mut desk, &mut program, 300, 200);

    drag_with_super(&mut desk, (150, 150), (1500, 40));

    assert!(lies(&desk).origin.y - bar < 0);

    let_go(&mut desk);

    assert_eq!(lies(&desk).origin.x, 1350);
    assert_eq!(lies(&desk).origin.y, bar);

    drag_with_super(&mut desk, (150, 150), (500, 40));
    let_go(&mut desk);

    assert_eq!(lies(&desk).origin.x, 350);
    assert_eq!(lies(&desk).origin.y, PANEL + bar);
}

#[test]
fn a_window_larger_than_the_screen_keeps_its_title_bar_in_reach() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.enter();

    let _pane = decorated(&mut desk, &mut program, 1400, 1200);

    let Rect { origin, .. } = lies(&desk);

    desk.key(SUPER, true, 1);
    desk.point_at(500, 700);
    desk.press(LEFT);
    desk.point_at(500, 400);
    let_go(&mut desk);

    assert_eq!(lies(&desk).origin.x, origin.x);
    assert_eq!(lies(&desk).origin.y, PANEL + bar);
    assert_eq!(lies(&desk).size.height, 1200);
}

#[test]
fn the_sides_stay_where_they_are_let_go_unless_too_little_of_the_title_bar_is_left() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.enter();

    let _pane = decorated(&mut desk, &mut program, 400, 200);
    let piece = 4 * bar;

    drag_with_super(&mut desk, (390, 100), (200, 300));

    let dragged = lies(&desk);

    let_go(&mut desk);

    assert_eq!(lies(&desk), dragged);
    assert!(dragged.origin.x < 0);

    drag_with_super(&mut desk, (390, 100), (40, 300));
    let_go(&mut desk);

    assert_eq!(lies(&desk).right(), piece);

    drag_with_super(&mut desk, (300, 100), (500, 300));
    let_go(&mut desk);
    drag_with_super(&mut desk, (10, 100), (960, 300));
    let_go(&mut desk);

    assert_eq!(lies(&desk).origin.x, 1000 - piece);
}

#[test]
fn a_window_without_a_bar_of_ours_keeps_a_strip_of_its_top_on_the_screen() {
    let (mut desk, bar) = with_bars();
    let mut program = desk.enter();

    program.opened(&mut desk, 300, 200);

    drag_with_super(&mut desk, (150, 5), (400, 799));
    let_go(&mut desk);

    assert_eq!(lies(&desk).origin.y, 800 - bar);
    assert_eq!(lies(&desk).size.height, 200);
}

#[test]
fn a_window_made_taller_by_its_upper_edge_ends_below_the_panel() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.enter();

    let pane = decorated(&mut desk, &mut program, 300, 200);
    let before = lies(&desk);

    desk.point_at(before.origin.x + 100, before.origin.y + 10);
    desk.press(LEFT);
    pane.toplevel.resize(&program.global(), 0, ResizeEdge::Top);
    desk.talk(&mut program);
    desk.point_at(before.origin.x + 100, 2);
    desk.talk(&mut program);

    let told = *program
        .heard
        .configured
        .last()
        .map(|(_, height, _)| height)
        .unwrap();

    assert_eq!(told, before.bottom() - PANEL - bar);
    assert!(told > 200);
}

fn top_of_the_picture(desk: &Desk) -> i32 {
    let drawn = lies(desk).size;
    let pictures = desk.pictures();

    let picture = pictures.iter().find(|picture| picture.size == drawn);

    picture.unwrap().origin.y
}

#[test]
fn a_window_put_back_glides_there() {
    for style in STYLES.into_iter().filter(|style| *style != Movement::Calm) {
        let (mut desk, _shell, _panel, _) = under_a_panel();
        let mut program = desk.enter();

        desk.shell.moves_as(Motion {
            style,
            ..Motion::default()
        });
        desk.at(std::time::Duration::ZERO);

        let _pane = decorated(&mut desk, &mut program, 300, 200);
        let rest = std::time::Duration::from_secs(2);

        desk.at(std::time::Duration::ZERO);
        desk.at(rest);
        drag_with_super(&mut desk, (150, 150), (400, 40));
        desk.at(rest * 2);
        let_go(&mut desk);
        desk.at(rest * 2);
        desk.at(rest * 2 + std::time::Duration::from_millis(15));

        let on_its_way = top_of_the_picture(&desk);

        desk.at(rest * 4);

        let arrived = lies(&desk).origin.y;

        assert_eq!(top_of_the_picture(&desk), arrived);
        assert!(on_its_way < arrived, "{style:?} {on_its_way} {arrived}");
    }
}

fn tear_off(
    desk: &mut Desk,
    program: &mut Program,
    origin_pane: &Pane,
    (width, height): (i32, i32),
    held: (i32, i32),
    to: (i32, i32),
) -> Pane {
    let (manager, device) = program.clipboard();
    let drags: XdgToplevelDragManagerV1 = program.global();
    let source = manager.create_data_source(&program.handle, ());

    let drag = drags.get_xdg_toplevel_drag(&source, &program.handle, ());
    let base = of_size(desk, 200, 150);

    desk.point_at(base.origin.x + 10, base.origin.y + 10);
    desk.press(LEFT);
    source.offer("text/plain".to_owned());
    source.set_actions(DndAction::Move);
    device.start_drag(Some(&source), &origin_pane.surface, None, 0);
    desk.talk(program);

    let torn = decorated(desk, program, width, height);

    drag.attach(&torn.toplevel, held.0, held.1);
    desk.talk(program);
    desk.point_at(to.0, to.1);
    desk.release(LEFT);
    desk.talk(program);
    torn
}

fn of_size(desk: &Desk, width: i32, height: i32) -> Rect {
    desk.areas()
        .into_iter()
        .rev()
        .find(|area| area.size.width == width && area.size.height == height)
        .unwrap()
}

#[test]
fn a_torn_off_tab_dropped_out_of_reach_comes_back_and_one_in_reach_stays_to_the_dot() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.enter();

    let _pointer = program.seat();
    let base = decorated(&mut desk, &mut program, 200, 150);
    let piece = 4 * bar;

    let _above = tear_off(
        &mut desk,
        &mut program,
        &base,
        (300, 200),
        (150, 100),
        (400, 50),
    );

    assert_eq!(of_size(&desk, 300, 200).origin.y, PANEL + bar);

    let _below = tear_off(
        &mut desk,
        &mut program,
        &base,
        (300, 200),
        (150, -50),
        (400, 799),
    );

    assert_eq!(of_size(&desk, 300, 200).origin.y, 800);

    let _left = tear_off(
        &mut desk,
        &mut program,
        &base,
        (300, 200),
        (280, 100),
        (20, 400),
    );

    assert_eq!(of_size(&desk, 300, 200).right(), piece);

    let _right = tear_off(
        &mut desk,
        &mut program,
        &base,
        (300, 200),
        (20, 100),
        (980, 400),
    );

    assert_eq!(of_size(&desk, 300, 200).origin.x, 1000 - piece);

    let _in_reach = tear_off(
        &mut desk,
        &mut program,
        &base,
        (300, 200),
        (150, 100),
        (500, 400),
    );

    assert_eq!(of_size(&desk, 300, 200), Rect::new(350, 300, 300, 200));
}

#[test]
fn a_torn_off_tab_opened_after_being_let_go_out_of_reach_comes_back() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.enter();

    let _pointer = program.seat();
    let (manager, device) = program.clipboard();
    let drags: XdgToplevelDragManagerV1 = program.global();
    let base = decorated(&mut desk, &mut program, 200, 150);
    let source = manager.create_data_source(&program.handle, ());

    let drag = drags.get_xdg_toplevel_drag(&source, &program.handle, ());
    let lies = of_size(&desk, 200, 150);

    desk.point_at(lies.origin.x + 10, lies.origin.y + 10);
    desk.press(LEFT);
    source.offer("text/plain".to_owned());
    source.set_actions(DndAction::Move);
    device.start_drag(Some(&source), &base.surface, None, 0);
    desk.talk(&mut program);
    desk.point_at(400, 50);
    desk.release(LEFT);
    desk.talk(&mut program);

    let torn = program.pane();
    let _decoration = program
        .global::<ZxdgDecorationManagerV1>()
        .get_toplevel_decoration(&torn.toplevel, &program.handle, ());

    drag.attach(&torn.toplevel, 150, 100);
    desk.talk(&mut program);
    program.show(&torn, 300, 200);
    desk.talk(&mut program);

    assert_eq!(of_size(&desk, 300, 200).origin.y, PANEL + bar);
}

#[test]
fn a_torn_off_tab_dropped_into_another_windows_tabs_is_not_moved() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut gives = desk.enter();
    let mut takes = desk.enter();

    let _pointer = gives.seat();
    let _takes_pointer = takes.seat();
    let (manager, device) = gives.clipboard();
    let _takes_clipboard = takes.clipboard();
    let drags: XdgToplevelDragManagerV1 = gives.global();
    let _target = decorated(&mut desk, &mut takes, 400, 300);
    let base = decorated(&mut desk, &mut gives, 200, 150);
    let source = manager.create_data_source(&gives.handle, ());

    let drag = drags.get_xdg_toplevel_drag(&source, &gives.handle, ());
    let base_area = of_size(&desk, 200, 150);
    let target_area = of_size(&desk, 400, 300);

    desk.point_at(base_area.origin.x + 10, base_area.origin.y + 10);
    desk.press(LEFT);
    source.offer("text/plain".to_owned());
    source.set_actions(DndAction::Move);
    device.start_drag(Some(&source), &base.surface, None, 0);
    desk.talk(&mut gives);

    let torn = decorated(&mut desk, &mut gives, 300, 200);

    drag.attach(&torn.toplevel, 150, target_area.origin.y + 20);
    desk.talk(&mut gives);
    desk.point_at(target_area.origin.x + 10, target_area.origin.y + 10);
    desk.talk(&mut takes);

    let offer = takes.heard.dragged_in.as_ref().unwrap();

    offer.accept(0, Some("text/plain".to_owned()));
    offer.set_actions(DndAction::Move, DndAction::Move);
    desk.talk(&mut takes);

    let before = of_size(&desk, 300, 200);

    assert!(before.origin.y - bar < PANEL);

    desk.release(LEFT);
    desk.talk(&mut gives);
    desk.talk(&mut takes);

    assert_eq!(of_size(&desk, 300, 200), before);

    let front = desk.shell.desktop.lowest_first().last().unwrap();

    assert_eq!(
        (front.floating.size.width, front.floating.size.height - bar),
        (300, 200)
    );
}

#[test]
fn a_torn_off_tab_dragged_by_a_finger_is_put_back_once_the_finger_is_lifted() {
    let (mut desk, _shell, _panel, bar) = under_a_panel();
    let mut program = desk.is_touchable();

    let _pointer = program.seat();
    let _touch = program.touch();
    let (manager, device) = program.clipboard();
    let drags: XdgToplevelDragManagerV1 = program.global();
    let base = decorated(&mut desk, &mut program, 200, 150);
    let source = manager.create_data_source(&program.handle, ());

    let drag = drags.get_xdg_toplevel_drag(&source, &program.handle, ());
    let base_area = of_size(&desk, 200, 150);

    desk.lands(2, (base_area.origin.x + 10, base_area.origin.y + 10));
    desk.slides(2, (base_area.origin.x + 20, base_area.origin.y + 20));
    source.offer("text/plain".to_owned());
    source.set_actions(DndAction::Move);
    device.start_drag(Some(&source), &base.surface, None, 0);
    desk.talk(&mut program);

    let torn = decorated(&mut desk, &mut program, 300, 200);

    drag.attach(&torn.toplevel, 150, 100);
    desk.talk(&mut program);
    desk.slides(2, (400, 50));

    assert!(of_size(&desk, 300, 200).origin.y - bar < PANEL);

    desk.lifts(2);
    desk.talk(&mut program);

    assert_eq!(of_size(&desk, 300, 200).origin.y, PANEL + bar);
}
