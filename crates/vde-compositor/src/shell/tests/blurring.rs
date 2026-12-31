use vde_config::Glass;
use vde_core::Rect;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop, protocol::wl_compositor::WlCompositor,
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self, Capability, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};

use super::{Desk, Heard};

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_background_effect_manager_v1::Event::Capabilities {
            flags: WEnum::Value(flags),
        } = event
        {
            heard.can_blur.push(flags.contains(Capability::Blur));
        }
    }
}

delegate_noop!(Heard: ExtBackgroundEffectSurfaceV1);
delegate_noop!(Heard: OrgKdeKwinBlurManager);
delegate_noop!(Heard: OrgKdeKwinBlur);

fn behind(desk: &Desk) -> Vec<Rect> {
    let window = desk.shell.placed()[0].surface;

    desk.shell
        .blurred_behind(window)
        .into_iter()
        .flat_map(|behind| &behind.parts)
        .map(|part| part.area)
        .collect()
}

#[test]
fn what_is_behind_is_blurred_from_the_next_picture_on_until_it_is_asked_no_more() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 50);
    let effect = program
        .global::<ExtBackgroundEffectManagerV1>()
        .get_background_effect(&pane.surface, &program.handle, ());
    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    region.add(10, 0, 500, 40);
    effect.set_blur_region(Some(&region));
    region.destroy();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), []);

    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), [Rect::new(10, 0, 90, 40)]);

    effect.destroy();
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), []);
}

#[test]
fn the_older_way_of_kde_blurs_all_of_a_window_that_names_no_part() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 50);
    let blurs = program.global::<OrgKdeKwinBlurManager>();

    let blur = blurs.create(&pane.surface, &program.handle, ());

    blur.set_region(None);
    blur.commit();
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), [Rect::new(0, 0, 100, 50)]);

    blurs.unset(&pane.surface);
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), []);
}

#[test]
fn a_region_of_kde_counts_once_it_is_committed() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 50);
    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    region.add(0, 0, 100, 20);

    let blur = program
        .global::<OrgKdeKwinBlurManager>()
        .create(&pane.surface, &program.handle, ());

    blur.set_region(Some(&region));
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), [Rect::new(0, 0, 100, 50)]);

    blur.commit();
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(behind(&desk), [Rect::new(0, 0, 100, 20)]);
}

#[test]
fn programs_are_told_when_nothing_is_blurred_any_more_and_when_it_is_again() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 50);
    let effect = program
        .global::<ExtBackgroundEffectManagerV1>()
        .get_background_effect(&pane.surface, &program.handle, ());
    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    region.add(0, 0, 100, 50);
    effect.set_blur_region(Some(&region));
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(program.heard.can_blur, [true]);

    desk.shell.is_of_glass(Glass {
        is_on: false,
        ..Glass::default()
    });
    desk.talk(&mut program);

    assert_eq!(program.heard.can_blur, [true, false]);
    assert_eq!(behind(&desk), []);

    desk.shell.is_of_glass(Glass {
        blur: 0.9,
        ..Glass::default()
    });
    desk.talk(&mut program);

    assert_eq!(program.heard.can_blur, [true, false, true]);
    assert_eq!(behind(&desk), [Rect::new(0, 0, 100, 50)]);
}

#[test]
fn what_was_behind_a_closed_one_is_known_for_as_long_as_its_picture() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 50);
    let surface = desk.shell.placed()[0].surface;

    program
        .global::<OrgKdeKwinBlurManager>()
        .create(&pane.surface, &program.handle, ());
    pane.surface.commit();
    desk.talk(&mut program);
    pane.toplevel.destroy();
    pane.shell.destroy();
    pane.surface.destroy();
    desk.talk(&mut program);

    assert!(desk.shell.blurred_behind(surface).is_some());

    desk.shell.forgotten();

    assert!(desk.shell.blurred_behind(surface).is_none());
}
