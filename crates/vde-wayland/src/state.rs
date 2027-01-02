use std::{
    fs::File,
    os::unix::fs::FileExt,
    sync::{Arc, mpsc::Sender},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{Rect, Stroke};
use vde_protocol::client::{
    vde_asking_v1::VdeAskingV1,
    vde_hands_v1::VdeHandsV1,
    vde_shell_surface_v1::{self, VdeShellSurfaceV1},
    vde_shell_v1::VdeShellV1,
    vde_window_actions_v1::VdeWindowActionsV1,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_callback::{self, WlCallback},
        wl_compositor::WlCompositor,
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, WlKeyboard},
        wl_output::WlOutput,
        wl_pointer::{self, Axis, AxisSource, ButtonState, WlPointer},
        wl_region::WlRegion,
        wl_registry::{self, WlRegistry},
        wl_seat::{self, WlSeat},
        wl_shm::WlShm,
        wl_shm_pool::WlShmPool,
        wl_surface::{self, WlSurface},
        wl_touch::{self, WlTouch},
    },
};
use wayland_protocols::{
    ext::background_effect::v1::client::{
        ext_background_effect_manager_v1::{self, Capability, ExtBackgroundEffectManagerV1},
        ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
    },
    wp::{
        alpha_modifier::v1::client::{
            wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1,
            wp_alpha_modifier_v1::WpAlphaModifierV1,
        },
        cursor_shape::v1::client::{
            wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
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
        pointer_gestures::zv1::client::{
            zwp_pointer_gesture_hold_v1::{self, ZwpPointerGestureHoldV1},
            zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
        },
        presentation_time::client::{
            wp_presentation::WpPresentation,
            wp_presentation_feedback::{self, WpPresentationFeedback},
        },
        primary_selection::zv1::client::zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
        text_input::zv3::client::zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    xdg::{
        activation::v1::client::{
            xdg_activation_token_v1::{self, XdgActivationTokenV1},
            xdg_activation_v1::XdgActivationV1,
        },
        dialog::v1::client::{xdg_dialog_v1::XdgDialogV1, xdg_wm_dialog_v1::XdgWmDialogV1},
        foreign::zv2::client::{
            zxdg_imported_v2::ZxdgImportedV2, zxdg_importer_v2::ZxdgImporterV2,
        },
        shell::client::{
            xdg_surface::{self, XdgSurface},
            xdg_toplevel::{self, XdgToplevel},
            xdg_wm_base::{self, XdgWmBase},
        },
        toplevel_drag::v1::client::{
            xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1,
            xdg_toplevel_drag_v1::XdgToplevelDragV1,
        },
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};

use crate::{
    Arrived, Can, Carried, Carrier, Configured, Event, Pointed, PointerButton, Sides, States,
    Waker,
    carrying::{OfACard, OfATab},
    clerk::Clerk,
    colouring::Colouring,
    hearing::Offers,
    keyboard::{Keys, SetTo, Weights},
    places::KnownPlace,
    touch::Touch,
    window::SCALE_ONE,
};

const STEP: f64 = 120.0;
pub const PIXELS_A_LINE: f64 = 15.0;
pub const LINES_A_NOTCH: f64 = 3.0;
const LARGEST_KEYMAP: u32 = 16 << 20;
const LARGEST_TABLE: u32 = 16 << 20;

#[derive(Debug)]
pub(crate) struct Repeat {
    pub code: u32,
    pub next: Instant,
}

#[derive(Debug, Default)]
struct Scrolled {
    across: f64,
    down: f64,
    steps_across: f64,
    steps_down: f64,
    is_smooth: bool,
    is_by_a_finger: bool,
    has_moved: bool,
    has_stopped: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Serials {
    any: Option<u32>,
    pointed: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Pressed {
    serials: Arc<Mutex<Serials>>,
}

impl Pressed {
    pub fn record_key(&self, serial: u32) {
        self.serials.lock().any = Some(serial);
    }

    pub fn record_pointer(&self, serial: u32) {
        let mut serials = self.serials.lock();

        serials.any = Some(serial);
        serials.pointed = Some(serial);
    }

    pub fn any(&self) -> Option<u32> {
        self.serials.lock().any
    }

    pub fn pointed(&self) -> Option<u32> {
        self.serials.lock().pointed
    }
}

#[derive(Debug)]
pub struct State {
    pub(crate) events: Vec<Event>,
    pub(crate) surface: Option<WlSurface>,
    pub(crate) activation: Option<XdgActivationV1>,
    pub(crate) keyboard: Option<WlKeyboard>,
    pub(crate) keys: Keys,
    pub(crate) repeat: Option<Repeat>,
    pub(crate) every: Option<Duration>,
    pub(crate) delay: Duration,
    pub(crate) pointer: Option<WlPointer>,
    pub(crate) touch: Option<WlTouch>,
    pub(crate) shapes: Option<WpCursorShapeManagerV1>,
    pub(crate) shape: Option<WpCursorShapeDeviceV1>,
    pub(crate) gestures: Option<ZwpPointerGesturesV1>,
    hold: Option<ZwpPointerGestureHoldV1>,
    pub(crate) entered: Option<u32>,
    pub(crate) scale: u32,
    pub(crate) has_fractional_scale: bool,
    pub(crate) can_blur: bool,
    pub(crate) is_configured: bool,
    pub(crate) main_device: Option<u64>,
    pub(crate) was_card_told_anew: bool,
    pub(crate) layouts: Vec<(u32, u64)>,
    pub(crate) colouring: Option<Colouring>,
    pub(crate) clerk: Clerk,
    pub(crate) arrived: Sender<Arrived>,
    pub(crate) waker: Waker,
    pub(crate) put_at: Rect,
    pub(crate) is_crowded: bool,
    pending: Configured,
    scrolled: Scrolled,
    touched: Touch,
    pub(crate) pressed: Pressed,
    pub(crate) carrier: Option<Carrier>,
    pub(crate) spent: Option<Carrier>,
    pub(crate) has_dropped: bool,
    pub(crate) is_wanted: bool,
    pub(crate) is_pointed_at: bool,
    pub(crate) has_the_keys: bool,
    pub(crate) known_place: Option<KnownPlace>,
}

impl State {
    pub fn new(
        arrived: Sender<Arrived>,
        waker: Waker,
        set_to: SetTo,
        clerk: Clerk,
        pressed: Pressed,
    ) -> Self {
        Self {
            events: Vec::new(),
            surface: None,
            activation: None,
            keyboard: None,
            keys: Keys::read_by(set_to),
            repeat: None,
            every: None,
            delay: Duration::from_millis(600),
            pointer: None,
            touch: None,
            shapes: None,
            shape: None,
            gestures: None,
            hold: None,
            entered: None,
            scale: SCALE_ONE,
            has_fractional_scale: false,
            can_blur: false,
            is_configured: false,
            main_device: None,
            was_card_told_anew: false,
            layouts: Vec::new(),
            colouring: None,
            clerk,
            arrived,
            waker,
            put_at: Rect::default(),
            is_crowded: false,
            pending: Configured::default(),
            scrolled: Scrolled::default(),
            touched: Touch::default(),
            pressed,
            carrier: None,
            spent: None,
            has_dropped: false,
            is_wanted: false,
            is_pointed_at: false,
            has_the_keys: false,
            known_place: None,
        }
    }

    pub fn release(&mut self) {
        if let Some(shape) = self.shape.take() {
            shape.destroy();
        }

        if let Some(shapes) = self.shapes.take() {
            shapes.destroy();
        }

        if let Some(hold) = self.hold.take() {
            hold.destroy();
        }

        if let Some(gestures) = self.gestures.take() {
            gestures.release();
        }

        if let Some(pointer) = self.pointer.take() {
            pointer.release();
        }

        if let Some(touch) = self.touch.take() {
            touch.release();
        }

        if let Some(keyboard) = self.keyboard.take() {
            keyboard.release();
        }

        if let Some(activation) = self.activation.take() {
            activation.destroy();
        }

        if let Some(surface) = &self.surface {
            self.clerk.forget_the_window(surface);
        }
    }

    pub fn is_put_at(&mut self, at: Rect) {
        let length = |length: i32| u32::try_from(length).ok().filter(|length| *length > 0);

        self.put_at = at;
        self.pending = Configured {
            width: length(at.size.width),
            height: length(at.size.height),
            states: States {
                is_active: true,
                ..States::default()
            },
            ..Configured::default()
        };
    }

    fn is_ours(&self, surface: &WlSurface) -> bool {
        self.surface.as_ref() == Some(surface)
    }

    pub fn repeat_what_is_held(&mut self, now: Instant) {
        let (Some(repeat), Some(every)) = (&mut self.repeat, self.every) else {
            return;
        };

        if now < repeat.next {
            return;
        }

        let code = repeat.code;

        repeat.next = (repeat.next + every).max(now);
        self.stroke(code, Stroke::Repeat);
    }

    fn stroke(&mut self, code: u32, stroke: Stroke) {
        if let Some(event) = self
            .keys
            .once_read()
            .and_then(|keys| keys.stroked(code, stroke))
        {
            self.events.push(Event::Key(event));
        }
    }
}

impl Dispatch<WlRegistry, Offers> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        base: &XdgWmBase,
        event: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        _: &XdgSurface,
        event: xdg_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            state.is_configured = true;
            state.pending.serial = serial;
            state.events.push(Event::Configured(state.pending));
        }
    }
}

impl State {
    fn is_placed(&mut self, serial: u32, (width, height): (u32, u32)) {
        self.is_configured = true;
        self.pending = Configured {
            serial,
            width: Some(width).filter(|width| *width > 0),
            height: Some(height).filter(|height| *height > 0),
            states: States {
                is_full_screen: true,
                is_active: true,
                ..States::default()
            },
            ..Configured::default()
        };
        self.events.push(Event::Configured(self.pending));
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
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
            } => state.is_placed(serial, (width, height)),

            zwlr_layer_surface_v1::Event::Closed => {
                state.is_configured = true;
                state.events.push(Event::CloseAsked);
            }

            _ => {}
        }
    }
}

impl Dispatch<VdeShellSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &VdeShellSurfaceV1,
        event: vde_shell_surface_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_shell_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                state.is_placed(serial, (width, height));
            }

            vde_shell_surface_v1::Event::Crowded { is } => {
                state.is_crowded = is != 0;
            }

            vde_shell_surface_v1::Event::Closed => {
                state.is_configured = true;
                state.events.push(Event::CloseAsked);
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                let length = |length: i32| u32::try_from(length).ok().filter(|length| *length > 0);

                state.pending.width = length(width);
                state.pending.height = length(height);
                state.pending.states = states_in(&states);
            }

            xdg_toplevel::Event::ConfigureBounds { width, height } => {
                let length = |length: i32| u32::try_from(length).ok().filter(|length| *length > 0);

                state.pending.at_most = length(width).zip(length(height));
            }

            xdg_toplevel::Event::WmCapabilities { capabilities } => {
                let has = |wanted: xdg_toplevel::WmCapabilities| {
                    numbers(&capabilities).any(|number| number == wanted as u32)
                };

                state.pending.can = Can {
                    maximize: has(xdg_toplevel::WmCapabilities::Maximize),
                    minimize: has(xdg_toplevel::WmCapabilities::Minimize),
                    show_a_menu: has(xdg_toplevel::WmCapabilities::WindowMenu),
                };
            }

            xdg_toplevel::Event::Close => state.events.push(Event::CloseAsked),
            _ => {}
        }
    }
}

impl Dispatch<WlSurface, ()> for State {
    fn event(
        state: &mut Self,
        surface: &WlSurface,
        event: wl_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = event
            && state.is_ours(surface)
            && !state.has_fractional_scale
        {
            let scale = factor.max(1) as u32 * SCALE_ONE;

            state.scale = scale;
            state.events.push(Event::Scaled(scale));
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.scale = scale;
            state.events.push(Event::Scaled(scale));
        }
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.events.push(Event::Seen);
        }
    }
}

impl Dispatch<WlBuffer, u64> for State {
    fn event(
        state: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        buffer: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.events.push(Event::Freed { buffer: *buffer });
        }
    }
}

impl Dispatch<WpPresentationFeedback, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation_feedback::Event::Presented {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
            ..
        } = event
        {
            let seconds = u64::from(tv_sec_hi) << 32 | u64::from(tv_sec_lo);

            state.events.push(Event::Presented {
                nanoseconds: seconds * 1_000_000_000 + u64::from(tv_nsec),
            });
        }
    }
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufFeedbackV1,
        event: zwp_linux_dmabuf_feedback_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_linux_dmabuf_feedback_v1::Event::MainDevice { device } => {
                state.was_card_told_anew |= state.main_device.is_some();
                state.main_device = device.try_into().ok().map(u64::from_ne_bytes);
            }

            zwp_linux_dmabuf_feedback_v1::Event::FormatTable { fd, size }
                if size <= LARGEST_TABLE =>
            {
                let mut table = vec![0; size as usize];

                if File::from(fd).read_exact_at(&mut table, 0).is_ok() {
                    state.layouts = layouts_in(&table);
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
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

        if has.contains(wl_seat::Capability::Keyboard) {
            if state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(queue, ()));
            }
        } else if let Some(keyboard) = state.keyboard.take() {
            keyboard.release();
            state.repeat = None;
        }

        if has.contains(wl_seat::Capability::Pointer) {
            if state.pointer.is_none() {
                let pointer = seat.get_pointer(queue, ());

                state.shape = state
                    .shapes
                    .as_ref()
                    .map(|shapes| shapes.get_pointer(&pointer, queue, ()));
                state.hold = state
                    .gestures
                    .as_ref()
                    .map(|gestures| gestures.get_hold_gesture(&pointer, queue, ()));
                state.pointer = Some(pointer);
            }
        } else if let Some(pointer) = state.pointer.take() {
            if let Some(shape) = state.shape.take() {
                shape.destroy();
            }

            if let Some(hold) = state.hold.take() {
                hold.destroy();
            }

            pointer.release();
        }

        if has.contains(wl_seat::Capability::Touch) {
            if state.touch.is_none() {
                state.touch = Some(seat.get_touch(queue, ()));
            }
        } else if let Some(touch) = state.touch.take() {
            if let Some(cancelled) = state.touched.cancel() {
                state.events.push(Event::Touch(cancelled));
            }

            touch.release();
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } if size <= LARGEST_KEYMAP => {
                let mut keymap = vec![0; size as usize];

                if File::from(fd).read_exact_at(&mut keymap, 0).is_ok() {
                    if keymap.last() == Some(&0) {
                        keymap.pop();
                    }

                    state.keys.begin_to_read(keymap);
                }
            }

            wl_keyboard::Event::Enter { surface, .. } => {
                state.has_the_keys = state.is_ours(&surface);

                if !state.has_the_keys {
                    return;
                }

                state.events.push(Event::Focused(true));
            }

            wl_keyboard::Event::Leave { surface, .. } if state.is_ours(&surface) => {
                state.has_the_keys = false;
                state.repeat = None;

                state.keys.forget_what_is_composed();
                state.events.push(Event::Focused(false));
            }

            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(pressed),
                ..
            } if state.has_the_keys => {
                if pressed == wl_keyboard::KeyState::Released {
                    if state.repeat.as_ref().is_some_and(|held| held.code == key) {
                        state.repeat = None;
                    }

                    state.stroke(key, Stroke::Release);
                    return;
                }

                state.pressed.record_key(serial);

                let repeats = state.keys.once_read().is_some_and(|keys| keys.repeats(key));

                if repeats && state.every.is_some() {
                    state.repeat = Some(Repeat {
                        code: key,
                        next: Instant::now() + state.delay,
                    });
                }

                state.stroke(key, Stroke::Press);
            }

            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                let held = state.keys.hold(Weights {
                    pressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                });

                if state.has_the_keys {
                    state.events.extend(held.map(Event::Held));
                }
            }

            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                state.every = u32::try_from(rate)
                    .ok()
                    .filter(|rate| *rate > 0)
                    .map(|rate| Duration::from_secs(1) / rate);
                state.delay = Duration::from_millis(u64::try_from(delay).unwrap_or(0));
            }

            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        pointer: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface_x,
                surface_y,
                surface,
            } => {
                state.is_pointed_at = state.is_ours(&surface);

                if !state.is_pointed_at {
                    return;
                }

                state.entered = Some(serial);
                state.events.push(Event::Pointer(Pointed::Moved {
                    x: surface_x,
                    y: surface_y,
                }));
            }

            wl_pointer::Event::Leave { surface, .. } => {
                if state.is_ours(&surface) {
                    state.is_pointed_at = false;
                    state.events.push(Event::Pointer(Pointed::Left));
                }
            }

            _ if !state.is_pointed_at => {}

            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.events.push(Event::Pointer(Pointed::Moved {
                    x: surface_x,
                    y: surface_y,
                }));
            }

            wl_pointer::Event::Button {
                serial,
                time,
                button,
                state: WEnum::Value(pressed),
            } => {
                let Some(button) = button_of(button) else {
                    return;
                };

                if pressed == ButtonState::Pressed {
                    state.pressed.record_pointer(serial);
                }

                state
                    .events
                    .push(Event::Pointer(if pressed == ButtonState::Pressed {
                        Pointed::Pressed { button, at: time }
                    } else {
                        Pointed::Released { button }
                    }));
            }

            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                state.scrolled.has_moved = true;

                match axis {
                    Axis::HorizontalScroll => state.scrolled.across += value,
                    _ => state.scrolled.down += value,
                }

                if pointer.version() < 5 {
                    state.scroll();
                }
            }

            wl_pointer::Event::AxisValue120 {
                axis: WEnum::Value(axis),
                value120,
            } => {
                let steps = f64::from(value120) / STEP;

                match axis {
                    Axis::HorizontalScroll => state.scrolled.steps_across += steps,
                    _ => state.scrolled.steps_down += steps,
                }
            }

            wl_pointer::Event::AxisDiscrete {
                axis: WEnum::Value(axis),
                discrete,
            } => match axis {
                Axis::HorizontalScroll => state.scrolled.steps_across += f64::from(discrete),
                _ => state.scrolled.steps_down += f64::from(discrete),
            },

            wl_pointer::Event::AxisSource {
                axis_source: WEnum::Value(source),
            } => {
                state.scrolled.is_smooth =
                    matches!(source, AxisSource::Finger | AxisSource::Continuous);
                state.scrolled.is_by_a_finger = source == AxisSource::Finger;
            }

            wl_pointer::Event::AxisStop {
                axis: WEnum::Value(Axis::VerticalScroll),
                ..
            } => state.scrolled.has_stopped = true,

            wl_pointer::Event::Frame => state.scroll(),
            _ => {}
        }
    }
}

impl Dispatch<ZwpPointerGestureHoldV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGestureHoldV1,
        event: zwp_pointer_gesture_hold_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_pointer_gesture_hold_v1::Event::Begin { surface, .. } = event
            && state.is_ours(&surface)
        {
            state.events.push(Event::Pointer(Pointed::Scrolled {
                across: 0.0,
                down: 0.0,
                is_smooth: true,
            }));
        }
    }
}

impl Dispatch<WlTouch, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlTouch,
        event: wl_touch::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_touch::Event::Down {
                serial,
                time,
                surface,
                id,
                x,
                y,
            } => {
                let is_ours = state.is_ours(&surface);

                if is_ours {
                    state.pressed.record_pointer(serial);
                }

                state.touched.down(id, x, y, time, is_ours);
            }

            wl_touch::Event::Up { id, .. } => {
                state.touched.up(id);
            }

            wl_touch::Event::Motion { id, x, y, .. } => {
                state.touched.moved(id, x, y);
            }

            wl_touch::Event::Frame => {
                state
                    .events
                    .extend(state.touched.frame().into_iter().map(Event::Touch));
            }

            wl_touch::Event::Cancel => {
                if let Some(cancelled) = state.touched.cancel() {
                    state.events.push(Event::Touch(cancelled));
                }
            }

            _ => {}
        }
    }
}

impl State {
    fn scroll(&mut self) {
        let scrolled = std::mem::take(&mut self.scrolled);

        if scrolled.has_stopped && scrolled.is_by_a_finger {
            self.events.push(Event::Pointer(Pointed::Lifted));
        }

        if !scrolled.has_moved && scrolled.steps_across == 0.0 && scrolled.steps_down == 0.0 {
            return;
        }

        let lines = |steps: f64, moved: f64| {
            if steps == 0.0 {
                moved / PIXELS_A_LINE
            } else {
                steps * LINES_A_NOTCH
            }
        };
        let across = lines(scrolled.steps_across, scrolled.across);
        let down = lines(scrolled.steps_down, scrolled.down);

        if across != 0.0 || down != 0.0 {
            self.events.push(Event::Pointer(Pointed::Scrolled {
                across,
                down,
                is_smooth: scrolled.is_smooth,
            }));
        }
    }
}

impl Dispatch<WlDataSource, OfATab> for State {
    fn event(
        state: &mut Self,
        _: &WlDataSource,
        event: wl_data_source::Event,
        _: &OfATab,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Target { mime_type } => {
                state.is_wanted = mime_type.is_some_and(|kind| !kind.is_empty());
            }

            wl_data_source::Event::DndDropPerformed => {
                state.has_dropped = true;

                if state.is_wanted {
                    state.events.push(Event::Carried(Carried::Taken));
                }
            }

            wl_data_source::Event::DndFinished | wl_data_source::Event::Cancelled => {
                if let Some(carrier) = state.carrier.take() {
                    if state.has_dropped && !state.is_wanted {
                        state.spent = Some(carrier);
                    } else {
                        carrier.let_go();
                    }
                }

                state.events.push(Event::Carried(Carried::Over));
            }

            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, OfACard> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &OfACard,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let how = match event {
            wl_data_source::Event::DndFinished => Carried::Taken,
            wl_data_source::Event::Cancelled => Carried::Over,
            _ => return,
        };

        source.destroy();
        state.events.push(Event::Carried(how));
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for State {
    fn event(
        state: &mut Self,
        asked: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            if let (Some(activation), Some(surface)) = (&state.activation, &state.surface) {
                activation.activate(token, surface);
            }

            asked.destroy();
        }
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let ext_background_effect_manager_v1::Event::Capabilities { flags } = event else {
            return;
        };
        let can_blur = matches!(flags, WEnum::Value(flags) if flags.contains(Capability::Blur));

        if std::mem::replace(&mut state.can_blur, can_blur) != can_blur {
            state.events.push(Event::Recoloured);
        }
    }
}

delegate_noop!(State: VdeAskingV1);
delegate_noop!(State: XdgWmDialogV1);
delegate_noop!(State: ZwpPointerGesturesV1);
delegate_noop!(State: ZwpKeyboardShortcutsInhibitManagerV1);
delegate_noop!(State: ignore ZwpKeyboardShortcutsInhibitorV1);
delegate_noop!(State: XdgDialogV1);
delegate_noop!(State: ZxdgImporterV2);
delegate_noop!(State: ignore ZxdgImportedV2);
delegate_noop!(State: ZwlrLayerShellV1);
delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlRegion);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: WlDataDeviceManager);
delegate_noop!(State: WpViewporter);
delegate_noop!(State: WpViewport);
delegate_noop!(State: WpFractionalScaleManagerV1);
delegate_noop!(State: WpCursorShapeManagerV1);
delegate_noop!(State: WpCursorShapeDeviceV1);
delegate_noop!(State: ZwpPrimarySelectionDeviceManagerV1);
delegate_noop!(State: ZwpTextInputManagerV3);
delegate_noop!(State: XdgActivationV1);
delegate_noop!(State: WpAlphaModifierV1);
delegate_noop!(State: WpAlphaModifierSurfaceV1);
delegate_noop!(State: ExtBackgroundEffectSurfaceV1);
delegate_noop!(State: XdgToplevelDragManagerV1);
delegate_noop!(State: XdgToplevelDragV1);
delegate_noop!(State: ignore WpPresentation);
delegate_noop!(State: ignore ZwpLinuxDmabufV1);
delegate_noop!(State: ignore ZwpLinuxBufferParamsV1);
delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: VdeShellV1);
delegate_noop!(State: ignore VdeHandsV1);
delegate_noop!(State: VdeWindowActionsV1);

fn layouts_in(table: &[u8]) -> Vec<(u32, u64)> {
    table
        .as_chunks::<16>()
        .0
        .iter()
        .map(|entry| {
            let [f0, f1, f2, f3, _, _, _, _, modifier @ ..] = *entry;

            (
                u32::from_ne_bytes([f0, f1, f2, f3]),
                u64::from_ne_bytes(modifier),
            )
        })
        .collect()
}

fn numbers(bytes: &[u8]) -> impl Iterator<Item = u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|number| u32::from_ne_bytes([number[0], number[1], number[2], number[3]]))
}

fn states_in(bytes: &[u8]) -> States {
    let has = |wanted: xdg_toplevel::State| numbers(bytes).any(|number| number == wanted as u32);

    States {
        is_maximized: has(xdg_toplevel::State::Maximized),
        is_full_screen: has(xdg_toplevel::State::Fullscreen),
        is_active: has(xdg_toplevel::State::Activated),
        is_suspended: has(xdg_toplevel::State::Suspended),
        tiled: Sides {
            left: has(xdg_toplevel::State::TiledLeft),
            right: has(xdg_toplevel::State::TiledRight),
            top: has(xdg_toplevel::State::TiledTop),
            bottom: has(xdg_toplevel::State::TiledBottom),
        },
    }
}

const fn button_of(code: u32) -> Option<PointerButton> {
    match code {
        0x110 => Some(PointerButton::Left),
        0x111 => Some(PointerButton::Right),
        0x112 => Some(PointerButton::Middle),
        0x113 | 0x116 => Some(PointerButton::Back),
        0x114 | 0x115 => Some(PointerButton::Forward),
        _ => None,
    }
}
