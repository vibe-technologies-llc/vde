use std::time::Duration;

use vde_protocol::client::{
    vde_pass_v1::{self, VdePassV1},
    vde_passes_v1::VdePassesV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
    image_capture_source::v1::client::ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
};

use super::{Desk, Guest, Heard, Program, capture::Taken, parts::PART};
use crate::shell::toplevels::identifier_of;

impl Dispatch<VdePassV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdePassV1,
        event: vde_pass_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_pass_v1::Event::Key { key } = event {
            heard.keys_of_passes.push(key);
        }
    }
}

delegate_noop!(Heard: VdePassesV1);

pub fn asking() -> (Desk, Program) {
    let mut desk = Desk::new();

    desk.shell.asks_before_a_capture(true);

    let part = desk.let_in(PART);

    (desk, part)
}

pub fn pass_by(
    desk: &mut Desk,
    maker: &mut Program,
    allows: impl FnOnce(&VdePassV1),
) -> (VdePassV1, String) {
    let pass = maker.global::<VdePassesV1>().make(&maker.handle, ());

    allows(&pass);
    desk.talk(maker);
    (pass, maker.heard.keys_of_passes.pop().unwrap())
}

pub fn enters(desk: &mut Desk, helper: &mut Program, key: &str) {
    helper.global::<VdePassesV1>().enter(key.to_owned());
    desk.talk(helper);
}

pub fn sees_the_screen(desk: &mut Desk, helper: &mut Program) -> bool {
    helper.heard.taken.clear();

    let session = helper.session_of_the_screen();

    desk.talk(helper);

    let is_let_in = !helper.heard.taken.contains(&Taken::Stopped);

    session.destroy();
    desk.talk(helper);
    is_let_in
}

#[test]
fn a_helper_sees_a_screen_only_with_a_pass_for_it() {
    let (mut desk, mut part) = asking();
    let mut without = desk.let_in(Guest::Helper);
    let mut with = desk.let_in(Guest::Helper);
    let mut of_another = desk.let_in(Guest::Helper);

    let (_pass, key) = pass_by(&mut desk, &mut part, |pass| {
        pass.allow_screen("DP-1".to_owned());
    });
    let (_other, key_of_another) = pass_by(&mut desk, &mut part, |pass| {
        pass.allow_screen("DP-9".to_owned());
    });

    enters(&mut desk, &mut without, "vde-0");
    enters(&mut desk, &mut with, &key);
    enters(&mut desk, &mut of_another, &key_of_another);

    assert!(!sees_the_screen(&mut desk, &mut without));
    assert!(sees_the_screen(&mut desk, &mut with));
    assert!(!sees_the_screen(&mut desk, &mut of_another));
    assert!(sees_the_screen(&mut desk, &mut part));
}

#[test]
fn a_pass_for_a_window_shows_that_window_and_no_screen() {
    let (mut desk, mut part) = asking();
    let mut app = desk.enter();

    app.opened(&mut desk, 300, 200);

    let named = identifier_of(*desk.shell.toplevels.keys().next().unwrap());
    let (_pass, key) = pass_by(&mut desk, &mut part, |pass| pass.allow_window(named));
    let mut helper = desk.let_in(Guest::Helper);

    enters(&mut desk, &mut helper, &key);

    assert!(!sees_the_screen(&mut desk, &mut helper));

    let _list: ExtForeignToplevelListV1 = helper.global();

    desk.talk(&mut helper);

    let source = helper
        .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
        .create_source(&helper.heard.listed[0], &helper.handle, ());

    helper.heard.taken.clear();
    helper.session(&source);
    desk.talk(&mut helper);

    assert!(!helper.heard.taken.contains(&Taken::Stopped));
    assert!(helper.heard.taken.contains(&Taken::AllIsSaid));
}

#[test]
fn a_helper_hands_on_no_more_than_it_was_let_in_to() {
    let (mut desk, mut part) = asking();
    let mut shot = desk.let_in(Guest::Helper);

    let (_pass, key) = pass_by(&mut desk, &mut part, |pass| {
        pass.allow_screen("DP-1".to_owned());
    });

    enters(&mut desk, &mut shot, &key);

    let (_all, key_to_all) = pass_by(&mut desk, &mut shot, VdePassV1::allow_everything);
    let (_one, key_to_one) = pass_by(&mut desk, &mut shot, |pass| {
        pass.allow_screen("DP-1".to_owned());
    });
    let mut film = desk.let_in(Guest::Helper);

    enters(&mut desk, &mut film, &key_to_all);

    assert!(!sees_the_screen(&mut desk, &mut film));

    enters(&mut desk, &mut film, &key_to_one);

    assert!(sees_the_screen(&mut desk, &mut film));
}

#[test]
fn a_pass_that_was_given_back_lets_nobody_in_and_keeps_who_entered() {
    let (mut desk, mut part) = asking();
    let mut early = desk.let_in(Guest::Helper);
    let mut late = desk.let_in(Guest::Helper);

    let (unused, key_of_the_unused) = pass_by(&mut desk, &mut part, VdePassV1::allow_everything);
    let (used, key) = pass_by(&mut desk, &mut part, VdePassV1::allow_everything);

    enters(&mut desk, &mut early, &key);
    unused.destroy();
    used.destroy();
    desk.talk(&mut part);
    enters(&mut desk, &mut late, &key_of_the_unused);

    assert!(sees_the_screen(&mut desk, &mut early));
    assert!(!sees_the_screen(&mut desk, &mut late));

    drop(early);
    desk.talk(&mut part);
    desk.shell.time_is(Duration::from_secs(1));
    enters(&mut desk, &mut late, &key);

    assert!(!sees_the_screen(&mut desk, &mut late));
}
