use vde_core::Rect;
use vde_input::Input;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_output::WlOutput, wl_surface::WlSurface},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use super::{Desk, Heard, LEFT, LETTER, Program, Typed, screen};

pub struct Layered {
    pub surface: WlSurface,
    pub raw: ZwlrLayerSurfaceV1,
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => heard.told_sizes.push((serial, width, height)),
            zwlr_layer_surface_v1::Event::Closed => heard.closed += 1,
            _ => {}
        }
    }
}

delegate_noop!(Heard: ZwlrLayerShellV1);

impl Program {
    pub fn layered(&self, layer: Layer) -> Layered {
        self.layered_on(None, layer)
    }

    fn layered_on(&self, output: Option<&WlOutput>, layer: Layer) -> Layered {
        let surface = self.surface();
        let raw = self.global::<ZwlrLayerShellV1>().get_layer_surface(
            &surface,
            output,
            layer,
            "test".to_owned(),
            &self.handle,
            (),
        );

        Layered { surface, raw }
    }

    pub fn show_layered(&mut self, desk: &mut Desk, layered: &Layered) {
        layered.surface.commit();
        desk.talk(self);

        let (serial, width, height) = *self.heard.told_sizes.last().unwrap();

        layered.raw.ack_configure(serial);
        layered
            .surface
            .attach(Some(&self.buffer(width as i32, height as i32)), 0, 0);
        layered.surface.commit();
        desk.talk(self);
    }

    pub fn bar(&mut self, desk: &mut Desk) -> Layered {
        let bar = self.layered(Layer::Top);

        bar.raw.set_size(0, 30);
        bar.raw
            .set_anchor(Anchor::Top | Anchor::Left | Anchor::Right);
        bar.raw.set_exclusive_zone(30);
        self.show_layered(desk, &bar);
        bar
    }
}

fn has_heard_a_key(program: &Program) -> bool {
    program
        .heard
        .typed
        .iter()
        .any(|typed| matches!(typed, Typed::Key { .. }))
}

fn press_a_letter(desk: &mut Desk) {
    for is_pressed in [true, false] {
        desk.hear(Input::Key {
            code: LETTER,
            is_pressed,
        });
    }
}

#[test]
fn a_bar_of_any_program_keeps_its_place_free_of_windows_and_of_what_comes_after_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();

    let bar = other.bar(&mut desk);
    let _second = other.bar(&mut desk);
    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_maximized();
    desk.talk(&mut program);

    assert_eq!(program.heard.configured.last().unwrap().1, 740);
    assert!(desk.areas().contains(&Rect::new(0, 0, 1000, 30)));
    assert!(desk.areas().contains(&Rect::new(0, 30, 1000, 30)));

    bar.raw.set_exclusive_zone(0);
    bar.surface.commit();
    desk.talk(&mut other);
    desk.talk(&mut program);

    assert_eq!(program.heard.configured.last().unwrap().1, 770);
}

#[test]
fn a_launcher_of_another_program_has_the_keys_while_it_is_there() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();

    let _seats = (program.seat(), other.seat());

    let _pane = program.opened(&mut desk, 100, 100);
    let launcher = other.layered(Layer::Overlay);

    launcher.raw.set_size(300, 200);
    launcher
        .raw
        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    other.show_layered(&mut desk, &launcher);
    press_a_letter(&mut desk);
    desk.talk(&mut other);
    desk.talk(&mut program);

    assert_eq!(desk.areas().last(), Some(&Rect::new(350, 300, 300, 200)));
    assert!(has_heard_a_key(&other));
    assert!(!has_heard_a_key(&program));

    launcher.raw.destroy();
    desk.talk(&mut other);
    press_a_letter(&mut desk);
    desk.talk(&mut program);

    assert!(has_heard_a_key(&program));
}

#[test]
fn a_surface_that_wants_keys_once_clicked_gives_them_back_to_the_window_clicked_next() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();

    let _seats = (program.seat(), other.seat());

    let _pane = program.opened(&mut desk, 100, 100);
    let bar = other.bar(&mut desk);

    bar.raw
        .set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
    bar.surface.commit();
    desk.talk(&mut other);
    press_a_letter(&mut desk);
    desk.talk(&mut other);

    assert!(!has_heard_a_key(&other));

    desk.point_at(500, 10);
    desk.press(LEFT);
    desk.release(LEFT);
    press_a_letter(&mut desk);
    desk.talk(&mut other);

    assert!(has_heard_a_key(&other));

    program.heard.typed.clear();
    desk.point_at(500, 410);
    desk.press(LEFT);
    desk.release(LEFT);
    press_a_letter(&mut desk);
    desk.talk(&mut program);

    assert!(has_heard_a_key(&program));
}

#[test]
fn a_surface_that_is_nowhere_as_wide_as_it_says_is_cut_off() {
    let mut desk = Desk::new();

    let mut other = desk.enter();

    let bar = other.layered(Layer::Top);

    bar.raw.set_anchor(Anchor::Top | Anchor::Left);
    bar.raw.set_size(0, 30);
    bar.surface.commit();

    assert!(!desk.is_heard_by(&mut other));
    assert_eq!(other.fault(), Some(("zwlr_layer_surface_v1".to_owned(), 1)));
}

#[test]
fn of_covers_on_several_screens_the_one_in_use_has_the_keys() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let _seat = program.seat();

    desk.point_at(500, 400);

    let covers = [0, 1].map(|place| {
        let output = program.nth_global::<WlOutput>(place);
        let cover = program.layered_on(Some(&output), Layer::Overlay);

        cover.raw.set_size(0, 0);
        cover.raw.set_anchor(Anchor::all());
        cover.raw.set_exclusive_zone(-1);
        cover
            .raw
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        program.show_layered(&mut desk, &cover);
        cover
    });
    let assert_typed_into = |desk: &mut Desk, program: &mut Program, place: usize| {
        desk.talk(program);

        let typed_into = desk
            .shell
            .seat
            .typed_into
            .and_then(|id| desk.shell.parts.iter().find(|part| part.surface == id))
            .map(|part| part.screen.clone());

        assert_eq!(typed_into.as_deref(), Some(["DP-1", "DP-2"][place]));
    };

    assert_typed_into(&mut desk, &mut program, 0);

    desk.hear(Input::moved(1000.0, 0.0));
    assert_typed_into(&mut desk, &mut program, 1);

    desk.press(LEFT);
    desk.release(LEFT);
    desk.point_at(500, 400);
    assert_typed_into(&mut desk, &mut program, 1);

    desk.press(LEFT);
    desk.release(LEFT);
    assert_typed_into(&mut desk, &mut program, 0);

    for cover in covers {
        cover.raw.destroy();
        cover.surface.destroy();
    }

    desk.talk(&mut program);

    assert_eq!(desk.shell.overlay(), None);
}
