use std::time::Duration;

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_output::WlOutput,
};
use wayland_protocols::{
    wp::{
        presentation_time::client::{
            wp_presentation::{self, WpPresentation},
            wp_presentation_feedback::{self, Kind, WpPresentationFeedback},
        },
        single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    },
    xdg::{
        activation::v1::client::{
            xdg_activation_token_v1::{self, XdgActivationTokenV1},
            xdg_activation_v1::XdgActivationV1,
        },
        decoration::zv1::client::{
            zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
            zxdg_toplevel_decoration_v1::{self, Mode, ZxdgToplevelDecorationV1},
        },
        xdg_output::zv1::client::{
            zxdg_output_manager_v1::ZxdgOutputManagerV1,
            zxdg_output_v1::{self, ZxdgOutputV1},
        },
    },
};

use super::{Desk, Heard, Program, parts::PART, screen, written};
use crate::shell::{Due, Haste};

pub type Decorated = Mode;

impl Dispatch<WpPresentation, ()> for Heard {
    fn event(
        _: &mut Self,
        _: &WpPresentation,
        event: wp_presentation::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        assert!(matches!(
            event,
            wp_presentation::Event::ClockId { clk_id: 1 }
        ));
    }
}

impl Dispatch<WpPresentationFeedback, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented {
                tv_sec_lo,
                tv_nsec,
                flags,
                ..
            } => {
                heard.presented.push(Some(
                    u64::from(tv_sec_lo) * 1_000_000_000 + u64::from(tv_nsec),
                ));
                heard.was_copied.push(
                    !flags
                        .into_result()
                        .is_ok_and(|flags| flags.contains(Kind::ZeroCopy)),
                );
            }

            wp_presentation_feedback::Event::Discarded => heard.presented.push(None),
            _ => {}
        }
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            heard.tokens.push(token);
        }
    }
}

impl Dispatch<ZxdgToplevelDecorationV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event {
            heard.decorated.push(mode.into_result().unwrap());
        }
    }
}

impl Dispatch<ZxdgOutputV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_output_v1::Event::LogicalSize { width, height } = event {
            heard.logical.push((width, height));
        }
    }
}

delegate_noop!(Heard: WpSinglePixelBufferManagerV1);
delegate_noop!(Heard: XdgActivationV1);
delegate_noop!(Heard: ZxdgDecorationManagerV1);
delegate_noop!(Heard: ZxdgOutputManagerV1);

pub(super) fn token(desk: &mut Desk, program: &mut Program) -> String {
    let token = program
        .global::<XdgActivationV1>()
        .get_activation_token(&program.handle, ());

    token.commit();
    desk.talk(program);
    program.heard.tokens.pop().unwrap()
}

#[test]
fn a_program_hears_when_each_of_its_pictures_was_seen_and_which_never_were() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 4, 4);
    let times: WpPresentation = program.global();

    for _ in 0..2 {
        times.feedback(&pane.surface, &program.handle, ());
        pane.surface.commit();
    }

    desk.talk(&mut program);

    assert_eq!(program.heard.presented, [None]);

    desk.shell.due_on("DP-1").was_shown(
        Duration::from_millis(1500),
        Duration::from_millis(10),
        Haste::AtTheBeat,
    );
    desk.talk(&mut program);

    assert_eq!(program.heard.presented, [None, Some(1_500_000_000)]);
}

#[test]
fn a_program_may_draw_again_before_its_picture_is_seen_and_hears_of_each_once() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 4, 4);
    let times: WpPresentation = program.global();

    let takes_a_picture = |desk: &mut Desk, program: &mut Program| {
        times.feedback(&pane.surface, &program.handle, ());
        pane.surface.frame(&program.handle, ());
        pane.surface.commit();
        desk.talk(program);
        desk.shell.due_on("DP-1")
    };
    let shown_at = |due: &mut Due, at| {
        due.was_shown(
            Duration::from_millis(at),
            Duration::from_millis(10),
            Haste::AtTheBeat,
        );
    };

    let mut comes = takes_a_picture(&mut desk, &mut program);
    let before = program.heard.done.len();

    comes.may_draw_again(Duration::from_millis(11));
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), before + 1);
    assert_eq!(program.heard.presented, []);

    let mut ahead = takes_a_picture(&mut desk, &mut program);

    shown_at(&mut comes, 20);
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), before + 1);
    assert_eq!(program.heard.presented, [Some(20_000_000)]);

    shown_at(&mut ahead, 30);
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), before + 2);
    assert_eq!(
        program.heard.presented,
        [Some(20_000_000), Some(30_000_000)]
    );
}

#[test]
fn a_window_waits_for_the_screen_it_is_on() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 4, 4);

    desk.shell.was_stale(Duration::ZERO);
    pane.surface.frame(&program.handle, ());
    pane.surface.commit();
    desk.talk(&mut program);

    assert!(desk.shell.due_on("DP-2").is_empty());
    assert!(!desk.shell.due_on("DP-1").is_empty());
}

#[test]
fn a_window_comes_to_the_front_once_with_a_token_that_was_given() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = desk.let_in(PART);
    let behind = program.opened(&mut desk, 10, 10);
    let front = program.opened(&mut desk, 20, 20);
    let activation: XdgActivationV1 = program.global();

    activation.activate("vde-made-up".to_owned(), &behind.surface);
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(10, 10), (20, 20)]);

    let [first, second] = [token(&mut desk, &mut panel), token(&mut desk, &mut panel)];

    activation.activate(first.clone(), &behind.surface);
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(20, 20), (10, 10)]);

    activation.activate(second, &front.surface);
    activation.activate(first, &behind.surface);
    desk.talk(&mut program);

    assert_eq!(desk.sizes(), [(10, 10), (20, 20)]);
}

#[test]
fn a_buffer_of_one_pixel_has_its_colour() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);

    let pixels: WpSinglePixelBufferManagerV1 = program.global();
    let buffer =
        pixels.create_u32_rgba_buffer(u32::MAX, 0x8000_0000, 0, u32::MAX, &program.handle, ());

    program.accept(&pane);
    pane.surface.attach(Some(&buffer), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);

    let mut pixel = [0; 4];

    written(&desk.shell.unread()[0].1.attached)
        .read(0, &mut pixel)
        .unwrap();

    assert_eq!(pixel, [0, 128, 255, 255]);
}

#[test]
fn a_program_is_told_how_large_a_scaled_screen_is_and_draws_its_own_frame() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![screen("DP-1", 1.25)]);

    let mut program = desk.enter();

    let pane = program.pane();
    let outputs: ZxdgOutputManagerV1 = program.global();
    let decorations: ZxdgDecorationManagerV1 = program.global();
    let output: WlOutput = program.global();

    let _output = outputs.get_xdg_output(&output, &program.handle, ());
    let decoration = decorations.get_toplevel_decoration(&pane.toplevel, &program.handle, ());

    decoration.set_mode(Mode::ServerSide);
    desk.talk(&mut program);

    assert_eq!(program.heard.logical, [(800, 640)]);
    assert_eq!(program.heard.decorated, [Mode::ClientSide; 2]);
}
