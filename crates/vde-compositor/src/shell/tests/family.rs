use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_compositor::WlCompositor,
};
use wayland_protocols::xdg::{
    dialog::v1::client::{xdg_dialog_v1::XdgDialogV1, xdg_wm_dialog_v1::XdgWmDialogV1},
    foreign::zv2::client::{
        zxdg_exported_v2::{self, ZxdgExportedV2},
        zxdg_exporter_v2::ZxdgExporterV2,
        zxdg_imported_v2::{self, ZxdgImportedV2},
        zxdg_importer_v2::ZxdgImporterV2,
    },
    shell::client::xdg_toplevel::State,
};

use super::{Desk, Heard, Typed, watcher::watching};

impl Dispatch<ZxdgExportedV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            heard.tokens.push(handle);
        }
    }
}

impl Dispatch<ZxdgImportedV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZxdgImportedV2,
        event: zxdg_imported_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_imported_v2::Event::Destroyed = event {
            heard.is_orphaned = true;
        }
    }
}

delegate_noop!(Heard: ZxdgExporterV2);
delegate_noop!(Heard: ZxdgImporterV2);
delegate_noop!(Heard: XdgWmDialogV1);
delegate_noop!(Heard: XdgDialogV1);

#[test]
fn a_child_opens_over_its_parent_and_stays_above_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let parent = program.opened(&mut desk, 400, 300);
    let _other = program.opened(&mut desk, 40, 40);
    let child = program.pane();

    child.toplevel.set_parent(Some(&parent.toplevel));
    desk.talk(&mut program);
    program.show(&child, 100, 100);
    desk.talk(&mut program);

    let areas = desk.areas();
    let (over, below) = (areas[2], areas[1]);

    assert_eq!(over.origin.x - below.origin.x, 150);
    assert_eq!(over.origin.y - below.origin.y, 100);

    desk.point_at(below.origin.x + 5, below.origin.y + 5);
    desk.press(super::LEFT);
    desk.release(super::LEFT);

    assert_eq!(desk.sizes(), [(40, 40), (400, 300), (100, 100)]);
}

#[test]
fn a_child_whose_parent_closed_before_it_was_shown_has_a_button_of_its_own() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let splash = program.named(&mut desk, "Splash");
    let child = program.pane();

    child.toplevel.set_title("Main".to_owned());
    child.toplevel.set_parent(Some(&splash.toplevel));
    desk.talk(&mut program);
    splash.toplevel.destroy();
    splash.shell.destroy();
    splash.surface.destroy();
    desk.talk(&mut program);
    program.show(&child, 100, 100);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    let named: Vec<&str> = panel.told().into_iter().map(|(title, _)| title).collect();

    assert_eq!(named, ["Main"]);
}

#[test]
fn a_window_that_must_be_answered_gets_the_keys_of_its_parent() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();
    let mut asking = desk.enter();
    let parent = program.named(&mut desk, "Parent");
    let _keyboard = asking.seat();

    let _exported =
        program
            .global::<ZxdgExporterV2>()
            .export_toplevel(&parent.surface, &program.handle, ());

    desk.talk(&mut program);

    let handle = program.heard.tokens.pop().unwrap();
    let imported = asking
        .global::<ZxdgImporterV2>()
        .import_toplevel(handle, &asking.handle, ());
    let child = asking.pane();
    let dialog =
        asking
            .global::<XdgWmDialogV1>()
            .get_xdg_dialog(&child.toplevel, &asking.handle, ());

    dialog.set_modal();
    imported.set_parent_of(&child.surface);
    desk.talk(&mut asking);
    asking.show(&child, 50, 50);
    desk.talk(&mut asking);

    assert_eq!(desk.active(&mut panel), ["Parent"]);

    desk.talk(&mut program);

    let (_, _, states) = program.heard.configured.last().unwrap();

    assert!(
        states.contains(&State::Activated),
        "the window behind what must be answered looks as it did"
    );

    let area = desk.areas()[0];

    asking.heard.typed.clear();
    desk.point_at(area.origin.x + 1, area.origin.y + 1);
    desk.press(super::LEFT);
    desk.release(super::LEFT);
    desk.talk(&mut asking);

    assert!(!asking.heard.typed.contains(&Typed::Leave));

    parent.toplevel.destroy();
    desk.talk(&mut program);
    desk.talk(&mut asking);

    assert!(asking.heard.is_orphaned);
    assert_eq!(desk.sizes(), [(50, 50)]);
}

#[test]
fn a_handle_nobody_gave_belongs_to_nothing() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let importer: ZxdgImporterV2 = program.global();
    let _imported = importer.import_toplevel("made up".to_owned(), &program.handle, ());

    desk.talk(&mut program);

    assert!(program.heard.is_orphaned);
}

#[test]
fn a_program_that_gives_a_handle_to_what_is_no_window_goes_on_and_the_handle_leads_nowhere() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let compositor: WlCompositor = program.global();
    let exporter: ZxdgExporterV2 = program.global();
    let importer: ZxdgImporterV2 = program.global();
    let bare = compositor.create_surface(&program.handle, ());

    let _exported = exporter.export_toplevel(&bare, &program.handle, ());

    desk.talk(&mut program);

    let handle = program.heard.tokens.pop().unwrap();
    let imported = importer.import_toplevel(handle, &program.handle, ());

    imported.set_parent_of(&bare);
    desk.talk(&mut program);

    assert!(program.heard.is_orphaned);
    assert_eq!(desk.areas().len(), 1);

    pane.toplevel.set_title("still here".to_owned());
    desk.talk(&mut program);
}
