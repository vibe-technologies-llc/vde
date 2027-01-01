use std::{collections::HashSet, fs::File, os::unix::fs::FileExt, time::Duration};

use vde_core::Size;
use vde_input::{Drives, Input, MovementInAWindow, PlaceInAWindow, ScreenWindow};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::GlobalListContents,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_keyboard::{self, KeyState, WlKeyboard},
        wl_output::{self, WlOutput},
        wl_pointer::{self, Axis, AxisSource, ButtonState, WlPointer},
        wl_registry::{self, WlRegistry},
        wl_seat::{self, Capability, WlSeat},
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    wp::{
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        keyboard_shortcuts_inhibit::zv1::client::{
            zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
            zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1,
        },
        linux_dmabuf::zv1::client::{
            zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1,
            zwp_linux_dmabuf_feedback_v1::{self, ZwpLinuxDmabufFeedbackV1},
            zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        },
        pointer_constraints::zv1::client::zwp_pointer_constraints_v1::ZwpPointerConstraintsV1,
        presentation_time::client::{
            wp_presentation::{self, WpPresentation},
            wp_presentation_feedback::{self, WpPresentationFeedback},
        },
        relative_pointer::zv1::client::zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
        single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    xdg::{
        decoration::zv1::client::{
            zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
            zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
        },
        shell::client::{
            xdg_surface::{self, XdgSurface},
            xdg_toplevel::{self, XdgToplevel},
            xdg_wm_base::{self, XdgWmBase},
        },
    },
};

use crate::{
    hold::{Hold, Stretch},
    window::{Flip, Showing, Window, now},
};

pub struct Globals {
    pub compositor: WlCompositor,
    pub shell: XdgWmBase,
    pub viewporter: WpViewporter,
    pub presentation: WpPresentation,
    pub pictures: ZwpLinuxDmabufV1,
    pub seat: Option<WlSeat>,
    pub scaling: Option<WpFractionalScaleManagerV1>,
    pub frames: Option<ZxdgDecorationManagerV1>,
    pub plain: Option<WpSinglePixelBufferManagerV1>,
    pub shortcuts: Option<ZwpKeyboardShortcutsInhibitManagerV1>,
    pub holds: Option<ZwpPointerConstraintsV1>,
    pub movements: Option<ZwpRelativePointerManagerV1>,
}

#[derive(Debug, Default)]
struct Turned {
    by_a_wheel: bool,
    ends: bool,
    notches: (i32, i32),
    glided: (f64, f64),
}

#[derive(Default)]
pub struct Told {
    pub windows: Vec<Option<Window>>,
    pub flips: Vec<Flip>,
    pub inputs: Vec<Input>,
    pub has_other_screens: bool,
    pub is_over: bool,
    pub refresh: Option<Duration>,
    pub graphics_card: Option<u64>,
    pub layouts: Vec<(u32, u64)>,
    pub is_held: bool,
    pub hold: Option<Hold>,
    table: Vec<(u32, u64)>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    points_at: Option<usize>,
    turned: Turned,
    held: HashSet<u16>,
}

impl Turned {
    fn told(&mut self) -> Option<Input> {
        let Self {
            by_a_wheel,
            ends,
            notches: (right, down),
            glided,
        } = std::mem::take(self);

        if (right, down) != (0, 0) {
            Some(Input::Scrolled {
                right,
                down,
                is_inverted: false,
            })
        } else if ends {
            Some(Input::GlideEnds(Drives::Fingers))
        } else if !by_a_wheel && glided != (0.0, 0.0) {
            Some(Input::Glided {
                right: glided.0,
                down: glided.1,
                by: Drives::Fingers,
                is_inverted: false,
            })
        } else {
            None
        }
    }
}

impl Told {
    pub fn window(&mut self, at: usize) -> Option<&mut Window> {
        self.windows.get_mut(at)?.as_mut()
    }

    pub fn open(&self) -> impl Iterator<Item = (usize, &Window)> {
        self.windows
            .iter()
            .enumerate()
            .filter_map(|(at, window)| Some((at, window.as_ref()?)))
    }

    fn closes(&mut self, at: usize) {
        if self.open().count() > 1 {
            self.hold.take_if(|hold| hold.at == at);
            self.windows[at] = None;
            self.has_other_screens = true;
        } else {
            self.is_over = true;
        }
    }

    fn points(&mut self, x: f64, y: f64) {
        let Some(at) = self.points_at else {
            return;
        };
        let Some(window) = self.window(at) else {
            return;
        };

        let place = placed_in(ScreenWindow(at), window.seen_size(), (x, y));

        self.inputs.push(Input::PointedInAWindow(place));
    }

    pub fn holds_the_pointer(&mut self, globals: &Globals, queue: &QueueHandle<Self>) {
        let (true, Some(at), Some(pointer)) = (self.is_held, self.points_at, &self.pointer) else {
            return;
        };

        if self.hold.as_ref().is_some_and(|hold| hold.at == at) {
            return;
        }

        self.hold = self.windows[at]
            .as_ref()
            .and_then(|window| Hold::over(at, &window.surface, pointer, globals, queue));
    }

    pub fn lets_go_of_the_pointer(&mut self, places: &[PlaceInAWindow]) {
        if let Some(hold) = self.hold.take()
            && let Some(window) = self.windows.get(hold.at).and_then(Option::as_ref)
            && let Some(place) = places
                .iter()
                .find(|place| place.window == ScreenWindow(hold.at))
        {
            hold.leaves_the_pointer_at(on_the_surface(*place, window.seen_size()));
        }
    }

    pub fn moves_while_held(&mut self, by: (f64, f64), bare: (f64, f64)) {
        if !self.is_holding() {
            return;
        }

        if let Some(at) = self.points_at
            && let Some(stretch) = self.stretch_of(at)
        {
            let movement = moved_in(ScreenWindow(at), stretch, by, bare);

            self.inputs.push(Input::MovedInAWindow(movement));
        }
    }

    fn is_holding(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| hold.is_active)
    }

    fn stretch_of(&self, at: usize) -> Option<Stretch> {
        let window = self.windows.get(at)?.as_ref()?;

        Some(Stretch {
            drawn: window.size,
            seen: window.seen_size(),
        })
    }

    fn key(&mut self, code: u16, is_pressed: bool) {
        let has_changed = if is_pressed {
            self.held.insert(code)
        } else {
            self.held.remove(&code)
        };

        if has_changed {
            self.inputs.push(Input::Key { code, is_pressed });
        }
    }

    fn lets_go_of_the_keys(&mut self) {
        let held: Vec<u16> = self.held.iter().copied().collect();

        for code in held {
            self.key(code, false);
        }
    }

    fn was_shown(&mut self, crtc: Showing, at: Duration) {
        self.flips.push(Flip { crtc, at });
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Told {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Told: WlCompositor);
delegate_noop!(Told: WpViewporter);
delegate_noop!(Told: WpViewport);
delegate_noop!(Told: WpFractionalScaleManagerV1);
delegate_noop!(Told: WpSinglePixelBufferManagerV1);
delegate_noop!(Told: ZxdgDecorationManagerV1);
delegate_noop!(Told: ZwpKeyboardShortcutsInhibitManagerV1);
delegate_noop!(Told: ignore ZwpKeyboardShortcutsInhibitorV1);
delegate_noop!(Told: ignore ZxdgToplevelDecorationV1);
delegate_noop!(Told: ignore ZwpLinuxDmabufV1);
delegate_noop!(Told: ignore ZwpLinuxBufferParamsV1);
delegate_noop!(Told: ignore WlSurface);
delegate_noop!(Told: ignore WlBuffer);

impl Dispatch<XdgWmBase, ()> for Told {
    fn event(
        _: &mut Self,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, usize> for Told {
    fn event(
        told: &mut Self,
        shell: &XdgSurface,
        event: xdg_surface::Event,
        at: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            shell.ack_configure(serial);

            if let Some(window) = told.window(*at) {
                window.is_configured = true;
                told.has_other_screens |= window.is_given_room();
            }
        }
    }
}

impl Dispatch<XdgToplevel, usize> for Told {
    fn event(
        told: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        at: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if let Some(window) = told.window(*at)
                    && width > 0
                    && height > 0
                {
                    window.asked = Some(Size { width, height });
                }
            }

            xdg_toplevel::Event::Close => told.closes(*at),
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, usize> for Told {
    fn event(
        told: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        at: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(window) = told.window(*at)
        {
            window.scale = scale.max(1);
            window.keeps_its_size();
            told.has_other_screens |= window.is_given_room();
        }
    }
}

impl Dispatch<WpPresentation, ()> for Told {
    fn event(
        _: &mut Self,
        _: &WpPresentation,
        _: wp_presentation::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpPresentationFeedback, Showing> for Told {
    fn event(
        told: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        crtc: &Showing,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                ..
            } => {
                let seconds = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);

                told.was_shown(*crtc, Duration::new(seconds, tv_nsec).min(now()));
            }

            wp_presentation_feedback::Event::Discarded => told.was_shown(*crtc, now()),
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for Told {
    fn event(
        told: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        const MILLIHERTZ_IN_NANOS: u64 = 1_000_000_000_000;

        if let wl_output::Event::Mode {
            flags: WEnum::Value(flags),
            refresh,
            ..
        } = event
            && flags.contains(wl_output::Mode::Current)
            && let Some(nanos) = u64::try_from(refresh)
                .ok()
                .and_then(|millihertz| MILLIHERTZ_IN_NANOS.checked_div(millihertz))
        {
            let period = Duration::from_nanos(nanos);

            told.refresh = Some(told.refresh.map_or(period, |fastest| fastest.min(period)));
        }
    }
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &ZwpLinuxDmabufFeedbackV1,
        event: zwp_linux_dmabuf_feedback_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_linux_dmabuf_feedback_v1::Event::MainDevice { device } => {
                told.graphics_card = device.try_into().ok().map(u64::from_ne_bytes);
            }

            zwp_linux_dmabuf_feedback_v1::Event::FormatTable { fd, size } => {
                let mut table = vec![0; size as usize];

                told.table = match File::from(fd).read_exact_at(&mut table, 0) {
                    Ok(()) => layouts_in(&table),
                    Err(_) => Vec::new(),
                };
            }

            zwp_linux_dmabuf_feedback_v1::Event::TrancheFormats { indices } => {
                let named =
                    indices.as_chunks().0.iter().filter_map(|index| {
                        told.table.get(usize::from(u16::from_ne_bytes(*index)))
                    });

                for layout in named {
                    if !told.layouts.contains(layout) {
                        told.layouts.push(*layout);
                    }
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for Told {
    fn event(
        told: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
        else {
            return;
        };

        if has.contains(Capability::Pointer) {
            told.pointer
                .get_or_insert_with(|| seat.get_pointer(queue, ()));
        } else {
            told.hold = None;
            told.points_at = None;
            told.pointer = None;
        }

        if has.contains(Capability::Keyboard) {
            told.keyboard
                .get_or_insert_with(|| seat.get_keyboard(queue, ()));
        } else {
            told.keyboard = None;
            told.lets_go_of_the_keys();
        }
    }
}

impl Dispatch<WlPointer, ()> for Told {
    fn event(
        told: &mut Self,
        pointer: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                pointer.set_cursor(serial, None, 0, 0);

                let entered = told
                    .open()
                    .find(|(_, window)| window.surface == surface)
                    .map(|(at, _)| at);

                told.points_at = entered;
                told.points(surface_x, surface_y);
            }

            wl_pointer::Event::Leave { .. } => told.points_at = None,

            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } if !told.is_holding() => told.points(surface_x, surface_y),

            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(state),
                ..
            } => {
                if let Ok(code) = u16::try_from(button) {
                    told.inputs.push(Input::Button {
                        code,
                        is_pressed: state == ButtonState::Pressed,
                    });
                }
            }

            wl_pointer::Event::AxisSource {
                axis_source: WEnum::Value(source),
            } => {
                told.turned.by_a_wheel = matches!(source, AxisSource::Wheel | AxisSource::WheelTilt)
            }

            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => match axis {
                Axis::HorizontalScroll => told.turned.glided.0 += value,
                _ => told.turned.glided.1 += value,
            },

            wl_pointer::Event::AxisValue120 {
                axis: WEnum::Value(axis),
                value120,
            } => match axis {
                Axis::HorizontalScroll => told.turned.notches.0 += value120,
                _ => told.turned.notches.1 += value120,
            },

            wl_pointer::Event::AxisStop { .. } => told.turned.ends = true,

            wl_pointer::Event::Frame => {
                let turned = told.turned.told();

                told.inputs.extend(turned);
            }

            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Told {
    fn event(
        told: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(state),
                ..
            } => {
                if let Ok(code) = u16::try_from(key) {
                    told.key(code, state == KeyState::Pressed);
                }
            }

            wl_keyboard::Event::Leave { .. } => told.lets_go_of_the_keys(),
            _ => {}
        }
    }
}

fn placed_in(window: ScreenWindow, seen: Size, (x, y): (f64, f64)) -> PlaceInAWindow {
    let share = |place: f64, side: i32| (place / f64::from(side)).clamp(0.0, 1.0);

    PlaceInAWindow {
        window,
        across: share(x, seen.width),
        down: share(y, seen.height),
    }
}

fn moved_in(
    window: ScreenWindow,
    stretch: Stretch,
    by: (f64, f64),
    bare: (f64, f64),
) -> MovementInAWindow {
    let (right, down) = stretch.drawn(by);

    MovementInAWindow {
        window,
        right,
        down,
        bare,
    }
}

fn on_the_surface(place: PlaceInAWindow, seen: Size) -> (f64, f64) {
    (
        place.across * f64::from(seen.width),
        place.down * f64::from(seen.height),
    )
}

fn layouts_in(table: &[u8]) -> Vec<(u32, u64)> {
    const ENTRY: usize = 16;

    let (entries, _) = table.as_chunks::<ENTRY>();

    entries
        .iter()
        .filter_map(|entry| {
            let format = entry[..4].try_into().ok()?;
            let modifier = entry[8..].try_into().ok()?;

            Some((u32::from_ne_bytes(format), u64::from_ne_bytes(modifier)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_core::Size;
    use vde_input::{Drives, Input, PlaceInAWindow, ScreenWindow};

    use super::{Told, Turned, layouts_in, moved_in, on_the_surface, placed_in};
    use crate::hold::Stretch;

    #[test]
    fn a_table_of_layouts_is_read_entry_by_entry_and_what_is_cut_short_is_left() {
        let mut table = Vec::new();

        for (format, modifier) in [(7_u32, 9_u64), (8, u64::MAX)] {
            table.extend(format.to_ne_bytes());
            table.extend([0; 4]);
            table.extend(modifier.to_ne_bytes());
        }

        assert_eq!(layouts_in(&table), [(7, 9), (8, u64::MAX)]);
        assert_eq!(layouts_in(&table[..31]), [(7, 9)]);
    }

    #[test]
    fn a_place_in_a_window_is_told_as_a_share_of_its_picture_and_found_again() {
        let seen = Size {
            width: 1280,
            height: 720,
        };

        let place = placed_in(ScreenWindow(1), seen, (320.0, 540.0));
        let beyond = placed_in(ScreenWindow(0), seen, (-4.0, 900.0));

        assert_eq!(
            place,
            PlaceInAWindow {
                window: ScreenWindow(1),
                across: 0.25,
                down: 0.75,
            }
        );
        assert_eq!((beyond.across, beyond.down), (0.0, 1.0));
        assert_eq!(on_the_surface(place, seen), (320.0, 540.0));
    }

    #[test]
    fn a_held_movement_is_as_far_in_the_picture_as_the_places_it_goes_between() {
        let stretch = Stretch {
            drawn: Size {
                width: 1920,
                height: 1080,
            },
            seen: Size {
                width: 1280,
                height: 720,
            },
        };
        let from = placed_in(ScreenWindow(1), stretch.seen, (320.0, 540.0));
        let to = placed_in(ScreenWindow(1), stretch.seen, (360.0, 500.0));

        let movement = moved_in(ScreenWindow(1), stretch, (40.0, -40.0), (10.0, -8.0));

        let near = |one: f64, other: f64| (one - other).abs() < 1e-9;

        assert_eq!(movement.window, ScreenWindow(1));
        assert!(near(movement.right, (to.across - from.across) * 1920.0));
        assert!(near(movement.down, (to.down - from.down) * 1080.0));
        assert_eq!(movement.bare, (10.0, -8.0));
    }

    #[test]
    fn keys_held_are_let_go_of_with_the_window_and_each_is_told_once() {
        let mut told = Told::default();

        told.key(125, true);
        told.key(125, true);
        told.lets_go_of_the_keys();
        told.key(125, false);

        assert_eq!(
            told.inputs,
            [true, false].map(|is_pressed| Input::Key {
                code: 125,
                is_pressed
            })
        );
    }

    #[test]
    fn a_wheel_turns_by_notches_and_fingers_glide() {
        let mut wheel = Turned {
            by_a_wheel: true,
            notches: (0, 120),
            glided: (0.0, 15.0),
            ..Turned::default()
        };
        let mut fingers = Turned {
            glided: (0.0, 3.5),
            ..Turned::default()
        };

        assert_eq!(
            wheel.told(),
            Some(Input::Scrolled {
                right: 0,
                down: 120,
                is_inverted: false,
            })
        );
        assert_eq!(
            fingers.told(),
            Some(Input::Glided {
                right: 0.0,
                down: 3.5,
                by: Drives::Fingers,
                is_inverted: false,
            })
        );
        assert_eq!(wheel.told(), None);
    }
}
