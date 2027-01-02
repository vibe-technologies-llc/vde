use std::{
    io,
    os::{fd::BorrowedFd, unix::net::UnixStream},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use vde_core::{DmaBuf, Pixels, Rect, Secret};
use vde_protocol::{
    client::{
        vde_asking_v1::VdeAskingV1,
        vde_hands_v1::VdeHandsV1,
        vde_shell_v1::{self, VdeShellV1},
    },
    session_management::client::xdg_session_manager_v1::Reason,
};
use wayland_client::{
    Connection, Proxy,
    backend::WaylandError,
    protocol::{
        wl_compositor::WlCompositor,
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_seat::WlSeat,
        wl_shm::WlShm,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    wp::{
        alpha_modifier::v1::client::wp_alpha_modifier_v1::WpAlphaModifierV1,
        cursor_shape::v1::client::{
            wp_cursor_shape_device_v1::Shape, wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
        fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        keyboard_shortcuts_inhibit::zv1::client::{
            zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
            zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1,
        },
        linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
        presentation_time::client::wp_presentation::WpPresentation,
        primary_selection::zv1::client::zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
        text_input::zv3::client::zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        viewporter::client::wp_viewporter::WpViewporter,
    },
    xdg::{
        activation::v1::client::xdg_activation_v1::XdgActivationV1,
        dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1,
        foreign::zv2::client::zxdg_importer_v2::ZxdgImporterV2,
        shell::client::{
            xdg_toplevel::{ResizeEdge, XdgToplevel},
            xdg_wm_base::XdgWmBase,
        },
        toplevel_drag::v1::client::xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1,
    },
};

use crate::{
    Arrived, Buffer, Canvas, Carrier, Clipboard, Error, Event, Files, Gift, Hung, Result, Sides,
    Waker,
    buffer::{Brightness, Maker},
    carrying::{OfACard, OfATab, Seen, kind_of_a_card, kind_of_a_tab},
    clerk::{Addressee, Clerk, Writes},
    colouring::Colouring,
    given::Given,
    hearing::{Globals, Queue},
    keyboard::SetTo,
    miniatures::Miniatures,
    nameplate::Nameplate,
    places::KnownPlace,
    pointer::{Pointer, Themes, scale_factor_of},
    popup::Spot,
    state::{Pressed, State},
    station::{Bearing, Frame, Screen, Station},
};

pub const SCALE_ONE: u32 = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerShape {
    #[default]
    Arrow,
    Text,
    Hand,
    Resize(Sides),
    Hidden,
    Named(Shape),
}

impl PointerShape {
    pub fn named(name: &str) -> Option<Self> {
        Some(Self::Named(match name {
            "default" | "left_ptr" => Shape::Default,
            "context-menu" => Shape::ContextMenu,
            "help" => Shape::Help,
            "pointer" | "hand" => Shape::Pointer,
            "progress" => Shape::Progress,
            "wait" => Shape::Wait,
            "cell" => Shape::Cell,
            "crosshair" => Shape::Crosshair,
            "text" | "xterm" => Shape::Text,
            "vertical-text" => Shape::VerticalText,
            "alias" => Shape::Alias,
            "copy" => Shape::Copy,
            "move" => Shape::Move,
            "no-drop" => Shape::NoDrop,
            "not-allowed" => Shape::NotAllowed,
            "grab" => Shape::Grab,
            "grabbing" => Shape::Grabbing,
            "e-resize" => Shape::EResize,
            "n-resize" => Shape::NResize,
            "ne-resize" => Shape::NeResize,
            "nw-resize" => Shape::NwResize,
            "s-resize" => Shape::SResize,
            "se-resize" => Shape::SeResize,
            "sw-resize" => Shape::SwResize,
            "w-resize" => Shape::WResize,
            "ew-resize" => Shape::EwResize,
            "ns-resize" => Shape::NsResize,
            "nesw-resize" => Shape::NeswResize,
            "nwse-resize" => Shape::NwseResize,
            "col-resize" => Shape::ColResize,
            "row-resize" => Shape::RowResize,
            "all-scroll" => Shape::AllScroll,
            "zoom-in" => Shape::ZoomIn,
            "zoom-out" => Shape::ZoomOut,
            _ => return None,
        }))
    }

    pub(crate) fn shape(self) -> Option<Shape> {
        Some(match self {
            Self::Hidden => return None,
            Self::Arrow => Shape::Default,
            Self::Text => Shape::Text,
            Self::Hand => Shape::Pointer,
            Self::Named(shape) => shape,

            Self::Resize(sides) => match edge_of(sides) {
                ResizeEdge::Top => Shape::NResize,
                ResizeEdge::Bottom => Shape::SResize,
                ResizeEdge::Left => Shape::WResize,
                ResizeEdge::Right => Shape::EResize,
                ResizeEdge::TopLeft => Shape::NwResize,
                ResizeEdge::TopRight => Shape::NeResize,
                ResizeEdge::BottomLeft => Shape::SwResize,
                ResizeEdge::BottomRight => Shape::SeResize,
                _ => Shape::Default,
            },
        })
    }
}

#[derive(Clone, Debug)]
pub struct Wire {
    pub(crate) connection: Connection,
    set_to: SetTo,
    clerk: Clerk,
    themes: Themes,
}

#[derive(Debug, Default)]
pub struct Opening<'a> {
    pub app_id: &'a str,
    pub title: &'a str,
    pub token: Option<String>,
    pub hung: Option<Hung>,
}

impl Wire {
    pub fn reached(set_to: SetTo) -> Result<Self> {
        Connection::connect_to_env()
            .map(|connection| Self {
                clerk: Clerk::at(&connection),
                themes: Themes::at(&connection),
                connection,
                set_to,
            })
            .map_err(|source| Error::NoCompositor { source })
    }

    pub fn over(stream: UnixStream, set_to: SetTo) -> Result<Self> {
        Connection::from_socket(stream)
            .map(|connection| Self {
                clerk: Clerk::at(&connection),
                themes: Themes::at(&connection),
                connection,
                set_to,
            })
            .map_err(|source| Error::NoCompositor { source })
    }

    #[must_use]
    pub fn writing(self, what: Writes) -> Self {
        self.clerk.writes(what);
        self
    }
}

enum Role<'a> {
    Window(Option<(KnownPlace, Reason)>),
    Station(Station, Option<Screen>),
    Popup(&'a Window, Spot),
    Dialog(&'a Window),
}

pub struct Window {
    queue: Queue<State>,
    state: State,
    canvas: Canvas,
    top: Option<XdgToplevel>,
    seat: WlSeat,
    data_manager: WlDataDeviceManager,
    mailed: Receiver<Event>,
    primary: Option<ZwpPrimarySelectionDeviceManagerV1>,
    themes: Themes,
    pointer: Option<Pointer>,
    pointer_shape: Option<(PointerShape, u32, u32)>,
    arriving: Receiver<Arrived>,
    brought: Option<Receiver<Gift>>,
    connection: Connection,
    carriers: Option<XdgToplevelDragManagerV1>,
    shm: Option<WlShm>,
    carried: Option<Seen>,
    asking: Option<VdeAskingV1>,
    hands: Option<VdeHandsV1>,
    maker: Option<Maker>,
    chief: Option<ZwpKeyboardShortcutsInhibitManagerV1>,
    takes_all: Option<ZwpKeyboardShortcutsInhibitorV1>,
    farewell: Vec<Box<dyn FnOnce()>>,
    shell: Option<VdeShellV1>,
    miniatures: Miniatures,
    nameplate: Nameplate,
}

impl Window {
    pub fn open(wire: &Wire, opening: Opening<'_>) -> Result<Self> {
        Self::open_as(wire, opening, Role::Window(None), None)
    }

    pub fn open_where_it_was(
        wire: &Wire,
        opening: Opening<'_>,
        place: Option<KnownPlace>,
    ) -> Result<Self> {
        let place = place.map(|place| (place, Reason::Launch));

        Self::open_as(wire, opening, Role::Window(place), None)
    }

    pub fn opened_again(&self, wire: &Wire, opening: Opening<'_>) -> Result<Self> {
        let place = self
            .state
            .known_place
            .as_ref()
            .and_then(KnownPlace::held_on)
            .map(|place| (place, Reason::Recover));

        Self::open_as(wire, opening, Role::Window(place), Some(self.waker()))
    }

    pub fn station(
        wire: &Wire,
        opening: Opening<'_>,
        station: Station,
        screen: Option<Screen>,
    ) -> Result<Self> {
        Self::open_as(wire, opening, Role::Station(station, screen), None)
    }

    pub fn popup(&self, spot: Spot) -> Result<Self> {
        Self::open_as(
            &self.wire(),
            Opening::default(),
            Role::Popup(self, spot),
            None,
        )
    }

    pub fn dialog(&self, app_id: &str, title: &str) -> Result<Self> {
        let opening = Opening {
            app_id,
            title,
            token: None,
            hung: None,
        };

        Self::open_as(
            &self.wire(),
            opening,
            Role::Dialog(self),
            Some(self.waker()),
        )
    }

    pub fn has_its_card_at(&self, card: Rect) {
        self.canvas.frame.has_its_card_at(card);
    }

    pub fn asks_for_the_keys(&self, wanted: bool) {
        self.canvas.frame.asks_for_the_keys(wanted);
    }

    pub fn bears_itself(&self, thickness: u32, bearing: Bearing) {
        self.canvas.frame.bears_itself(thickness, bearing);
    }

    pub fn hides_its_keys(&self) {
        self.canvas.frame.hides_its_keys();
    }

    pub fn stays(&self, wanted: bool) {
        self.canvas.frame.stays(wanted);
    }

    pub fn put_anew(&self, spot: Spot) -> bool {
        match &self.canvas.frame {
            Frame::Popup(raised) => spot.taken_anew(raised, &self.queue.handle()),
            _ => false,
        }
    }

    pub const fn can_blur(&self) -> bool {
        self.state.can_blur
    }

    pub const fn can_show_windows(&self) -> bool {
        self.miniatures.are_offered()
    }

    pub fn shows_windows(&mut self, windows: &[(String, Rect)]) {
        self.miniatures
            .show(windows, &self.canvas.surface, &self.queue.handle());
    }

    pub fn takes_all_keys(&mut self, does: bool) {
        if !does {
            if let Some(taken) = self.takes_all.take() {
                taken.destroy();
            }
        } else if self.takes_all.is_none() {
            self.takes_all = self.chief.as_ref().map(|chief| {
                chief.inhibit_shortcuts(&self.canvas.surface, &self.seat, &self.queue.handle(), ())
            });
        }
    }

    pub const fn is_pointed_at(&self) -> bool {
        self.state.is_pointed_at
    }

    pub const fn has_the_keys(&self) -> bool {
        self.state.has_the_keys
    }

    pub fn is_composing(&self) -> bool {
        self.state.clerk.is_composing_on(self.surface())
    }

    pub fn is_offered_to(&self) -> bool {
        self.state.clerk.is_offered_to(self.surface())
    }

    pub const fn is_crowded(&self) -> bool {
        self.state.is_crowded
    }

    pub fn put_at(&self) -> Rect {
        self.state.put_at
    }

    fn open_as(
        wire: &Wire,
        opening: Opening<'_>,
        role: Role<'_>,
        wakes: Option<Waker>,
    ) -> Result<Self> {
        let Opening {
            app_id,
            title,
            token,
            hung,
        } = opening;
        let connection = wire.connection.clone();
        let mut farewell: Vec<Box<dyn FnOnce()>> = Vec::new();

        let (globals, mut queue) = Globals::offered::<State>(&connection)
            .map_err(|source| Error::NoRegistry { source })?;
        let handle = queue.handle();
        let (arrived, arriving) = channel();
        let waker = match wakes {
            Some(waker) => waker,
            None => Waker::new()?,
        };

        let pressed = match &role {
            Role::Popup(of, _) => of.state.pressed.clone(),
            Role::Window(_) | Role::Dialog(_) | Role::Station(_, _) => Pressed::default(),
        };
        let mut state = State::new(arrived, waker, wire.set_to, wire.clerk.clone(), pressed);

        let compositor: WlCompositor = globals
            .bind(&handle, 4..=6, ())
            .map_err(|_| missing("wl_compositor"))?;

        state.shapes = globals
            .bind::<WpCursorShapeManagerV1, _, _>(&handle, 1..=1, ())
            .ok();

        state.gestures = globals
            .bind::<ZwpPointerGesturesV1, _, _>(&handle, 3..=3, ())
            .ok();

        let pointer = (state.shapes.is_none() && wire.themes.prepare(&globals))
            .then(|| Pointer::new(wire.themes.clone(), compositor.create_surface(&handle, ())));

        let seat: WlSeat = globals
            .bind(&handle, 5..=9, ())
            .map_err(|_| missing("wl_seat"))?;
        let data_manager: WlDataDeviceManager = globals
            .bind(&handle, 3..=3, ())
            .map_err(|_| missing("wl_data_device_manager"))?;

        let surface = compositor.create_surface(&handle, ());
        let based = || {
            globals
                .bind::<XdgWmBase, _, _>(&handle, 1..=6, ())
                .map_err(|_| missing("xdg_wm_base"))
        };

        let (frame, top) = match role {
            Role::Station(station, screen) => {
                (station.taken(screen, &surface, &globals, &handle)?, None)
            }

            Role::Popup(of, spot) => {
                let base = based()?;
                let raised = spot.taken(
                    (&of.canvas.frame, of.state.pressed.any()),
                    &surface,
                    (&base, &seat),
                    &handle,
                );

                farewell.push(Box::new(move || base.destroy()));
                (Frame::Popup(raised), None)
            }

            Role::Dialog(of) => {
                let base = based()?;
                let window = base.get_xdg_surface(&surface, &handle, ());
                let top = window.get_toplevel(&handle, ());

                top.set_app_id(app_id.to_owned());
                top.set_title(title.to_owned());
                top.set_parent(of.top.as_ref());
                farewell.push(Box::new(move || base.destroy()));

                if let Ok(dialogs) = globals.bind::<XdgWmDialogV1, _, _>(&handle, 1..=1, ()) {
                    let dialog = dialogs.get_xdg_dialog(&top, &handle, ());

                    dialog.set_modal();
                    farewell.push(Box::new(move || {
                        dialog.destroy();
                        dialogs.destroy();
                    }));
                }

                (Frame::Window(window), Some(top))
            }

            Role::Window(place) => {
                let base = based()?;
                let window = base.get_xdg_surface(&surface, &handle, ());
                let top = window.get_toplevel(&handle, ());

                top.set_app_id(app_id.to_owned());
                top.set_title(title.to_owned());
                farewell.push(Box::new(move || base.destroy()));

                if let Some(hung) = hung {
                    hung.from.hang(&top, hung.at);
                }

                if let Some((place, reason)) = place {
                    if let Some(leaves) = place.asked_for(reason, &top, &globals, &handle) {
                        farewell.push(Box::new(leaves));
                    }

                    state.known_place = Some(place);
                }

                (Frame::Window(window), Some(top))
            }
        };

        let viewport = globals
            .bind::<WpViewporter, _, _>(&handle, 1..=1, ())
            .ok()
            .map(|viewporter| viewporter.get_viewport(&surface, &handle, ()));

        if viewport.is_some()
            && let Ok(scales) = globals.bind::<WpFractionalScaleManagerV1, _, _>(&handle, 1..=1, ())
        {
            let scale = scales.get_fractional_scale(&surface, &handle, ());

            farewell.push(Box::new(move || {
                scale.destroy();
                scales.destroy();
            }));
            state.has_fractional_scale = true;
        }

        let maker = globals
            .bind::<ZwpLinuxDmabufV1, _, _>(&handle, 4..=4, ())
            .ok()
            .map(|from| {
                let feedback = from.get_default_feedback(&handle, ());

                farewell.push(Box::new(move || feedback.destroy()));
                Maker { from, last: 0 }
            });

        let veil = globals
            .bind::<WpAlphaModifierV1, _, _>(&handle, 1..=1, ())
            .ok()
            .map(|modifier| {
                let veil = modifier.get_surface(&surface, &handle, ());

                farewell.push(Box::new(move || modifier.destroy()));
                veil
            });

        let background_effect = globals
            .bind::<ExtBackgroundEffectManagerV1, _, _>(&handle, 1..=1, ())
            .ok()
            .map(|manager| {
                let effect = manager.get_background_effect(&surface, &handle, ());

                farewell.push(Box::new(move || manager.destroy()));
                effect
            });

        state.colouring = Colouring::of(&globals, &surface, &handle);

        let primary = globals
            .bind::<ZwpPrimarySelectionDeviceManagerV1, _, _>(&handle, 1..=1, ())
            .ok();
        let inputs = globals
            .bind::<ZwpTextInputManagerV3, _, _>(&handle, 1..=1, ())
            .ok();

        let carriers = globals
            .bind::<XdgToplevelDragManagerV1, _, _>(&handle, 1..=1, ())
            .ok();

        let shm = globals.bind::<WlShm, _, _>(&handle, 1..=1, ()).ok();
        let shell = globals.bind::<VdeShellV1, _, _>(&handle, 1..=11, ()).ok();
        let miniatures = Miniatures::of(globals.bind::<VdeShellV1, _, _>(&handle, 1..=1, ()).ok());
        let chief = globals
            .bind::<ZwpKeyboardShortcutsInhibitManagerV1, _, _>(&handle, 1..=1, ())
            .ok();

        state.activation = bound_activation(&globals, &queue);

        if let (Some(activation), Some(token)) = (&state.activation, token) {
            activation.activate(token, &surface);
        }

        let canvas = Canvas {
            connection: connection.clone(),
            surface: surface.clone(),
            frame,
            viewport,
            presentation: globals
                .bind::<WpPresentation, _, _>(&handle, 1..=1, ())
                .ok(),
            veil,
            background_effect,
            painted: state.colouring.as_ref().map(Colouring::painted),
            compositor,
            queue: handle,
            acknowledged: None,
            behind: Vec::new(),
            blurred: Vec::new(),
            taking: None,
        };

        let (mail, mailed) = channel();

        wire.clerk.serve(
            Addressee {
                surface: surface.clone(),
                mail,
                arrived: state.arrived.clone(),
                waker: state.waker.clone(),
                takes_cards: false,
                brings: None,
            },
            &seat,
            &data_manager,
            primary.as_ref(),
            inputs.as_ref(),
        );

        if let Some(inputs) = inputs {
            inputs.destroy();
        }

        let nameplate = if top.is_some() {
            Nameplate::on(&surface, &globals, &queue.handle())
        } else {
            Nameplate::default()
        };

        surface.commit();
        state.surface = Some(surface);

        while !state.is_configured {
            queue
                .hear(&mut state)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(Self {
            queue,
            state,
            canvas,
            top,
            seat,
            data_manager,
            mailed,
            primary,
            themes: wire.themes.clone(),
            pointer,
            pointer_shape: None,
            arriving,
            brought: None,
            connection,
            carriers,
            shm,
            carried: None,
            asking: None,
            hands: None,
            maker,
            chief,
            takes_all: None,
            farewell,
            shell,
            miniatures,
            nameplate,
        })
    }

    pub fn canvas(&self) -> Canvas {
        self.canvas.clone()
    }

    pub fn wire(&self) -> Wire {
        Wire {
            connection: self.connection.clone(),
            set_to: self.state.keys.set_to,
            clerk: self.state.clerk.clone(),
            themes: self.themes.clone(),
        }
    }

    pub fn nameplate(&self) -> Nameplate {
        self.nameplate.clone()
    }

    pub fn waker(&self) -> Waker {
        self.state.waker.clone()
    }

    pub fn layouts(&self, format: u32) -> Vec<u64> {
        self.state
            .layouts
            .iter()
            .filter(|(known, _)| *known == format)
            .map(|(_, modifier)| *modifier)
            .collect()
    }

    pub fn buffer(&mut self, drawn: &DmaBuf) -> Option<Buffer> {
        let maker = self.maker.as_mut()?;

        Some(maker.made(drawn, &self.canvas.queue))
    }

    pub fn takes_linear_light(&self) -> bool {
        self.state
            .colouring
            .as_ref()
            .is_some_and(Colouring::takes_linear_light)
    }

    pub fn light_shown(&self) -> Brightness {
        self.state
            .colouring
            .as_ref()
            .map_or(Brightness::UP_TO_WHITE, Colouring::light_shown)
    }

    pub fn shows_more_than_srgb(&self) -> bool {
        self.state
            .colouring
            .as_ref()
            .is_some_and(Colouring::shows_more_than_srgb)
    }

    pub const fn is_told_of_its_card_anew(&mut self) -> bool {
        std::mem::replace(&mut self.state.was_card_told_anew, false)
    }

    pub fn main_device(&self) -> Option<u64> {
        self.state.main_device
    }

    pub fn can_tell_the_time(&self) -> bool {
        self.canvas.presentation.is_some()
    }

    pub fn wait(&mut self, until: Option<Instant>) -> Result<Vec<Event>> {
        self.wait_for(until, None)
    }

    pub fn wait_for(
        &mut self,
        until: Option<Instant>,
        ready: Option<BorrowedFd<'_>>,
    ) -> Result<Vec<Event>> {
        self.dispatch()?;

        if self.state.events.is_empty() {
            self.sleep(&mut [], until, ready.as_slice())?;
            self.dispatch()?;
        }

        self.heard()
    }

    pub fn wait_with(
        &mut self,
        popup: &mut Self,
        until: Option<Instant>,
        ready: &[BorrowedFd<'_>],
    ) -> Result<(Vec<Event>, Vec<Event>)> {
        let of_its_own = self.wait_among(&mut [&mut *popup], until, ready)?;

        Ok((of_its_own, popup.heard()?))
    }

    pub fn wait_among(
        &mut self,
        others: &mut [&mut Self],
        until: Option<Instant>,
        ready: &[BorrowedFd<'_>],
    ) -> Result<Vec<Event>> {
        self.dispatch_all(others)?;

        let is_told_nothing = self.state.events.is_empty()
            && others.iter().all(|other| other.state.events.is_empty());

        if is_told_nothing {
            self.sleep(others, until, ready)?;
            self.dispatch_all(others)?;
        }

        self.heard()
    }

    pub fn hears_what_came(&mut self) -> Result<Vec<Event>> {
        self.heard()
    }

    fn dispatch_all(&mut self, others: &mut [&mut Self]) -> Result<bool> {
        let mut has_heard = self.dispatch()?;

        for other in others {
            has_heard |= other.dispatch()?;
        }

        Ok(has_heard)
    }

    fn heard(&mut self) -> Result<Vec<Event>> {
        if let Some((shape, entered, factor)) = self.pointer_shape
            && self.state.shape.is_none()
            && self.state.is_pointed_at
            && Some(entered) == self.state.entered
            && factor != scale_factor_of(self.state.scale)
        {
            self.point_with(shape);
        }

        let now = Instant::now();

        self.state.repeat_what_is_held(now);

        let (composed, others): (Vec<Event>, Vec<Event>) =
            self.mailed.try_iter().partition(Event::is_composed);

        self.state.events.splice(..0, composed);
        self.state.events.extend(others);
        self.state
            .events
            .extend(self.arriving.try_iter().map(Event::Arrived));
        self.flush()?;

        Ok(std::mem::take(&mut self.state.events))
    }

    fn sleep(
        &mut self,
        others: &mut [&mut Self],
        until: Option<Instant>,
        ready: &[BorrowedFd<'_>],
    ) -> Result<()> {
        self.flush()?;

        let Some(reading) = self.queue.prepare_read() else {
            return Ok(());
        };

        if self.dispatch_all(others)? {
            return Ok(());
        }

        self.flush()?;

        let of_the_others = others
            .iter()
            .filter_map(|other| other.state.repeat.as_ref())
            .map(|held| held.next);
        let of_its_own = self.state.repeat.as_ref().map(|held| held.next);

        let next = of_the_others.chain(of_its_own).chain(until).min();

        let longest = next.map(|next| {
            let left = next.saturating_duration_since(Instant::now());

            as_timespec(left)
        });

        let waker = self.state.waker.clone();
        let connection: BorrowedFd<'_> = reading.connection_fd();

        let mut watched = vec![
            PollFd::from_borrowed_fd(connection, PollFlags::IN),
            PollFd::from_borrowed_fd(waker.fd(), PollFlags::IN),
        ];

        watched.extend(
            ready
                .iter()
                .map(|ready| PollFd::from_borrowed_fd(*ready, PollFlags::IN)),
        );

        match poll(&mut watched, longest.as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}

            Err(error) => {
                return Err(Error::Waiting {
                    source: error.into(),
                });
            }
        }

        let has_come = !watched[0].revents().is_empty();
        let is_woken = !watched[1].revents().is_empty();

        if is_woken {
            waker.sleep_again();
        }

        if !has_come {
            return Ok(());
        }

        match reading.read() {
            Ok(_) => Ok(()),
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(source) => Err(Error::ConnectionLost { source }),
        }
    }

    fn dispatch(&mut self) -> Result<bool> {
        let of_its_own = self
            .queue
            .dispatch_pending(&mut self.state)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;
        let of_the_clerk = self.state.clerk.work()?;

        Ok(of_its_own + of_the_clerk > 0)
    }

    fn flush(&self) -> Result<()> {
        match self.connection.flush() {
            Ok(()) => Ok(()),
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(source) => Err(Error::ConnectionLost { source }),
        }
    }

    pub fn asks_the_person(&self) {
        if let Some(asking) = self.said_to_ask() {
            asking.ask(&self.canvas.surface);
            asking.destroy();
        }
    }

    pub fn waits_for_an_answer(&mut self) {
        const WAITS: u32 = 2;

        self.asking = self
            .said_to_ask()
            .filter(|asking| asking.version() >= WAITS);

        if let Some(asking) = &self.asking {
            asking.wait(&self.canvas.surface);
        }
    }

    pub fn hangs_at(&self, window: &str) {
        const HANGS: u32 = 3;

        if let Some(asking) = self
            .asking
            .as_ref()
            .filter(|asking| asking.version() >= HANGS)
        {
            asking.hang(&self.canvas.surface, window.to_owned());
        }
    }

    pub fn is_typed_with(&mut self, name: &str, kept_free: u32, (across, down): (u32, u32)) {
        if self.hands.is_none() {
            self.hands = self.said_to_have_hands();
        }

        if let Some(hands) = &self.hands {
            hands.lies(
                &self.canvas.surface,
                name.to_owned(),
                kept_free,
                across,
                down,
            );
        }
    }

    pub fn is_carried_as_a_keyboard(&self) {
        if let Some(hands) = &self.hands {
            hands.carry(&self.canvas.surface);
        }
    }

    fn said_to_have_hands(&self) -> Option<VdeHandsV1> {
        let handle = self.queue.handle();
        let (globals, _queue) = Globals::offered::<State>(&self.connection).ok()?;

        globals.bind::<VdeHandsV1, _, _>(&handle, 1..=1, ()).ok()
    }

    fn said_to_ask(&self) -> Option<VdeAskingV1> {
        let handle = self.queue.handle();
        let (globals, _queue) = Globals::offered::<State>(&self.connection).ok()?;

        globals.bind::<VdeAskingV1, _, _>(&handle, 1..=3, ()).ok()
    }

    pub fn belongs_to(&self, parent: &str) {
        let handle = self.queue.handle();
        let Some(top) = &self.top else {
            return;
        };
        let Ok((globals, _queue)) = Globals::offered::<State>(&self.connection) else {
            return;
        };

        let Ok(importer) = globals.bind::<ZxdgImporterV2, _, _>(&handle, 1..=1, ()) else {
            return;
        };

        if let Ok(dialogs) = globals.bind::<XdgWmDialogV1, _, _>(&handle, 1..=1, ()) {
            dialogs.get_xdg_dialog(top, &handle, ()).set_modal();
        }

        importer
            .import_toplevel(parent.to_owned(), &handle, ())
            .set_parent_of(&self.canvas.surface);
    }

    pub fn set_title(&self, title: &str) {
        const LONGEST: usize = 1024;

        let end = (0..=title.len().min(LONGEST))
            .rev()
            .find(|place| title.is_char_boundary(*place))
            .unwrap_or(0);

        if let Some(top) = &self.top {
            top.set_title(title[..end].to_owned());
        }
    }

    pub fn can_carry_windows(&self) -> bool {
        self.carriers.is_some()
    }

    pub fn carry_a_tab(&mut self, hangs_itself_at: Option<(i32, i32)>) -> Carrier {
        self.carry_a_tab_seen(hangs_itself_at, None)
    }

    pub fn carry_a_tab_seen(
        &mut self,
        hangs_itself_at: Option<(i32, i32)>,
        seen: Option<(&Pixels, (i32, i32))>,
    ) -> Carrier {
        if let Some(spent) = self.state.spent.take() {
            spent.let_go();
        }

        let handle = self.queue.handle();
        let source = self.data_manager.create_data_source(&handle, OfATab);

        source.offer(kind_of_a_tab());
        source.set_actions(DndAction::Move);

        let carrier = Carrier {
            window: self
                .carriers
                .as_ref()
                .map(|carriers| carriers.get_xdg_toplevel_drag(&source, &handle, ())),
            source,
        };

        if let (Some(at), Some(top)) = (hangs_itself_at, &self.top) {
            carrier.hang(top, at);
        }

        if let Some(serial) = self.state.pressed.pointed() {
            let picture = seen
                .zip(self.shm.as_ref())
                .and_then(|((pixels, from), shm)| {
                    Some((Seen::of(pixels, shm, &self.canvas)?, from))
                });

            self.state.clerk.start_a_drag(
                &carrier.source,
                (
                    self.surface(),
                    picture.as_ref().map(|(seen, _)| &seen.surface),
                ),
                serial,
            );

            if let Some((seen, from)) = picture {
                seen.show_from(from);
                self.carried = Some(seen);
            }
        }

        self.state.has_dropped = false;
        self.state.is_wanted = false;
        self.state.carrier = Some(carrier.clone());
        carrier
    }

    pub const fn is_what_is_carried_wanted(&self) -> bool {
        self.state.is_wanted
    }

    pub fn changes_what_is_carried(&mut self, pixels: &Pixels) -> bool {
        let has_changed = self
            .carried
            .as_mut()
            .zip(self.shm.as_ref())
            .is_some_and(|(seen, shm)| seen.changes_to(pixels, shm, &self.canvas));

        if has_changed {
            let _ = self.connection.flush();
        }

        has_changed
    }

    pub fn carry_a_card(&mut self, seen: Option<(&Pixels, (i32, i32))>) -> bool {
        let Some(serial) = self.state.pressed.pointed() else {
            return false;
        };
        let source = self
            .data_manager
            .create_data_source(&self.queue.handle(), OfACard);

        source.offer(kind_of_a_card());
        source.set_actions(DndAction::Move);

        let from = seen.map_or((0, 0), |(_, from)| from);

        self.carried = seen
            .zip(self.shm.as_ref())
            .and_then(|((pixels, _), shm)| Seen::of(pixels, shm, &self.canvas));
        self.state.clerk.start_a_drag(
            &source,
            (
                self.surface(),
                self.carried.as_ref().map(|seen| &seen.surface),
            ),
            serial,
        );

        if let Some(seen) = &self.carried {
            seen.show_from(from);
        }

        true
    }

    pub fn can_start_a_drag(&self) -> bool {
        self.state.pressed.pointed().is_some()
    }

    pub const fn was_let_go(&self) -> bool {
        self.state.has_dropped && !self.state.is_wanted
    }

    pub fn takes_cards(&self) {
        self.state.clerk.takes_cards(self.surface());
    }

    pub fn keeps_what_is_brought(&mut self) {
        let (brings, brought) = channel();

        self.state
            .clerk
            .keeps_what_is_brought(self.surface(), &brings);
        self.brought = Some(brought);
    }

    pub fn is_brought_something_to_keep(&self) -> bool {
        self.brought.is_some()
            && self
                .state
                .clerk
                .is_brought_something_to_keep(self.surface())
    }

    pub fn what_was_brought(&self) -> Option<Gift> {
        self.brought.as_ref()?.try_iter().last()
    }

    pub fn is_brought_a_card(&self) -> bool {
        self.state.clerk.is_brought_a_card(self.surface())
    }

    pub fn accept_the_drag(&mut self, accepts: bool) {
        self.state.clerk.accept_the_drag(self.surface(), accepts);
    }

    pub fn set_least_size(&self, width: u32, height: u32) {
        if let Some(top) = &self.top {
            top.set_min_size(width as i32, height as i32);
        }
    }

    pub fn start_moving(&self) {
        if let (Some(top), Some(serial)) = (&self.top, self.state.pressed.pointed()) {
            top._move(&self.seat, serial);
        } else if let Some(asking) = &self.asking {
            asking.carry(&self.canvas.surface);
        }
    }

    pub fn start_resizing(&self, sides: Sides) {
        if let (Some(top), Some(serial)) = (&self.top, self.state.pressed.pointed()) {
            top.resize(&self.seat, serial, edge_of(sides));
        }
    }

    pub fn show_menu(&self, x: i32, y: i32) {
        if let (Some(top), Some(serial)) = (&self.top, self.state.pressed.any()) {
            top.show_window_menu(&self.seat, serial, x, y);
        }
    }

    pub fn minimize(&self) {
        if let Some(top) = &self.top {
            top.set_minimized();
        }
    }

    pub fn send_behind(&self) {
        if let Some(shell) = self
            .shell
            .as_ref()
            .filter(|shell| shell.version() >= vde_shell_v1::REQ_SEND_BEHIND_SINCE)
        {
            shell.send_behind(self.surface());
        }
    }

    pub fn toggle_on_top(&self) {
        if let Some(shell) = self
            .shell
            .as_ref()
            .filter(|shell| shell.version() >= vde_shell_v1::REQ_TOGGLE_ON_TOP_SINCE)
        {
            shell.toggle_on_top(self.surface());
        }
    }

    pub fn maximize(&self, on: bool) {
        match &self.top {
            Some(top) if on => top.set_maximized(),
            Some(top) => top.unset_maximized(),
            None => {}
        }
    }

    pub fn fill_the_screen(&self, on: bool) {
        match &self.top {
            Some(top) if on => top.set_fullscreen(None),
            Some(top) => top.unset_fullscreen(),
            None => {}
        }
    }

    pub fn point_with(&mut self, shape: PointerShape) {
        let Some(entered) = self.state.entered.filter(|_| self.state.is_pointed_at) else {
            return;
        };
        let factor = scale_factor_of(self.state.scale);

        if self.pointer_shape == Some((shape, entered, factor)) {
            return;
        }

        self.pointer_shape = Some((shape, entered, factor));

        match (shape.shape(), &self.state.shape, &self.state.pointer) {
            (None, _, Some(pointer)) => pointer.set_cursor(entered, None, 0, 0),
            (Some(shape), Some(device), _) => device.set_shape(entered, shape),

            (Some(shape), None, Some(pointer)) => {
                if let Some(fallback) = &mut self.pointer {
                    fallback.show(&self.connection, pointer, entered, shape, factor);
                }
            }

            _ => {}
        }
    }

    pub fn copy(&mut self, clipboard: Clipboard, text: &str) {
        let Some(serial) = self.state.pressed.any() else {
            return;
        };
        let State { clerk, .. } = &self.state;

        match (clipboard, &self.primary) {
            (Clipboard::Clipboard, _) => {
                clerk.copy(&self.data_manager, Given::of_text(text), serial);
            }

            (Clipboard::Primary, Some(manager)) => {
                clerk.copy_as_primary(manager, Given::of_text(text), serial);
            }

            (Clipboard::Primary, None) => {}
        }
    }

    pub fn copy_a_secret(&mut self, secret: &Secret) {
        if let Some(serial) = self.state.pressed.any() {
            self.state
                .clerk
                .copy(&self.data_manager, Given::of_a_secret(secret), serial);
        }
    }

    pub fn copy_a_picture(&mut self, png: Arc<[u8]>) {
        if let Some(serial) = self.state.pressed.any() {
            self.state
                .clerk
                .copy(&self.data_manager, Given::of_a_picture(png), serial);
        }
    }

    pub fn takes_back_the_secret(&mut self) {
        if let Some(serial) = self.state.pressed.any() {
            self.state.clerk.takes_back_the_secret(serial);
        }
    }

    pub fn paste(&mut self, clipboard: Clipboard) -> Option<String> {
        let State {
            clerk,
            arrived,
            waker,
            ..
        } = &self.state;

        clerk.paste(clipboard, arrived, waker)
    }

    pub fn copy_files(&mut self, files: &Files) {
        if let Some(serial) = self.state.pressed.any() {
            self.state
                .clerk
                .copy(&self.data_manager, Given::of_files(files), serial);
        }
    }

    pub fn paste_files(&mut self) -> Option<Files> {
        let State {
            clerk,
            arrived,
            waker,
            ..
        } = &self.state;

        clerk.paste_files(arrived, waker)
    }

    pub fn forget_the_cut(&mut self) {
        if let Some(serial) = self.state.pressed.any() {
            self.state.clerk.forget_the_cut(serial);
        }
    }

    pub fn leave_cut(&mut self, paths: Vec<PathBuf>) {
        if self.state.clerk.has_a_cut() {
            self.copy_files(&Files {
                paths,
                are_cut: true,
            });
        }
    }

    pub fn carry_files(&mut self, files: &Files, seen: Option<&Pixels>) {
        self.carry(Given::of_files(files), seen.map(|pixels| (pixels, (0, 0))));
    }

    pub fn carry_lazy_files(
        &mut self,
        make: std::sync::Arc<dyn Fn() -> Files + Send + Sync>,
        seen: Option<&Pixels>,
    ) {
        self.carry(
            Given::of_lazy_files(make),
            seen.map(|pixels| (pixels, (0, 0))),
        );
    }

    pub fn carry_text(&mut self, text: &str, seen: Option<(&Pixels, (i32, i32))>) {
        self.carry(Given::of_text(text), seen);
    }

    pub fn is_brought_files(&self) -> bool {
        self.state.clerk.is_brought_files(self.surface())
    }

    pub fn is_brought_what_it_gave(&self) -> bool {
        self.state.clerk.is_brought_what_it_gave(self.surface())
    }

    pub fn move_what_hangs(&mut self, is_moved: bool) {
        self.state.clerk.move_what_hangs(self.surface(), is_moved);
    }

    fn carry(&mut self, given: Given, seen: Option<(&Pixels, (i32, i32))>) {
        let Some(serial) = self.state.pressed.pointed() else {
            return;
        };
        let from = seen.map_or((0, 0), |(_, from)| from);

        self.carried = seen
            .zip(self.shm.as_ref())
            .and_then(|((pixels, _), shm)| Seen::of(pixels, shm, &self.canvas));

        self.state.clerk.carry(
            &self.data_manager,
            given,
            (
                self.surface(),
                self.carried.as_ref().map(|seen| &seen.surface),
            ),
            serial,
        );

        if let Some(seen) = &self.carried {
            seen.show_from(from);
        }
    }

    pub fn take_what_hangs(&mut self, takes: bool) {
        self.state.clerk.take_what_hangs(self.surface(), takes);
    }

    pub fn took_a_drop(&self) -> bool {
        self.state.clerk.took_a_drop(self.surface())
    }

    pub fn compose_at(&self, x: i32, y: i32, width: i32, height: i32) {
        self.state
            .clerk
            .compose_at(self.surface(), (x, y, width, height), None);
    }

    pub fn compose_a_secret_at(&self, x: i32, y: i32, width: i32, height: i32) {
        self.state
            .clerk
            .compose_at(self.surface(), (x, y, width, height), Some(Writes::Secrets));
    }

    pub fn compose_nowhere(&self) {
        self.state.clerk.compose_nowhere(self.surface());
    }

    pub fn ask_for_attention(&self) {
        if let Some(activation) = &self.state.activation {
            let token = activation.get_activation_token(&self.queue.handle(), ());

            token.set_surface(self.surface());
            token.commit();
        }
    }

    pub fn come_forward(&self, token: String) {
        if let Some(activation) = &self.state.activation {
            activation.activate(token, self.surface());
        }
    }

    fn surface(&self) -> &WlSurface {
        &self.canvas.surface
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.takes_all_keys(false);

        if let Some(chief) = self.chief.take() {
            chief.destroy();
        }

        if let Some(carrier) = self.state.carrier.take()
            && self.state.has_dropped
        {
            carrier.let_go();
        }

        if let Some(spent) = self.state.spent.take() {
            spent.let_go();
        }

        if let Some(viewport) = &self.canvas.viewport {
            viewport.destroy();
        }

        if let Some(veil) = &self.canvas.veil {
            veil.destroy();
        }

        if let Some(effect) = &self.canvas.background_effect {
            effect.destroy();
        }

        if let Some(manager) = &self.primary {
            manager.destroy();
        }

        if let Some(carriers) = &self.carriers {
            carriers.destroy();
        }

        if let Some(pointer) = self.pointer.take() {
            pointer.release();
        }

        if let Some(top) = &self.top {
            top.destroy();
        }

        self.canvas.frame.destroy();
        self.surface().destroy();
        self.state.release();
        self.seat.release();

        if let Some(maker) = &self.maker {
            maker.from.destroy();
        }

        if let Some(colouring) = &self.state.colouring {
            colouring.farewell();
        }

        for last in self.farewell.drain(..) {
            last();
        }

        let _ = self.connection.flush();
    }
}

fn bound_activation(globals: &Globals, queue: &Queue<State>) -> Option<XdgActivationV1> {
    globals.bind(&queue.handle(), 1..=1, ()).ok()
}

const fn missing(interface: &'static str) -> Error {
    Error::NotOffered { interface }
}

const fn edge_of(sides: Sides) -> ResizeEdge {
    match sides {
        Sides {
            left: true,
            top: true,
            ..
        } => ResizeEdge::TopLeft,
        Sides {
            right: true,
            top: true,
            ..
        } => ResizeEdge::TopRight,
        Sides {
            left: true,
            bottom: true,
            ..
        } => ResizeEdge::BottomLeft,
        Sides {
            right: true,
            bottom: true,
            ..
        } => ResizeEdge::BottomRight,
        Sides { left: true, .. } => ResizeEdge::Left,
        Sides { right: true, .. } => ResizeEdge::Right,
        Sides { top: true, .. } => ResizeEdge::Top,
        Sides { bottom: true, .. } => ResizeEdge::Bottom,
        _ => ResizeEdge::None,
    }
}

fn as_timespec(left: Duration) -> Timespec {
    Timespec {
        tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: left.subsec_nanos().into(),
    }
}

pub fn is_ready(ready: BorrowedFd<'_>) -> bool {
    let mut watched = [PollFd::from_borrowed_fd(ready, PollFlags::IN)];

    poll(&mut watched, Some(&Timespec::default())) != Ok(0)
}

#[cfg(test)]
mod tests;
