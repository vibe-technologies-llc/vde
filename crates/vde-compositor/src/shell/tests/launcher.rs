use std::{os::fd::AsFd, time::Duration};

use vde_core::{Rect, Size};
use vde_input::Input;
use vde_protocol::client::{
    vde_copies_v1::{self, VdeCopiesV1},
    vde_launcher_v1::{self, VdeLauncherV1},
    vde_shell_v1::{Pasting, VdeShellV1, Way},
};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1;

use super::{
    super::sandbox::Guest,
    BUTTON, Desk, Heard, LETTER, MENU, Program, SHIFT, TEXT, Typed,
    clipboard::read,
    parts::{PART, bottom_panel, overlay, panel},
};

impl Dispatch<VdeLauncherV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeLauncherV1,
        event: vde_launcher_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_launcher_v1::Event::Asked { screen } => {
                heard.asked += 1;
                heard.asked_on = screen;
            }

            vde_launcher_v1::Event::Over { app_id } => {
                heard.asked_over = app_id;
                heard.caret_at = None;
                heard.window_at = None;
            }

            vde_launcher_v1::Event::Caret {
                x,
                y,
                width,
                height,
            } => heard.caret_at = Some(Rect::new(x, y, width, height)),

            vde_launcher_v1::Event::Window {
                x,
                y,
                width,
                height,
            } => heard.window_at = Some(Rect::new(x, y, width, height)),
            vde_launcher_v1::Event::Pointed { x, y } => heard.asked_at = (x, y),
            _ => {}
        }
    }
}

impl Dispatch<VdeCopiesV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeCopiesV1,
        event: vde_copies_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_copies_v1::Event::MadeIn { app_id } = event {
            heard.made_in.push(app_id);
        }
    }
}

fn launcher(desk: &mut Desk) -> Program {
    launcher_by(desk, Way::Search)
}

pub fn launcher_by(desk: &mut Desk, way: Way) -> Program {
    let mut launcher = desk.let_in(PART);

    launcher
        .global::<VdeShellV1>()
        .get_launcher(way, &launcher.handle, ());
    desk.talk(&mut launcher);
    launcher
}

#[test]
fn a_launcher_is_asked_once_until_it_came_and_closed_when_it_is_asked_for_again() {
    let mut desk = Desk::new();

    let mut launcher = launcher(&mut desk);

    desk.shell.open_the_launcher();
    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    assert_eq!(launcher.heard.asked, 1);
    assert_eq!(launcher.heard.asked_on, "DP-1");

    let part = launcher.shown_part(&mut desk, overlay);

    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    assert_eq!((launcher.heard.asked, launcher.heard.closed), (1, 1));
    assert!(desk.areas().is_empty());

    part.raw.destroy();
    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    assert_eq!(launcher.heard.asked, 2);
}

#[test]
fn what_is_asked_for_while_something_else_is_open_takes_its_place_at_once() {
    let mut desk = Desk::new();

    let mut search = launcher(&mut desk);
    let mut picker = launcher_by(&mut desk, Way::Emoji);

    desk.shell.pick_an_emoji();
    desk.talk(&mut picker);

    let _picker = picker.shown_part(&mut desk, overlay);

    desk.shell.search();
    desk.talk(&mut search);
    desk.talk(&mut picker);

    assert_eq!((picker.heard.asked, picker.heard.closed), (1, 1));
    assert_eq!(search.heard.asked, 1);

    let _search = search.shown_part(&mut desk, overlay);

    desk.shell.search();
    desk.talk(&mut search);

    assert_eq!((search.heard.asked, search.heard.closed), (1, 1));
}

#[test]
fn the_search_takes_the_place_of_a_leaf_that_the_panel_opened_by_itself() {
    let mut desk = Desk::new();

    let mut search = launcher(&mut desk);

    desk.shell.search();
    desk.talk(&mut search);

    let shown = search.shown_part(&mut desk, overlay);

    shown.raw.destroy();
    desk.talk(&mut search);

    let mut panel = desk.let_in(PART);

    let _leaf = panel.shown_part(&mut desk, overlay);

    desk.shell.search();
    desk.talk(&mut panel);
    desk.talk(&mut search);

    assert_eq!((panel.heard.closed, search.heard.asked), (1, 2));
}

pub fn typed(program: &Program) -> Vec<(u32, bool)> {
    program
        .heard
        .typed
        .iter()
        .filter_map(|typed| match typed {
            Typed::Key { code, is_pressed } => Some((*code, *is_pressed)),
            _ => None,
        })
        .collect()
}

impl Desk {
    pub fn key(&mut self, code: u16, is_pressed: bool, second: u64) {
        self.shell
            .hear(Input::Key { code, is_pressed }, Duration::from_secs(second));
    }
}

#[test]
fn what_is_typed_before_the_launcher_came_is_typed_into_it_and_nowhere_else() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut launcher = launcher(&mut desk);

    let _keys = (program.seat(), launcher.seat());

    desk.talk(&mut program);

    let _pane = program.opened(&mut desk, 100, 100);

    desk.key(SHIFT, true, 0);
    desk.shell.open_the_launcher();
    desk.key(SHIFT, false, 0);
    desk.key(LETTER, true, 1);
    desk.key(LETTER, false, 1);
    desk.talk(&mut program);

    assert_eq!(typed(&program), [(SHIFT.into(), true)]);

    let _part = launcher.shown_part(&mut desk, overlay);

    desk.talk(&mut program);

    assert_eq!(typed(&program), [(SHIFT.into(), true)]);
    assert_eq!(
        typed(&launcher),
        [
            (SHIFT.into(), false),
            (LETTER.into(), true),
            (LETTER.into(), false)
        ]
    );
}

#[test]
fn what_was_typed_for_a_launcher_that_never_comes_is_lost_and_keys_work_again() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut launcher = launcher(&mut desk);

    let _keys = program.seat();

    desk.talk(&mut program);

    let _pane = program.opened(&mut desk, 100, 100);

    desk.key(SHIFT, true, 0);
    desk.shell.open_the_launcher();
    desk.key(SHIFT, false, 1);
    desk.key(LETTER, true, 1);
    desk.key(LETTER, false, 1);
    desk.key(LETTER, true, 5);
    desk.talk(&mut program);

    assert_eq!(
        typed(&program),
        [
            (SHIFT.into(), true),
            (SHIFT.into(), false),
            (LETTER.into(), true)
        ]
    );

    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    assert_eq!(launcher.heard.asked, 2);
}

#[test]
fn what_was_chosen_is_pasted_into_the_window_below_once_the_launcher_is_gone() {
    const CONTROL: u32 = 29;
    const V: u32 = 47;

    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut launcher = launcher(&mut desk);

    let _keys = (program.seat(), launcher.seat());

    desk.talk(&mut program);

    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_app_id("org.kde.konsole".to_owned());
    desk.talk(&mut program);
    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    assert_eq!(launcher.heard.asked_over, "org.kde.konsole");

    let part = launcher.shown_part(&mut desk, overlay);

    launcher
        .global::<VdeShellV1>()
        .paste(Pasting::AsInATerminal);
    desk.talk(&mut launcher);
    desk.talk(&mut program);

    assert_eq!(typed(&program), []);

    part.raw.destroy();
    desk.talk(&mut launcher);
    desk.talk(&mut program);

    assert_eq!(typed(&program), []);

    program.answers(&mut desk);

    let struck = [
        (CONTROL, true),
        (SHIFT.into(), true),
        (V, true),
        (V, false),
        (SHIFT.into(), false),
        (CONTROL, false),
    ];

    assert_eq!(typed(&program), struck);
    assert_eq!(typed(&launcher), []);

    launcher.global::<VdeShellV1>().paste(Pasting::Usual);
    desk.talk(&mut launcher);
    desk.talk(&mut program);
    program.answers(&mut desk);

    let struck = [(CONTROL, true), (V, true), (V, false), (CONTROL, false)];

    assert_eq!(typed(&program)[6..], struck);
}

#[test]
fn a_program_without_a_field_is_lent_what_is_inserted_and_has_back_what_was_copied() {
    const CONTROL: u32 = 29;
    const V: u32 = 47;
    const PLAIN: &str = "text/plain;charset=utf-8";

    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut picker = launcher_by(&mut desk, Way::Emoji);

    let _keys = (program.seat(), picker.seat());
    let (manager, device) = program.clipboard();

    desk.talk(&mut program);

    let _pane = program.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&program.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut program);

    let part = picker.shown_part(&mut desk, overlay);

    picker
        .global::<VdeShellV1>()
        .insert("🎉".to_owned(), Pasting::Usual);
    desk.talk(&mut picker);
    part.raw.destroy();
    desk.talk(&mut picker);
    program.heard.offered.clear();
    desk.talk(&mut program);
    program.heard.offered.clear();
    program.answers(&mut desk);

    assert_eq!(
        typed(&program),
        [(CONTROL, true), (V, true), (V, false), (CONTROL, false)]
    );
    assert!(program.heard.offered.iter().any(|kind| kind == PLAIN));

    let offer = program.heard.copied.clone().unwrap();
    let (from, to) = std::io::pipe().unwrap();

    offer.receive(PLAIN.to_owned(), to.as_fd());
    desk.talk(&mut program);
    drop(to);

    assert_eq!(read(from), "🎉");

    program.heard.offered.clear();
    desk.shell.time_is(Duration::from_millis(200));
    desk.talk(&mut program);

    assert!(program.heard.offered.is_empty());

    desk.shell.time_is(Duration::from_millis(400));
    desk.talk(&mut program);

    assert_eq!(program.heard.offered, [TEXT]);
    assert!(!program.heard.is_cancelled);
}

#[test]
fn what_is_copied_while_something_is_lent_is_what_is_pasted_from_then_on() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (manager, device) = program.clipboard();

    let _pane = program.opened(&mut desk, 100, 100);

    desk.shell.lend_as_if_copied("🎉".into());
    desk.talk(&mut program);

    let source = manager.create_data_source(&program.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    program.heard.offered.clear();
    desk.talk(&mut program);

    assert_eq!(program.heard.offered, [TEXT]);

    desk.shell.time_is(Duration::from_secs(9));
    desk.talk(&mut program);

    assert_eq!(program.heard.offered, [TEXT]);
}

#[test]
fn nothing_is_pasted_into_a_window_that_is_typed_into_much_later() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut launcher = launcher(&mut desk);

    let _keys = (program.seat(), launcher.seat());

    desk.talk(&mut program);

    let _pane = program.opened(&mut desk, 100, 100);
    let part = launcher.shown_part(&mut desk, overlay);

    launcher.global::<VdeShellV1>().paste(Pasting::Usual);
    desk.talk(&mut launcher);
    desk.shell.time_is(Duration::from_secs(5));
    part.raw.destroy();
    desk.talk(&mut launcher);
    desk.talk(&mut program);
    program.answers(&mut desk);

    assert_eq!(typed(&program), []);
}

#[test]
fn a_launcher_is_told_where_the_pointer_is_beside_the_panels() {
    let mut desk = Desk::new();

    let mut launcher = launcher(&mut desk);

    let _panel = launcher.shown_part(&mut desk, bottom_panel);
    let free = desk.shell.free_in_use();
    let (left, top) = (free.origin.x, free.origin.y);
    let Size { width, height } = free.size;

    for ((x, y), told) in [
        ((left + 30, top + 20), (30, 20)),
        ((left + width - 1, top + height + 5), (width - 1, height)),
    ] {
        desk.point_at(x, y);
        desk.shell.open_the_launcher();
        desk.talk(&mut launcher);

        assert_eq!(launcher.heard.asked_at, told);

        desk.shell.forget_what_was_typed_ahead();
    }
}

#[test]
fn a_launcher_is_told_where_the_window_typed_into_lies_beside_the_panels() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut launcher = launcher(&mut desk);

    let _panel = launcher.shown_part(&mut desk, bottom_panel);
    let free = desk.shell.free_in_use().origin;

    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    assert_eq!(launcher.heard.window_at, None);

    desk.shell.forget_what_was_typed_ahead();

    let _pane = program.opened(&mut desk, 300, 200);
    let window = desk.shell.desktop.focused().unwrap();
    let lies = desk.shell.area_of_window(window);

    desk.shell.open_the_launcher();
    desk.talk(&mut launcher);

    let told = launcher.heard.window_at.unwrap();

    assert_eq!(told.size, lies.size);
    assert_eq!(
        (told.origin.x + free.x, told.origin.y + free.y),
        (lies.origin.x, lies.origin.y)
    );
}

#[test]
fn another_part_may_ask_for_the_launcher() {
    let mut desk = Desk::new();

    let mut launcher = launcher(&mut desk);
    let mut panel = desk.let_in(PART);

    panel.global::<VdeShellV1>().open_launcher(Way::Search);
    desk.talk(&mut panel);
    desk.talk(&mut launcher);

    assert_eq!(launcher.heard.asked, 1);
}

#[test]
fn nothing_happens_while_there_is_no_launcher_and_the_next_one_is_asked_anew() {
    let mut desk = Desk::new();

    desk.shell.open_the_launcher();

    let mut first = launcher(&mut desk);

    desk.shell.open_the_launcher();
    desk.talk(&mut first);
    drop(first);

    let mut second = launcher(&mut desk);

    desk.shell.open_the_launcher();
    desk.talk(&mut second);

    assert_eq!(second.heard.asked, 1);
}

#[test]
fn a_menu_is_asked_where_the_person_prefers_it_and_the_search_where_there_is_none() {
    let mut desk = Desk::new();

    let mut search = launcher(&mut desk);

    desk.shell
        .choose_programs_by(vde_protocol::server::vde_shell_v1::Way::Menu);
    desk.shell.open_the_launcher();
    desk.talk(&mut search);

    assert_eq!(search.heard.asked, 1);

    let mut menu = launcher_by(&mut desk, Way::Menu);

    desk.shell.open_the_launcher();
    desk.talk(&mut menu);
    desk.talk(&mut search);

    assert_eq!((menu.heard.asked, search.heard.asked), (1, 1));
}

#[test]
fn a_menu_of_a_panel_is_typed_into_from_before_it_came_and_closed_when_asked_for_again() {
    let mut desk = Desk::new();

    let mut shell = launcher(&mut desk);

    let _keys = shell.seat();
    let part = shell.shown_part(&mut desk, panel);
    let positioner = shell.positioner(BUTTON, MENU);

    desk.shell.open_the_launcher();
    desk.key(LETTER, true, 1);
    desk.key(LETTER, false, 1);

    let menu = shell.menu_of_a_part(&part.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);
    desk.talk(&mut shell);

    assert_eq!(
        typed(&shell),
        [(LETTER.into(), true), (LETTER.into(), false)]
    );
    assert_eq!(shell.heard.asked, 1);

    desk.shell.open_the_launcher();
    desk.talk(&mut shell);

    assert_eq!(shell.heard.asked, 1);

    desk.shell.open_the_launcher();
    desk.talk(&mut shell);

    assert_eq!(shell.heard.asked, 2);
}

#[test]
fn the_panel_alone_decides_whether_its_menu_opens_or_closes_however_it_was_opened() {
    let mut desk = Desk::new();

    let mut shell = launcher_by(&mut desk, Way::Menu);

    let _keys = shell.seat();
    let part = shell.shown_part(&mut desk, panel);
    let positioner = shell.positioner(BUTTON, MENU);

    let menu = shell.menu_of_a_part(&part.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);
    desk.shell.open_the_launcher();
    desk.talk(&mut shell);

    assert_eq!(shell.heard.asked, 1);
    assert!(desk.shell.what_is_open_of_parts().is_some());

    desk.shell.open_the_launcher();
    desk.shell.open_the_launcher();
    desk.talk(&mut shell);

    assert_eq!(shell.heard.asked, 3);
}

#[test]
fn super_held_since_what_was_copied_was_asked_for_walks_it_until_it_is_let_go_of() {
    const SUPER: u16 = 125;

    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut copied = launcher_by(&mut desk, Way::Copied);
    let _keys = program.seat();
    let _pane = program.opened(&mut desk, 100, 100);

    desk.key(SUPER, true, 0);

    assert!(!desk.shell.walks_what_was_copied());

    desk.shell.show_what_was_copied();

    assert!(desk.shell.walks_what_was_copied());

    let _part = copied.shown_part(&mut desk, overlay);

    assert!(desk.shell.walks_what_was_copied());

    desk.key(SUPER, false, 1);
    desk.key(SUPER, true, 2);

    assert!(!desk.shell.walks_what_was_copied());

    desk.shell.show_what_was_copied();
    desk.talk(&mut copied);

    assert_eq!((copied.heard.asked, copied.heard.closed), (1, 1));
}

#[test]
fn what_was_copied_is_not_walked_where_super_was_not_held() {
    let mut desk = Desk::new();

    let mut copied = launcher_by(&mut desk, Way::Copied);

    desk.shell.show_what_was_copied();
    desk.talk(&mut copied);

    assert_eq!(copied.heard.asked, 1);
    assert!(!desk.shell.walks_what_was_copied());
}

#[test]
fn a_part_is_told_in_which_program_what_is_copied_was_copied() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut keeps = desk.let_in(PART);

    keeps.global::<VdeShellV1>().get_copies(&keeps.handle, ());
    desk.talk(&mut keeps);

    let (manager, device) = program.clipboard();
    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_app_id("org.kde.konsole".to_owned());
    desk.talk(&mut program);

    let source = manager.create_data_source(&program.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut program);
    desk.talk(&mut keeps);

    assert_eq!(keeps.heard.made_in, ["org.kde.konsole"]);
}

#[test]
fn what_one_of_our_own_copies_without_a_window_is_said_to_come_from_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut keeps = desk.let_in(PART);
    let mut helper = desk.let_in(Guest::Helper);

    keeps.global::<VdeShellV1>().get_copies(&keeps.handle, ());
    desk.talk(&mut keeps);

    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_app_id("org.kde.konsole".to_owned());
    desk.talk(&mut program);

    let manager: ExtDataControlManagerV1 = helper.global();
    let device = manager.get_data_device(&helper.global(), &helper.handle, ());
    let source = manager.create_data_source(&helper.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source));
    desk.talk(&mut helper);
    desk.talk(&mut keeps);

    let own = std::env::current_exe().unwrap();

    assert_eq!(
        keeps.heard.made_in,
        [own.file_name().unwrap().to_str().unwrap()]
    );
}
