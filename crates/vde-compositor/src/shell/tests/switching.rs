use std::{
    fs::File,
    os::{fd::AsFd, unix::fs::FileExt},
    time::Duration,
};

use vde_core::{Edge, Rect, Size};
use vde_input::Input;
use vde_protocol::{
    client::{
        vde_shell_surface_v1::VdeShellSurfaceV1,
        vde_shell_v1::VdeShellV1,
        vde_switching_v1::{self, VdeSwitchingV1},
    },
    x11::client::vde_x11_window_v1::Manner,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::WlOutput,
        wl_shm::{Format, WlShm},
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::{
    dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1,
    toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
};

use super::{
    Desk, Heard, LEFT, LETTER, PIXEL, Pane, Program, Typed,
    parts::{PART, Part},
    watcher::watching,
    x11::Old,
};
use crate::shell::Stride;

const MIDDLE: u16 = 0x112;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SwitchedIcon {
    Window(String),
    Name(String),
    Pixels {
        size: Size,
        first: [u8; 4],
        is_a_last_resort: bool,
    },
    Begins,
}

impl Dispatch<VdeSwitchingV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeSwitchingV1,
        event: vde_switching_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_switching_v1::Event::Window { title, .. } => {
                heard.switched.push(title.clone());
                heard.switched_icons.push(SwitchedIcon::Window(title));
            }

            vde_switching_v1::Event::IconName { name } => {
                heard.switched_icons.push(SwitchedIcon::Name(name));
            }

            vde_switching_v1::Event::Icon {
                width,
                height,
                pixels,
                is_a_last_resort,
            } => {
                let mut first = [0; 4];

                File::from(pixels).read_exact_at(&mut first, 0).unwrap();
                heard.switched_icons.push(SwitchedIcon::Pixels {
                    size: Size { width, height },
                    first,
                    is_a_last_resort: is_a_last_resort != 0,
                });
            }

            vde_switching_v1::Event::Begins { .. } => {
                heard.switched.push("begins".to_owned());
                heard.switched_icons.push(SwitchedIcon::Begins);
            }

            vde_switching_v1::Event::Chosen { window } => {
                heard.switched.push(window.to_string());
            }

            vde_switching_v1::Event::Ends => heard.switched.push("ends".to_owned()),
            _ => {}
        }
    }
}

fn names(panel: &Program) -> Vec<String> {
    panel
        .told()
        .into_iter()
        .filter(|(_, state)| *state == vde_protocol::client::vde_window_v1::State::Active)
        .map(|(name, _)| name.to_owned())
        .collect()
}

impl Desk {
    pub fn active(&mut self, panel: &mut Program) -> Vec<String> {
        self.talk(panel);
        names(panel)
    }

    fn strike_a_letter(&mut self) {
        for is_pressed in [true, false] {
            self.shell.hear(
                Input::Key {
                    code: LETTER,
                    is_pressed,
                },
                Duration::ZERO,
            );
        }
    }
}

#[test]
fn windows_are_gone_through_from_the_one_used_last_and_only_the_taken_one_comes_forward() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    desk.shell.switch_windows(false);
    desk.shell.switch_windows(false);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["First"]);

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.switch_windows(true);
    desk.shell.stop_switching(false);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.switch_windows(true);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["Second"]);
}

#[test]
fn a_minimized_window_stays_put_away_until_it_is_taken() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let first = program.named(&mut desk, "First");
    let _second = program.named(&mut desk, "Second");

    first.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(false);

    assert_eq!(desk.active(&mut panel), ["Second"]);
    assert_eq!(desk.areas().len(), 1);

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["First"]);
    assert_eq!(desk.areas().len(), 2);
}

#[test]
fn nobody_is_typed_into_until_a_window_is_taken() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();
    desk.talk(&mut program);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));

    desk.shell.switch_windows(false);
    desk.strike_a_letter();
    desk.talk(&mut program);

    assert_eq!(program.heard.typed.last(), Some(&Typed::Leave));

    desk.shell.stop_switching(true);
    desk.talk(&mut program);

    assert!(program.heard.typed.contains(&Typed::Enter));
    assert_ne!(program.heard.typed.last(), Some(&Typed::Leave));
}

#[test]
fn switching_without_windows_does_nothing() {
    let mut desk = Desk::new();

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.shell.close_the_focused();

    assert!(desk.areas().is_empty());
}

#[test]
fn the_pointer_chooses_once_it_moved_since_the_list_is_there() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));
    let switching = part.global::<VdeShellV1>().get_switching(&part.handle, ());

    desk.talk(&mut part);
    desk.point_at(40, 40);
    desk.shell.switch_windows(false);
    switching.choose(2);
    desk.talk(&mut part);
    desk.point_at(60, 40);
    switching.choose(2);
    switching.choose(9);
    desk.talk(&mut part);

    assert_eq!(part.heard.switched[3..], ["begins", "1", "2"]);
}

#[test]
fn a_part_hears_what_there_is_to_switch_to_and_what_is_chosen() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));

    part.global::<VdeShellV1>().get_switching(&part.handle, ());
    desk.talk(&mut part);
    desk.shell.switch_windows(false);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.shell.stop_switching(true);
    desk.talk(&mut part);

    assert_eq!(
        part.heard.switched,
        ["Second", "First", "begins", "1", "0", "ends"]
    );
}

#[test]
fn windows_are_seen_in_the_list_as_large_as_fits_and_leave_it_with_the_list() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));
    let switching = part.global::<VdeShellV1>().get_switching(&part.handle, ());

    desk.talk(&mut part);
    desk.shell.switch_windows(false);

    let before = desk.areas().len();
    let list = part.shown_part(&mut desk, listed);

    switching.show(1, 50, 40, 200, 100);
    desk.talk(&mut part);

    let areas = desk.areas();
    let (list_lies, seen) = (areas[before], areas[before + 1]);

    assert_eq!(areas.len(), before + 2);
    assert!(seen.size.width <= 200 && seen.size.height <= 100);
    assert!(seen.size.width == 200 || seen.size.height == 100);
    assert!(seen.origin.x >= list_lies.origin.x + 50);
    assert!(seen.origin.y >= list_lies.origin.y + 40);

    desk.shell.stop_switching(true);
    list.raw.destroy();
    desk.talk(&mut part);

    assert_eq!(desk.areas().len(), before);
}

pub fn listed(
    shell: &VdeShellV1,
    surface: &WlSurface,
    _: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_list(surface, None, handle, ())
}

struct Listing {
    desk: Desk,
    program: Program,
    part: Program,
    switching: VdeSwitchingV1,
    panes: Vec<Pane>,
}

impl Listing {
    fn of(names: &[&str]) -> Self {
        let mut desk = Desk::new();

        let mut program = desk.enter();
        let mut part = desk.let_in(PART);

        let panes = names
            .iter()
            .map(|name| program.named(&mut desk, name))
            .collect();
        let switching = part.global::<VdeShellV1>().get_switching(&part.handle, ());

        desk.talk(&mut part);
        desk.shell.switch_windows(false);
        desk.talk(&mut part);
        part.heard.switched.clear();

        Self {
            desk,
            program,
            part,
            switching,
            panes,
        }
    }

    fn is_shown_in_rows_of(&mut self, in_a_row: u32, count: u32) -> Part {
        let list = self.part.part(listed);

        self.desk.talk(&mut self.part);

        let (serial, ..) = *self.part.heard.told_sizes.last().unwrap();

        self.part.show_part(&list, serial, (90, 60));
        self.desk.talk(&mut self.part);

        for at in 0..count {
            let (column, row) = ((at % in_a_row) as i32, (at / in_a_row) as i32);

            self.switching.show(at, column * 30, row * 30, 20, 20);
        }

        self.desk.talk(&mut self.part);
        list
    }

    fn told(&mut self) -> Vec<String> {
        self.desk.talk(&mut self.part);
        std::mem::take(&mut self.part.heard.switched)
    }
}

#[test]
fn the_arrows_go_along_the_rows_of_the_list_and_between_them() {
    let mut listing = Listing::of(&["1", "2", "3", "4", "5"]);

    let _list = listing.is_shown_in_rows_of(3, 5);

    listing.told();

    for edge in [
        Edge::Bottom,
        Edge::Bottom,
        Edge::Right,
        Edge::Left,
        Edge::Top,
        Edge::Left,
    ] {
        listing.desk.shell.stride(Stride::Toward(edge));
    }

    assert_eq!(listing.told(), ["4", "0", "4", "1", "0"]);
}

#[test]
fn a_key_that_stays_held_goes_on_through_the_list_until_it_is_let_go() {
    let mut listing = Listing::of(&["1", "2", "3", "4", "5"]);
    let forwards = Stride::Along {
        is_backwards: false,
    };
    let at = Duration::from_millis;

    listing.desk.shell.time_is(at(0));
    listing.desk.shell.strides_on_while_held(forwards);

    let first = listing.desk.shell.strides_again_at().unwrap();

    listing.desk.shell.time_is(first - at(1));

    assert!(listing.told().is_empty());

    listing.desk.shell.time_is(first);
    listing.desk.shell.time_is(first + at(1000));

    assert_eq!(listing.told(), ["2", "3"]);

    listing.desk.hear(Input::Key {
        code: LETTER,
        is_pressed: false,
    });
    listing.desk.shell.time_is(first + at(9000));

    assert!(listing.told().is_empty());
}

#[test]
fn the_wheel_goes_through_the_list_and_not_through_the_window_below() {
    let mut listing = Listing::of(&["1", "2", "3", "4"]);

    listing.desk.turn_the_wheel(120);
    listing.desk.turn_the_wheel(60);
    listing.desk.turn_the_wheel(60);
    listing.desk.turn_the_wheel(-120);

    assert_eq!(listing.told(), ["2", "3", "2"]);
}

#[test]
fn a_window_that_closes_leaves_the_list_and_what_was_chosen_stays_chosen() {
    let mut listing = Listing::of(&["1", "2", "3", "4"]);

    listing.desk.shell.switch_windows(false);
    listing.told();
    listing.panes.remove(3).toplevel.destroy();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.told(), ["3", "2", "1", "begins", "1"]);

    listing.panes.remove(1).toplevel.destroy();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.told(), ["3", "1", "begins", "1"]);

    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "1");
}

#[test]
fn the_list_goes_with_its_last_window() {
    let mut listing = Listing::of(&["1"]);

    listing.panes.remove(0).toplevel.destroy();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.told(), ["ends"]);
    assert!(!listing.desk.shell.is_switching());
}

#[test]
fn a_window_that_opens_meanwhile_is_last_in_the_list_and_first_afterwards() {
    let mut listing = Listing::of(&["1", "2"]);

    let _third = listing.program.named(&mut listing.desk, "3");

    assert_eq!(listing.told(), ["2", "1", "3", "begins", "1"]);

    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "1");

    listing.desk.shell.switch_windows(false);
    listing.told();
    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "3");
}

#[test]
fn only_the_windows_of_the_program_that_is_used_are_gone_through() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _first = program.named(&mut desk, "First");
    let other = program.named(&mut desk, "Other");

    other.toplevel.set_app_id("another".to_owned());
    desk.talk(&mut program);

    let _second = program.named(&mut desk, "Second");

    desk.shell.switch_windows_of_the_program(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "First");

    desk.shell.switch_windows_of_the_program(false);
    desk.shell.switch_windows_of_the_program(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "First");
}

#[test]
fn a_click_takes_what_lies_below_the_pointer_even_if_it_never_moved() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    listing.desk.point_at(500, 400);
    listing.desk.shell.stop_switching(false);
    listing.desk.shell.switch_windows(false);

    let _list = listing.is_shown_in_rows_of(3, 3);

    listing.switching.choose(2);
    listing.desk.talk(&mut listing.part);
    listing.desk.press(LEFT);
    listing.desk.release(LEFT);

    assert_eq!(listing.desk.focused(), "1");
}

#[test]
fn a_click_beside_the_list_closes_it_and_reaches_no_window() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let _list = listing.is_shown_in_rows_of(3, 3);
    let below = listing.desk.areas()[0];

    listing
        .desk
        .point_at(below.origin.x + 2, below.origin.y + 2);
    listing.desk.press(LEFT);
    listing.desk.release(LEFT);

    assert!(!listing.desk.shell.is_switching());
    assert_eq!(listing.desk.focused(), "3");
}

#[test]
fn the_middle_button_and_delete_close_a_window_out_of_the_list() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let _list = listing.is_shown_in_rows_of(3, 3);

    listing.desk.point_at(500, 400);
    listing.switching.choose(2);
    listing.desk.talk(&mut listing.part);
    listing.desk.press(MIDDLE);
    listing.desk.release(MIDDLE);
    listing.desk.shell.close_the_switched();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.program.heard.closed, 2);
    assert!(listing.desk.shell.is_switching());
}

#[test]
fn a_window_sent_behind_gives_way_to_the_one_below_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    desk.shell.send_the_focused_behind();

    assert_eq!(desk.focused(), "Second");

    desk.shell.send_the_focused_behind();

    assert_eq!(desk.focused(), "First");
}

#[test]
fn a_window_that_waits_for_its_dialog_is_passed_over_for_the_next_one() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _other = program.named(&mut desk, "Other");
    let page = program.named(&mut desk, "Page");
    let dialog = program.pane();
    let asks =
        program
            .global::<XdgWmDialogV1>()
            .get_xdg_dialog(&dialog.toplevel, &program.handle, ());

    asks.set_modal();
    dialog.toplevel.set_title("Dialog".to_owned());
    dialog.toplevel.set_parent(Some(&page.toplevel));
    desk.talk(&mut program);
    program.show(&dialog, 50, 50);
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "Other");

    page.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "Dialog");
    assert_eq!(desk.areas().len(), 3);
}

fn icon_buffer(program: &Program, side: i32, pixel: [u8; 4]) -> WlBuffer {
    let stride = side * 4;
    let bytes = pixel.repeat((side * side) as usize);
    let memory = File::from(Program::memory(bytes.len()));

    memory.write_all_at(&bytes, 0).unwrap();

    let shm: WlShm = program.global();
    let pool = shm.create_pool(memory.as_fd(), bytes.len() as i32, &program.handle, ());
    let buffer = pool.create_buffer(0, side, side, stride, Format::Argb8888, &program.handle, ());

    pool.destroy();
    buffer
}

#[test]
fn the_list_tells_each_windows_own_icon_and_nothing_for_one_without() {
    let mut old = Old::on(Desk::new());

    let mut program = old.desk.enter();
    let mut part = old.desk.let_in(PART);
    let manager: XdgToplevelIconManagerV1 = program.global();

    let _plain = program.named(&mut old.desk, "Plain");

    let named = program.named(&mut old.desk, "Named");
    let by_name = manager.create_icon(&program.handle, ());

    by_name.set_name("document-edit".to_owned());
    manager.set_icon(&named.toplevel, Some(&by_name));
    by_name.destroy();
    named.surface.commit();
    old.desk.talk(&mut program);

    let pictured = program.named(&mut old.desk, "Pictured");
    let by_pixels = manager.create_icon(&program.handle, ());
    let buffer = icon_buffer(&program, 32, [10, 20, 30, 255]);

    by_pixels.add_buffer(&buffer, 1);
    manager.set_icon(&pictured.toplevel, Some(&by_pixels));
    by_pixels.destroy();
    buffer.destroy();
    pictured.surface.commit();
    old.desk.talk(&mut program);

    let (x11, _surface) = old.opened(Rect::new(100, 100, 300, 200), Manner::empty());
    let pixels = Program::memory((32 * 32 * 4) as usize);

    x11.title("X11".to_owned());
    x11.icon(32, pixels.as_fd());
    x11.done();
    old.talk();

    part.global::<VdeShellV1>().get_switching(&part.handle, ());
    old.desk.talk(&mut part);
    old.desk.shell.switch_windows(false);
    old.desk.talk(&mut part);

    assert_eq!(
        part.heard.switched_icons,
        [
            SwitchedIcon::Window("X11".to_owned()),
            SwitchedIcon::Pixels {
                size: Size {
                    width: 32,
                    height: 32,
                },
                first: PIXEL,
                is_a_last_resort: true,
            },
            SwitchedIcon::Window("Pictured".to_owned()),
            SwitchedIcon::Pixels {
                size: Size {
                    width: 32,
                    height: 32,
                },
                first: [10, 20, 30, 255],
                is_a_last_resort: false,
            },
            SwitchedIcon::Window("Named".to_owned()),
            SwitchedIcon::Name("document-edit".to_owned()),
            SwitchedIcon::Window("Plain".to_owned()),
            SwitchedIcon::Begins,
        ]
    );
}

#[test]
fn an_icon_that_changes_while_the_list_is_open_is_told_anew() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);
    let manager: XdgToplevelIconManagerV1 = program.global();

    let first = program.named(&mut desk, "First");
    let _second = program.named(&mut desk, "Second");

    part.global::<VdeShellV1>().get_switching(&part.handle, ());
    desk.talk(&mut part);
    desk.shell.switch_windows(false);
    desk.talk(&mut part);
    part.heard.switched_icons.clear();

    let icon = manager.create_icon(&program.handle, ());

    icon.set_name("mail-unread".to_owned());
    manager.set_icon(&first.toplevel, Some(&icon));
    icon.destroy();
    first.surface.commit();
    desk.talk(&mut program);
    desk.talk(&mut part);

    assert_eq!(
        part.heard.switched_icons,
        [
            SwitchedIcon::Window("Second".to_owned()),
            SwitchedIcon::Window("First".to_owned()),
            SwitchedIcon::Name("mail-unread".to_owned()),
            SwitchedIcon::Begins,
        ]
    );

    part.heard.switched_icons.clear();
    manager.set_icon(&first.toplevel, None);
    first.surface.commit();
    desk.talk(&mut program);
    desk.talk(&mut part);

    assert_eq!(
        part.heard.switched_icons,
        [
            SwitchedIcon::Window("Second".to_owned()),
            SwitchedIcon::Window("First".to_owned()),
            SwitchedIcon::Begins,
        ]
    );
}
