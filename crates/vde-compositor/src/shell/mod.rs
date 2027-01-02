mod across;
mod answering;
mod arranging;
mod asked_keys;
mod asking;
mod beating;
mod blurring;
mod board;
mod buffer;
mod capture;
mod cards;
mod carried;
mod clipboard;
mod colours;
mod commanded;
mod compositor;
mod controls;
mod corners;
mod density;
mod desks;
mod dragging;
mod drawn;
mod dressing;
mod dwelling;
mod elsewhere;
mod family;
mod filling;
mod filmed;
mod films;
pub(crate) mod flashing;
mod focus;
mod following;
mod frames;
mod gamma;
mod gestures;
mod hands;
mod heads;
mod headsets;
mod holding_back;
mod icons;
mod idle;
mod inhibiting;
mod kept_sessions;
mod knobs;
mod launcher;
mod layer;
mod leaves;
mod letters;
mod locking;
mod macros;
mod manners;
mod methods;
mod miniatures;
mod moving;
mod offering;
mod overview;
mod pacing;
mod panels;
mod parts;
mod passes;
mod pointers;
mod popup;
mod presented;
mod press;
mod profiles;
mod reader;
mod remote;
mod representation;
mod returning;
mod ruling;
mod running_out;
mod sandbox;
mod scaling;
mod screencopy;
mod screens;
mod seat;
mod seen_panels;
mod sessions;
mod shaken;
mod sharing;
mod shm;
mod sight;
mod snapping;
mod springs;
mod sticking;
mod styles;
mod surface;
mod switching;
mod tablets;
mod tally;
#[cfg(test)]
mod tests;
mod timeline;
mod toplevels;
mod touching;
mod typed;
mod unused;
mod veiling;
mod voiced;
mod wanting;
mod watcher;
mod window;
mod writing;
mod x11;
mod x11_drags;

use std::{
    collections::HashMap,
    io, mem,
    os::fd::{AsFd, BorrowedFd},
    sync::Arc,
    time::Duration,
};

use vde_color::{Described, Stored};
use vde_config::{Corner, Permitted, Switcher};
use vde_core::{Point, Rect, Seen, Size};
use vde_input::Keys;
use vde_kms::Timelines;
use vde_protocol::{
    server::{
        vde_asking_v1::VdeAskingV1, vde_film_colours_v1::VdeFilmColoursV1,
        vde_film_frames_v1::VdeFilmFramesV1, vde_hands_v1::VdeHandsV1, vde_knobs_v1::VdeKnobsV1,
        vde_lookout_v1::VdeLookoutV1, vde_macros_v1::VdeMacrosV1, vde_passes_v1::VdePassesV1,
        vde_regions_v1::VdeRegionsV1, vde_shell_v1::VdeShellV1,
        vde_window_actions_v1::VdeWindowActionsV1,
    },
    session_management::server::xdg_session_manager_v1::XdgSessionManagerV1,
    x11::server::vde_x11_v1::VdeX11V1,
};
use vde_wm::{Desktop, Rules, Window, WindowId};
pub use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wayland_protocols::{
    ext::{
        background_effect::v1::server::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
        data_control::v1::server::ext_data_control_manager_v1::ExtDataControlManagerV1,
        foreign_toplevel_list::v1::server::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
        idle_notify::v1::server::ext_idle_notifier_v1::ExtIdleNotifierV1,
        image_capture_source::v1::server::{
            ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        },
        image_copy_capture::v1::server::ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
        session_lock::v1::server::ext_session_lock_manager_v1::ExtSessionLockManagerV1,
        workspace::v1::server::ext_workspace_manager_v1::ExtWorkspaceManagerV1,
    },
    wp::{
        alpha_modifier::v1::server::wp_alpha_modifier_v1::WpAlphaModifierV1,
        color_management::v1::server::{
            wp_color_management_output_v1::WpColorManagementOutputV1,
            wp_color_manager_v1::WpColorManagerV1,
            wp_image_description_info_v1::WpImageDescriptionInfoV1,
        },
        color_representation::v1::server::wp_color_representation_manager_v1::WpColorRepresentationManagerV1,
        commit_timing::v1::server::wp_commit_timing_manager_v1::WpCommitTimingManagerV1,
        content_type::v1::server::wp_content_type_manager_v1::WpContentTypeManagerV1,
        cursor_shape::v1::server::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        fifo::v1::server::wp_fifo_manager_v1::WpFifoManagerV1,
        fractional_scale::v1::server::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        idle_inhibit::zv1::server::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
        keyboard_shortcuts_inhibit::zv1::server::zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
        linux_dmabuf::zv1::server::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        linux_drm_syncobj::v1::server::wp_linux_drm_syncobj_manager_v1::WpLinuxDrmSyncobjManagerV1,
        pointer_constraints::zv1::server::zwp_pointer_constraints_v1::ZwpPointerConstraintsV1,
        pointer_gestures::zv1::server::zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
        pointer_warp::v1::server::wp_pointer_warp_v1::WpPointerWarpV1,
        presentation_time::server::wp_presentation::WpPresentation,
        primary_selection::zv1::server::zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
        relative_pointer::zv1::server::zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
        security_context::v1::server::wp_security_context_manager_v1::WpSecurityContextManagerV1,
        single_pixel_buffer::v1::server::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
        tablet::zv2::server::zwp_tablet_manager_v2::ZwpTabletManagerV2,
        tearing_control::v1::server::wp_tearing_control_manager_v1::WpTearingControlManagerV1,
        text_input::zv3::server::zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        viewporter::server::wp_viewporter::WpViewporter,
    },
    xdg::{
        activation::v1::server::xdg_activation_v1::XdgActivationV1,
        decoration::zv1::server::zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
        dialog::v1::server::xdg_wm_dialog_v1::XdgWmDialogV1,
        foreign::zv2::server::{
            zxdg_exporter_v2::ZxdgExporterV2, zxdg_importer_v2::ZxdgImporterV2,
        },
        shell::server::{xdg_positioner::XdgPositioner, xdg_wm_base::XdgWmBase},
        system_bell::v1::server::xdg_system_bell_v1::XdgSystemBellV1,
        toplevel_drag::v1::server::xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1,
        toplevel_icon::v1::server::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
        xdg_output::zv1::server::zxdg_output_manager_v1::ZxdgOutputManagerV1,
    },
    xwayland::{
        keyboard_grab::zv1::server::zwp_xwayland_keyboard_grab_manager_v1::ZwpXwaylandKeyboardGrabManagerV1,
        shell::v1::server::xwayland_shell_v1::XwaylandShellV1,
    },
};
use wayland_protocols_misc::{
    zwp_input_method_v2::server::zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
};
use wayland_protocols_plasma::blur::server::org_kde_kwin_blur_manager::OrgKdeKwinBlurManager;
use wayland_protocols_wlr::{
    data_control::v1::server::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    foreign_toplevel::v1::server::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1,
    gamma_control::v1::server::zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
    layer_shell::v1::server::zwlr_layer_shell_v1::ZwlrLayerShellV1,
    output_management::v1::server::zwlr_output_manager_v1::ZwlrOutputManagerV1,
    output_power_management::v1::server::zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1,
    screencopy::v1::server::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
    virtual_pointer::v1::server::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
};
use wayland_server::{
    Client, DataInit, DisplayHandle, GlobalDispatch, New, Resource,
    backend::GlobalId,
    protocol::{
        wl_compositor::WlCompositor, wl_data_device_manager::WlDataDeviceManager,
        wl_region::WlRegion, wl_seat::WlSeat, wl_shm::WlShm, wl_subcompositor::WlSubcompositor,
    },
};

use self::{
    across::{Across, Crossing},
    answering::Pulses,
    arranging::Exception,
    asked_keys::AskedKeys,
    asking::Asking,
    blurring::Panes,
    capture::Captures,
    cards::Cards,
    clipboard::Clipboard,
    colours::Preferring,
    corners::AtTheCorners,
    desks::Pager,
    dragging::Dragging,
    drawn::{Advised, Assembled},
    dressing::Dress,
    dwelling::Dwelling,
    elsewhere::Elsewhere,
    family::Families,
    filmed::FilmFrame,
    films::Films,
    flashing::Flashing,
    focus::Focus,
    following::Following,
    frames::Frames,
    gamma::Gamma,
    gestures::Gestures,
    hands::Hands,
    heads::Heads,
    headsets::Headsets,
    icons::Icons,
    idle::Idle,
    inhibiting::Inhibitor,
    launcher::Launchers,
    leaves::Leaves,
    locking::Locking,
    macros::Macros,
    manners::Tokens,
    methods::Methods,
    miniatures::Miniatures,
    moving::{Cast, Kind, Moving, Who},
    offering::{Audience, Offering},
    overview::Overview,
    parts::{Depth, Layer, ShellPart},
    passes::Passes,
    pointers::Pointers,
    popup::{Popup, Popups},
    press::Press,
    profiles::ProfileReader,
    reader::Reader,
    remote::Remotes,
    returning::Returning,
    ruling::Ruling,
    running_out::RunningOut,
    sandbox::Gate,
    screens::Screen,
    seat::Seat,
    sessions::Sessions,
    snapping::{Hovering, Indicator, Landing},
    sticking::Sticking,
    surface::{Change, Part, Queued, Region, Role, Surface},
    switching::{Lingering, Switching},
    tablets::Tablets,
    toplevels::{ForeignManager, Listener},
    touching::Touches,
    typed::Typed,
    unused::Unused,
    veiling::Veils,
    watcher::Watcher,
    window::Toplevel,
    writing::Writing,
    x11::X11,
};
pub use self::{
    answering::{Stands, is_the_computer_busy},
    blurring::Behind,
    board::{Shows, Tile},
    buffer::{Attached, Buffer, Fence, Lending},
    capture::{Capture, PointerLook, Subject, View},
    cards::KnownCard,
    controls::{
        ControlLayout, ControlLook, ControlPart, Hearing, SeenControl, cells_of, clock_of,
        size_said,
    },
    drawn::{Drawn, Gpu},
    filling::Stale,
    flashing::Flashed,
    frames::{BarClicks, Bars, Frame, Order, Piece, Round},
    gamma::Table,
    heads::{Head, HeadMode, HeadShown},
    headsets::HeadsetsOf,
    macros::LensStep,
    overview::{CORNER_FROM_ABOVE, CORNER_OF_A_DESK, Fill, Laid, Plate, RING, SIDE_OF_AN_ICON},
    pacing::{Beat, Haste},
    presented::Due,
    press::{PressWord, SeenPress},
    ruling::Filling,
    sandbox::{Guest, Visitor},
    screens::{Repeating, Shown},
    seat::{Look, Pointer},
    shaken::Shaken,
    shm::Buffer as Written,
    surface::{Rows, SurfaceId, Unread},
    switching::{SeenSwitcher, Stride, Switched},
    voiced::Voiced,
};

macro_rules! offered {
    ($($interface:ty),* $(,)?) => {
        $(impl GlobalDispatch<$interface, Audience> for Shell {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                new: New<$interface>,
                _: &Audience,
                data: &mut DataInit<'_, Self>,
            ) {
                data.init(new, ());
            }

            fn can_view(client: Client, audience: &Audience) -> bool {
                audience.holds(&client)
            }
        })*
    };
}

offered!(
    ExtDataControlManagerV1,
    OrgKdeKwinBlurManager,
    ExtForeignToplevelImageCaptureSourceManagerV1,
    ExtIdleNotifierV1,
    ExtImageCopyCaptureManagerV1,
    ExtOutputImageCaptureSourceManagerV1,
    ExtSessionLockManagerV1,
    WlCompositor,
    WlDataDeviceManager,
    WlSubcompositor,
    WpAlphaModifierV1,
    WpCommitTimingManagerV1,
    WpContentTypeManagerV1,
    WpTearingControlManagerV1,
    WpCursorShapeManagerV1,
    WpFifoManagerV1,
    WpFractionalScaleManagerV1,
    WpPointerWarpV1,
    WpSecurityContextManagerV1,
    WpSinglePixelBufferManagerV1,
    WpViewporter,
    XdgActivationV1,
    XdgSystemBellV1,
    ZwlrDataControlManagerV1,
    ZwlrGammaControlManagerV1,
    ZwlrLayerShellV1,
    ZwlrOutputPowerManagerV1,
    ZwlrScreencopyManagerV1,
    ZwlrVirtualPointerManagerV1,
    ZwpKeyboardShortcutsInhibitManagerV1,
    ZwpXwaylandKeyboardGrabManagerV1,
    XdgToplevelDragManagerV1,
    XdgWmBase,
    XdgWmDialogV1,
    XdgSessionManagerV1,
    ZwpIdleInhibitManagerV1,
    ZwpPointerConstraintsV1,
    ZwpPointerGesturesV1,
    ZwpPrimarySelectionDeviceManagerV1,
    ZwpRelativePointerManagerV1,
    ZxdgDecorationManagerV1,
    ZxdgExporterV2,
    ZxdgImporterV2,
    ZxdgOutputManagerV1,
    ZwpTextInputManagerV3,
    ZwpInputMethodManagerV2,
    ZwpVirtualKeyboardManagerV1,
    ZwpTabletManagerV2,
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub surface: SurfaceId,
    pub area: Rect,
    pub uncut: Option<Rect>,
    pub seen: Seen,
    pub opacity: f32,
    pub colours: Described,
    pub stored: Stored,
    pub piece: Piece,
    pub round: Option<Round>,
    pub is_a_miniature: bool,
    pub is_former: bool,
}

#[derive(Clone, Copy, Debug)]
enum Act<'a> {
    Parts(Layer),
    Edge(Depth),
    Window(&'a Window),
    Loose,
    OpenedByThePanels,
    InputPopups,
    Dragged,
}

pub struct Shell {
    handle: DisplayHandle,
    surfaces: HashMap<SurfaceId, Surface>,
    regions: HashMap<WlRegion, Region>,
    toplevels: HashMap<WindowId, Toplevel>,
    positions: HashMap<XdgPositioner, Rules>,
    popups: Popups,
    clicked: Option<SurfaceId>,
    captures: Captures,
    cards: Cards,
    listeners: Vec<Listener>,
    foreign_managers: Vec<ForeignManager>,
    parts: Vec<ShellPart>,
    watchers: Vec<Watcher>,
    running_out: RunningOut,
    sticking: Sticking,
    hands: Hands,
    dwelling: Dwelling,
    pagers: Vec<Pager>,
    inhibitors: Vec<Inhibitor>,
    bared: Vec<WindowId>,
    launchers: Launchers,
    tokens: Tokens,
    knobs: Option<VdeKnobsV1>,
    asked_keys: Option<AskedKeys>,
    macros: Macros,
    reader: Reader,
    focus: Focus,
    press: Press,
    remotes: Remotes,
    elsewhere: Elsewhere,
    asking: Asking,
    leaves: Leaves,
    passes: Passes,
    across: Across,
    gates: Vec<Gate>,
    offering: Offering,
    pub is_left: bool,
    corner: Corner,
    landing: Option<Landing>,
    hovering: Option<Hovering>,
    indicator: Option<Indicator>,
    ruling: Ruling,
    film_frames: Vec<FilmFrame>,
    flashing: Flashing,
    films: Films,
    buttons: HashMap<(WindowId, String), Rect>,
    seen_at: Option<Duration>,
    buttons_elsewhere: HashMap<(WindowId, SurfaceId), Rect>,
    switching: Option<Switching>,
    lingering: Option<Lingering>,
    switched_by: Switcher,
    names_of_desks: Vec<String>,
    wished_desks: Option<u32>,
    miniatures: Miniatures,
    overview: Option<Overview>,
    moving: Moving,
    panes: Panes,
    frames: Frames,
    icons: Icons,
    seat: Seat,
    following: Following,
    unused: Unused,
    veils: Veils,
    shaken: Shaken,
    corners: AtTheCorners,
    writing: Writing,
    methods: Methods,
    typed: Typed,
    clipboard: Clipboard,
    dragging: Dragging,
    pointers: Pointers,
    gestures: Gestures,
    touches: Touches,
    tablets: Tablets,
    families: Families,
    x11: X11,
    desktop: Desktop,
    screens: Vec<Screen>,
    repeating: Vec<Repeating>,
    arranged: Vec<String>,
    arranges_windows: bool,
    dress: Dress,
    arranged_otherwise: Vec<Exception>,
    follows_the_window: bool,
    opens_on_the_main_screen: bool,
    gone: Vec<(Duration, GlobalId)>,
    drawn_with: Option<GlobalId>,
    timelines: Option<Timelines>,
    offers_timelines: bool,
    heads: Heads,
    headsets: Headsets,
    assembled: Assembled,
    forgotten: Vec<SurfaceId>,
    discarded: Vec<u64>,
    lending: Lending,
    last_number: u64,
    last_serial: u32,
    now: Duration,
    gamma: Gamma,
    idle: Idle,
    was_at_rest: bool,
    returning: Returning,
    sessions: Sessions,
    pulses: Pulses,
    locking: Locking,
    is_stale: bool,
    stale: Stale,
    advised: Vec<Advised>,
    filling: HashMap<String, SurfaceId>,
    raised: HashMap<String, SurfaceId>,
    shown_above: HashMap<String, Vec<(u32, u64)>>,
    shown_as_they_are: HashMap<String, Vec<(u32, u64)>>,
    has_the_pointer_moved: bool,
    coloured_screens: Vec<WpColorManagementOutputV1>,
    preferring: Vec<Preferring>,
    asked_of_colours: Vec<(WpImageDescriptionInfoV1, Described)>,
    profile_reader: Option<ProfileReader>,
}

impl Shell {
    pub fn new(handle: DisplayHandle, keys: Keys, permitted: Permitted) -> io::Result<Self> {
        const KEPT_FOR_ONE_THAT_IS_BUSY: usize = 1 << 20;
        const COMPOSITOR: u32 = 6;
        const SUBCOMPOSITOR: u32 = 1;
        const SHM: u32 = 1;
        const WINDOWS: u32 = 6;
        const SEAT: u32 = 9;
        const LAYERS: u32 = 5;
        const CAPTURES: u32 = 1;
        const OLDER_CAPTURES: u32 = 3;
        const CLIPBOARD: u32 = 3;
        const SELECTION: u32 = 1;
        const OLDER_CONTROL: u32 = 2;
        const POINTERS: u32 = 1;
        const VIRTUAL_POINTER: u32 = 2;
        const GESTURES: u32 = 3;
        const TABLETS: u32 = 2;
        const SHAPES: u32 = 2;
        const PRESENTATION: u32 = 2;
        const PACES: u32 = 1;
        const OUTPUTS: u32 = 3;
        const MANNERS: u32 = 1;
        const SCALES: u32 = 1;
        const PARTS: u32 = 1;
        const X11: u32 = 2;
        const FILMS: u32 = 3;
        const ASKING: u32 = 3;
        const MACROS: u32 = 1;
        const PASSES: u32 = 2;
        const SHELL: u32 = 12;
        const LOOKOUT: u32 = 6;
        const REGIONS: u32 = 2;
        const IDLE: u32 = 2;
        const INHIBITS: u32 = 1;
        const LOCKS: u32 = 1;
        const COLOURS: u32 = 3;
        const HEADS: u32 = 4;
        const FOREIGN_TOPLEVELS: u32 = 3;
        const WRITING: u32 = 1;

        handle.set_default_max_buffer_size(KEPT_FOR_ONE_THAT_IS_BUSY);

        let mut offering = Offering::over(permitted);

        offering.offer::<WlCompositor>(&handle, COMPOSITOR);
        offering.offer::<WlSubcompositor>(&handle, SUBCOMPOSITOR);
        offering.offer::<WlShm>(&handle, SHM);
        offering.offer::<XdgWmBase>(&handle, WINDOWS);
        offering.offer::<WlSeat>(&handle, SEAT);
        offering.offer::<WlDataDeviceManager>(&handle, CLIPBOARD);
        offering.offer::<ZwpPrimarySelectionDeviceManagerV1>(&handle, SELECTION);
        offering.offer::<ExtDataControlManagerV1>(&handle, SELECTION);
        offering.offer::<ZwlrDataControlManagerV1>(&handle, OLDER_CONTROL);
        offering.offer::<XdgToplevelDragManagerV1>(&handle, SELECTION);
        offering.offer::<ZwpPointerConstraintsV1>(&handle, POINTERS);
        offering.offer::<ZwpRelativePointerManagerV1>(&handle, POINTERS);
        offering.offer::<WpPointerWarpV1>(&handle, POINTERS);
        offering.offer::<ZwlrVirtualPointerManagerV1>(&handle, VIRTUAL_POINTER);
        offering.offer::<ZwpPointerGesturesV1>(&handle, GESTURES);
        offering.offer::<ZwpTabletManagerV2>(&handle, TABLETS);
        offering.offer::<WpCursorShapeManagerV1>(&handle, SHAPES);
        offering.offer::<WpPresentation>(&handle, PRESENTATION);
        offering.offer::<WpFifoManagerV1>(&handle, PACES);
        offering.offer::<WpCommitTimingManagerV1>(&handle, PACES);
        offering.offer::<WpContentTypeManagerV1>(&handle, PACES);
        offering.offer::<WpAlphaModifierV1>(&handle, PACES);
        offering.offer::<ExtBackgroundEffectManagerV1>(&handle, MANNERS);
        offering.offer::<OrgKdeKwinBlurManager>(&handle, MANNERS);
        offering.offer::<WpTearingControlManagerV1>(&handle, PACES);
        offering.offer::<WpSinglePixelBufferManagerV1>(&handle, MANNERS);
        offering.offer::<ZxdgOutputManagerV1>(&handle, OUTPUTS);
        offering.offer::<ZxdgDecorationManagerV1>(&handle, MANNERS);
        offering.offer::<XdgActivationV1>(&handle, MANNERS);
        offering.offer::<XdgSystemBellV1>(&handle, MANNERS);
        offering.offer::<XdgToplevelIconManagerV1>(&handle, MANNERS);
        offering.offer::<XdgWmDialogV1>(&handle, MANNERS);
        offering.offer::<XdgSessionManagerV1>(&handle, MANNERS);
        offering.offer::<ZxdgExporterV2>(&handle, MANNERS);
        offering.offer::<ZxdgImporterV2>(&handle, MANNERS);
        offering.offer::<WpViewporter>(&handle, SCALES);
        offering.offer::<WpFractionalScaleManagerV1>(&handle, SCALES);
        offering.offer::<WpColorManagerV1>(&handle, COLOURS);
        offering.offer::<WpColorRepresentationManagerV1>(&handle, MANNERS);
        offering.offer::<ZwlrOutputManagerV1>(&handle, HEADS);
        offering.offer::<ZwlrOutputPowerManagerV1>(&handle, INHIBITS);
        offering.offer::<ZwlrGammaControlManagerV1>(&handle, INHIBITS);
        offering.offer::<VdeShellV1>(&handle, SHELL);
        offering.offer::<VdeWindowActionsV1>(&handle, 1);
        offering.offer::<VdeAskingV1>(&handle, ASKING);
        offering.offer::<VdeHandsV1>(&handle, PARTS);
        offering.offer::<VdeMacrosV1>(&handle, MACROS);
        offering.offer::<VdeFilmFramesV1>(&handle, FILMS);
        offering.offer::<VdeLookoutV1>(&handle, LOOKOUT);
        offering.offer::<VdePassesV1>(&handle, PASSES);
        offering.offer::<VdeRegionsV1>(&handle, REGIONS);
        offering.offer::<VdeFilmColoursV1>(&handle, PARTS);
        offering.offer::<VdeX11V1>(&handle, X11);
        offering.offer::<XwaylandShellV1>(&handle, PARTS);
        offering.offer::<ZwpXwaylandKeyboardGrabManagerV1>(&handle, MANNERS);
        offering.offer::<ZwpKeyboardShortcutsInhibitManagerV1>(&handle, MANNERS);
        offering.offer::<ExtWorkspaceManagerV1>(&handle, PARTS);
        offering.offer::<ExtIdleNotifierV1>(&handle, IDLE);
        offering.offer::<ExtSessionLockManagerV1>(&handle, LOCKS);
        offering.offer::<WpSecurityContextManagerV1>(&handle, MANNERS);
        offering.offer::<ZwpIdleInhibitManagerV1>(&handle, INHIBITS);
        offering.offer::<ZwlrLayerShellV1>(&handle, LAYERS);
        offering.offer::<ExtImageCopyCaptureManagerV1>(&handle, CAPTURES);
        offering.offer::<ExtOutputImageCaptureSourceManagerV1>(&handle, CAPTURES);
        offering.offer::<ExtForeignToplevelImageCaptureSourceManagerV1>(&handle, CAPTURES);
        offering.offer::<ExtForeignToplevelListV1>(&handle, CAPTURES);
        offering.offer::<ZwlrForeignToplevelManagerV1>(&handle, FOREIGN_TOPLEVELS);
        offering.offer::<ZwlrScreencopyManagerV1>(&handle, OLDER_CAPTURES);
        offering.offer::<ZwpTextInputManagerV3>(&handle, WRITING);
        offering.offer::<ZwpInputMethodManagerV2>(&handle, WRITING);
        offering.offer::<ZwpVirtualKeyboardManagerV1>(&handle, WRITING);

        Ok(Self {
            handle,
            surfaces: HashMap::new(),
            regions: HashMap::new(),
            toplevels: HashMap::new(),
            positions: HashMap::new(),
            popups: Popups::default(),
            clicked: None,
            captures: Captures::default(),
            cards: Cards::default(),
            listeners: Vec::new(),
            foreign_managers: Vec::new(),
            parts: Vec::new(),
            watchers: Vec::new(),
            running_out: RunningOut::default(),
            sticking: Sticking::default(),
            hands: Hands::default(),
            dwelling: Dwelling::default(),
            pagers: Vec::new(),
            inhibitors: Vec::new(),
            bared: Vec::new(),
            launchers: Launchers::default(),
            tokens: Tokens::default(),
            knobs: None,
            asked_keys: None,
            macros: Macros::with_defaults(&keys),
            reader: Reader::default(),
            focus: Focus::default(),
            press: Press::default(),
            remotes: Remotes::default(),
            elsewhere: Elsewhere::default(),
            asking: Asking::default(),
            leaves: Leaves::default(),
            passes: Passes::default(),
            across: Across::default(),
            gates: Vec::new(),
            offering,
            is_left: false,
            corner: Corner::default(),
            landing: None,
            hovering: None,
            indicator: None,
            ruling: Ruling::default(),
            film_frames: Vec::new(),
            flashing: Flashing::default(),
            films: Films::default(),
            buttons: HashMap::new(),
            seen_at: None,
            buttons_elsewhere: HashMap::new(),
            switching: None,
            lingering: None,
            switched_by: Switcher::default(),
            names_of_desks: Vec::new(),
            wished_desks: None,
            miniatures: Miniatures::default(),
            overview: None,
            moving: Moving::default(),
            panes: Panes::default(),
            frames: Frames::default(),
            icons: Icons::default(),
            seat: Seat::with(keys)?,
            following: Following::default(),
            unused: Unused::default(),
            veils: Veils::default(),
            shaken: Shaken::default(),
            corners: AtTheCorners::default(),
            writing: Writing::default(),
            methods: Methods::default(),
            typed: Typed::default(),
            clipboard: Clipboard::default(),
            dragging: Dragging::default(),
            pointers: Pointers::default(),
            gestures: Gestures::default(),
            touches: Touches::default(),
            tablets: Tablets::default(),
            families: Families::default(),
            x11: X11::default(),
            desktop: Desktop::default(),
            screens: Vec::new(),
            repeating: Vec::new(),
            arranged: Vec::new(),
            arranges_windows: false,
            dress: Dress::default(),
            arranged_otherwise: Vec::new(),
            follows_the_window: true,
            opens_on_the_main_screen: false,
            gone: Vec::new(),
            drawn_with: None,
            timelines: None,
            offers_timelines: false,
            heads: Heads::default(),
            headsets: Headsets::default(),
            assembled: HashMap::new(),
            forgotten: Vec::new(),
            discarded: Vec::new(),
            lending: Lending::default(),
            last_number: 0,
            last_serial: 0,
            now: Duration::ZERO,
            gamma: Gamma::default(),
            idle: Idle::default(),
            was_at_rest: false,
            returning: Returning::default(),
            sessions: Sessions::default(),
            pulses: Pulses::default(),
            locking: Locking::default(),
            is_stale: false,
            stale: Stale::Nowhere,
            advised: Vec::new(),
            filling: HashMap::new(),
            raised: HashMap::new(),
            shown_above: HashMap::new(),
            shown_as_they_are: HashMap::new(),
            has_the_pointer_moved: false,
            coloured_screens: Vec::new(),
            preferring: Vec::new(),
            asked_of_colours: Vec::new(),
            profile_reader: None,
        })
    }

    pub fn draws_with(&mut self, gpu: Gpu, timelines: Option<Timelines>) {
        const DRAWN: u32 = 5;
        const TIMELINES: u32 = 1;

        let gpu = Arc::new(gpu);
        let global = self
            .handle
            .create_global::<Self, ZwpLinuxDmabufV1, _>(DRAWN, Arc::clone(&gpu));

        if let Some(before) = self.drawn_with.replace(global) {
            self.handle.disable_global::<Self>(before.clone());
            self.gone.push((self.now, before));
            self.is_advised_by(&gpu);
        }

        self.timelines = timelines;

        if self.timelines.is_some() && !self.offers_timelines {
            self.offers_timelines = true;
            self.offering
                .offer::<WpLinuxDrmSyncobjManagerV1>(&self.handle, TIMELINES);
        }
    }

    pub fn fences(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.surfaces
            .values()
            .filter_map(|surface| surface.queued.front())
            .flat_map(|queued| &queued.fences)
            .map(|fence| fence.0.as_fd())
    }

    pub fn let_through_what_is_drawn(&mut self) {
        let queued: Vec<SurfaceId> = self
            .surfaces
            .iter()
            .filter(|(_, surface)| !surface.queued.is_empty())
            .map(|(id, _)| *id)
            .collect();

        for surface in queued {
            self.let_through(surface);
        }
    }

    pub fn was_stale(&mut self, at: Duration) -> Stale {
        self.list_the_films_if_one_went();

        if self.is_stale {
            self.make_way_for_the_parts();
            self.look_below_the_pointer(at.as_millis() as u32);
            self.look_below_the_pen(at.as_millis() as u32);
            self.tell_where();
            self.tell_the_preferred_colours();
            self.windows_have_moved();
            self.sessions_have_moved();
            self.tell_x11_where_windows_lie();
            self.tell_the_input_popups_where_the_text_is();
            self.look_where_the_text_is();
            self.let_the_others_pale();
            self.look_which_are_unused();
            self.prompts_go_where_their_windows_go();
            self.set_in_motion();
        }

        self.hand_on_what_waits();

        let is_filmed_anew = mem::take(&mut self.captures.has_something_new);

        if self.is_stale || self.stale != Stale::Nowhere || is_filmed_anew {
            self.captures.version.pictures += 1;
            self.tell_the_captures();
            self.advise_what_fills();
        }

        let mut stale = self.stale.taken();

        stale.join(self.films.stale.taken());

        if mem::take(&mut self.is_stale) {
            Stale::Everywhere
        } else {
            stale
        }
    }

    pub fn has_the_pointer_moved(&mut self) -> bool {
        self.captures.version.moves += u64::from(self.has_the_pointer_moved);
        mem::take(&mut self.has_the_pointer_moved)
    }

    pub fn unread(&mut self) -> Vec<(SurfaceId, Unread)> {
        self.surfaces
            .iter_mut()
            .filter_map(|(id, surface)| Some((*id, surface.unread.take()?)))
            .collect()
    }

    pub fn forgotten(&mut self) -> Vec<SurfaceId> {
        let (held, gone) = mem::take(&mut self.forgotten).into_iter().partition(|id| {
            let has_another = self
                .surfaces
                .get(id)
                .is_some_and(|surface| surface.unread.is_some());

            !has_another && self.moving.still_shows(*id)
        });

        self.forgotten = held;
        self.forgets_what_was_behind(&gone);
        gone
    }

    pub fn discarded(&mut self) -> Vec<u64> {
        mem::take(&mut self.discarded)
    }

    fn is_put_away(&self, surface: SurfaceId) -> bool {
        self.window_of(surface)
            .and_then(|window| self.desktop.window(window))
            .is_some_and(|window| window.is_minimized || !self.desktop.is_here(window.id))
    }

    pub fn placed_of(&self, subject: Subject) -> Vec<Placed> {
        let window = match subject {
            Subject::Window(window) => window,
            Subject::Panel(panel) => return self.placed_of_a_panel(panel),
            _ => return self.placed(),
        };
        let mut placed = self
            .placed_off_show(window)
            .unwrap_or_else(|| self.cast_onto(Cast::undressed()).placed);

        placed.retain(|placed| {
            !placed.is_a_miniature
                && !matches!(placed.piece, Piece::Shade | Piece::Shadow)
                && self
                    .window_of(placed.surface)
                    .is_some_and(|known| self.desktop.is_of_the_family_of(known, window))
        });
        placed
    }

    fn placed_off_show(&self, id: WindowId) -> Option<Vec<Placed>> {
        let window = self
            .desktop
            .window(id)
            .filter(|window| !self.is_locked() && !self.desktop.is_seen(window))?;
        let mut cast = Cast::undressed();

        self.cast_a_window(window, &mut cast);

        Some(cast.placed)
    }

    fn placed(&self) -> Vec<Placed> {
        let mut placed = self.cast().placed;

        placed.retain(|placed| !placed.is_a_miniature);
        placed
    }

    fn cast(&self) -> Cast {
        self.cast_onto(Cast::default())
    }

    fn cast_onto(&self, mut cast: Cast) -> Cast {
        for act in self.acts() {
            self.cast_an_act(act, &mut cast);
        }

        cast
    }

    fn acts(&self) -> impl DoubleEndedIterator<Item = Act<'_>> {
        const BELOW_THE_WINDOWS: [Act<'_>; 3] = [
            Act::Parts(Layer::Ground),
            Act::Parts(Layer::Below),
            Act::Edge(Depth::BelowTheWindows),
        ];
        const ABOVE_THE_WINDOWS: [Act<'_>; 9] = [
            Act::Edge(Depth::AboveTheWindows),
            Act::Loose,
            Act::Parts(Layer::Corner),
            Act::OpenedByThePanels,
            Act::Parts(Layer::Above),
            Act::InputPopups,
            Act::Dragged,
            Act::Parts(Layer::Question),
            Act::Parts(Layer::Keyboard),
        ];

        let is_locked = self.is_locked();

        BELOW_THE_WINDOWS
            .into_iter()
            .chain(self.desktop.lowest_first().map(Act::Window))
            .chain(ABOVE_THE_WINDOWS)
            .chain([Act::Parts(Layer::Lock)])
            .filter(move |act| matches!(act, Act::Parts(Layer::Lock)) == is_locked)
    }

    fn cast_an_act(&self, act: Act<'_>, cast: &mut Cast) {
        match act {
            Act::Parts(layer) => self.cast_parts(layer, cast),
            Act::Edge(depth) => self.cast_the_edge(depth, cast),
            Act::Window(window) => self.cast_a_window(window, cast),
            Act::Loose => self.cast_the_loose(cast),
            Act::OpenedByThePanels => self.cast_what_the_panels_opened(cast),
            Act::InputPopups => self.cast_input_popups(cast),

            Act::Dragged => {
                if let Some(picture) = self.what_is_dragged() {
                    cast.enters(
                        (Who::Of(picture), Kind::Carried),
                        (Rect::default(), Rect::default()),
                        Rect::default(),
                        |placed| self.place_what_is_dragged(placed),
                    );
                }
            }
        }
    }

    fn placed_from_above<T>(&self, mut found: impl FnMut(&[Placed]) -> Option<T>) -> Option<T> {
        if self.methods.has_popups() {
            return found(&self.placed());
        }

        let mut cast = Cast::default();

        self.acts().rev().find_map(|act| {
            cast.is_cleared();
            self.cast_an_act(act, &mut cast);
            cast.placed.retain(|placed| !placed.is_a_miniature);
            found(&cast.placed)
        })
    }

    fn highest_placed(&self, is_meant: impl Fn(&Placed) -> bool) -> Option<Placed> {
        self.placed_from_above(|placed| {
            placed.iter().rev().find(|placed| is_meant(placed)).copied()
        })
    }

    fn placed_as(&self, surface: SurfaceId) -> Option<Placed> {
        self.placed_from_above(|placed| {
            placed
                .iter()
                .find(|placed| placed.surface == surface)
                .copied()
        })
    }

    fn cast_a_window(&self, window: &Window, cast: &mut Cast) {
        const NEARLY: i32 = 64;

        let window = &self.as_it_is_shown(window);

        let Some(toplevel) = self.toplevels.get(&window.id) else {
            return;
        };
        let area = self.area_of_window(window);
        let Some(lies) = self.where_a_window_lies(window) else {
            return;
        };
        let size = lies.size;

        let is_nearly_so = (area.size.width - size.width).abs() <= NEARLY
            && (area.size.height - size.height).abs() <= NEARLY;
        let kind = Kind::Window {
            placement: window.placement,
            is_led_by_hand: self.is_led_by_hand(window.id)
                || self.x11.placed_by_their_programs.contains(&window.id),
            has_a_desk: self.desktop.desk_of(window.id).is_some(),
            is_still: toplevel.ruled.animated == Some(false),
            is_a_dialog: toplevel.parent.is_some() || toplevel.is_modal,
        };
        let screen = self.screen_area_below(area);
        let is_dressed = !cast.is_undressed;

        cast.enters(
            (Who::Window(window.id), kind),
            (lies, if is_nearly_so { lies } else { area }),
            screen,
            |placed| {
                let first = placed.len();

                self.place_a_window(window, placed);

                if is_dressed {
                    self.keep_to_its_place_behind_the_arranged(window, placed, first);
                    self.darken_if_unused(window, placed);
                    self.dress_the_window(window, placed, first);
                    self.place_the_line_in_hand(window, placed);
                }
            },
        );

        for popup in self.popups.iter().filter(|popup| popup.is_shown) {
            if self.window_of(popup.surface) == Some(window.id) {
                self.cast_a_popup(popup, screen, cast);
            }
        }

        if is_dressed {
            self.cast_what_hangs_at(window.id, cast);
        }
    }

    fn cast_a_popup(&self, popup: &Popup, screen: Rect, cast: &mut Cast) {
        let Some(at) = self.origin_of(popup.surface) else {
            return;
        };
        let size = popup
            .geometry
            .map(|geometry| geometry.size)
            .or_else(|| self.size_of(popup.surface))
            .unwrap_or_default();

        let area = Rect { origin: at, size };
        let grows_from = self
            .what_it_is_beside(popup)
            .or_else(|| Some(self.where_it_grows_from(area, screen)));

        let kind = Kind::Menu {
            grows_from,
            shows_windows: self.has_miniatures(popup.surface),
            card: None,
            hinge: self.hinge_of(popup, area, screen),
        };

        cast.enters(
            (Who::Of(popup.surface), kind),
            (area, area),
            screen,
            |placed| {
                let origin = shifted(at, popup.geometry);

                self.place(popup.surface, origin, placed);
                self.place_the_miniatures(popup.surface, origin, placed);
            },
        );
    }

    fn where_it_grows_from(&self, card: Rect, screen: Rect) -> Point {
        const NEAR: i32 = 96;
        const BY_THE_CORNER: i32 = 32;

        let corner = self.pointer().map(|pointer| pointer.at).and_then(|at| {
            let x = nearest(at.x, card.origin.x, card.right());
            let y = nearest(at.y, card.origin.y, card.bottom());

            let is_by_it = (at.x - x).abs() <= BY_THE_CORNER && (at.y - y).abs() <= BY_THE_CORNER;

            is_by_it.then_some(Point { x, y })
        });

        if let Some(corner) = corner {
            return corner;
        }

        let along = |start: i32, end: i32, first: i32, last: i32| {
            let is_by_both = start - first <= NEAR && last - end <= NEAR;

            if is_by_both {
                start + (end - start) / 2
            } else if start - first <= NEAR {
                start
            } else if last - end <= NEAR {
                end
            } else {
                start + (end - start) / 2
            }
        };

        Point {
            x: along(card.origin.x, card.right(), screen.origin.x, screen.right()),
            y: along(
                card.origin.y,
                card.bottom(),
                screen.origin.y,
                screen.bottom(),
            ),
        }
    }

    fn screen_area_below(&self, area: Rect) -> Rect {
        self.screen_below(area)
            .map_or_else(|| self.home(), |screen| screen.area)
    }

    pub fn seen_of(&self, surface: SurfaceId) -> Option<Seen> {
        self.surfaces.get(&surface)?.seen()
    }

    pub fn colours_of(&self, surface: SurfaceId) -> Option<Described> {
        Some(self.surfaces.get(&surface)?.colours)
    }

    pub fn leaves_light_unsaid(&self) -> bool {
        const ROOM_OF_THE_DIMMEST_SCREEN: f64 = 1.0;

        self.surfaces.values().any(|surface| {
            surface
                .colours
                .has_to_be_measured_for(ROOM_OF_THE_DIMMEST_SCREEN)
        })
    }

    pub fn stored_of(&self, surface: SurfaceId) -> Option<Stored> {
        Some(self.surfaces.get(&surface)?.stored())
    }

    pub fn size_of(&self, surface: SurfaceId) -> Option<Size> {
        self.surfaces.get(&surface)?.size()
    }

    fn place(&self, id: SurfaceId, origin: Point, placed: &mut Vec<Placed>) {
        let Some((surface, size, seen)) = self
            .surfaces
            .get(&id)
            .and_then(|surface| Some((surface, surface.size()?, surface.seen()?)))
        else {
            return;
        };

        for part in &surface.stack {
            if *part == id {
                placed.push(Placed {
                    surface: id,
                    area: Rect { origin, size },
                    uncut: None,
                    seen,
                    opacity: surface.opacity,
                    colours: surface.colours,
                    stored: surface.stored(),
                    piece: Piece::Picture,
                    round: None,
                    is_a_miniature: false,
                    is_former: false,
                });
            } else if let Some(Part { at, .. }) = self.surfaces.get(part).and_then(Surface::part) {
                let origin = Point {
                    x: origin.x.saturating_add(at.x),
                    y: origin.y.saturating_add(at.y),
                };

                self.place(*part, origin, placed);
            }
        }
    }

    fn is_in_use(&self, window: WindowId) -> bool {
        let head = |id: WindowId| self.desktop.head_of(id);
        let is_pointed_at = self
            .seat
            .pointed_at
            .and_then(|surface| self.window_of(surface))
            .is_some_and(|below| head(below) == head(window));

        is_pointed_at
            || self
                .desktop
                .focused()
                .is_some_and(|focused| head(focused.id) == head(window))
    }

    fn home(&self) -> Rect {
        self.screens
            .first()
            .map_or_else(Rect::default, |screen| screen.area)
    }

    const fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    const fn next_serial(&mut self) -> u32 {
        self.last_serial = self.last_serial.wrapping_add(1);
        self.last_serial
    }

    fn commit(&mut self, id: SurfaceId) {
        const MOST_THAT_WAIT: usize = 1024;

        if self.is_told_nothing_by_the_x_server(id) {
            return;
        }

        let number = self.next_number();
        let Some(surface) = self.surfaces.get_mut(&id) else {
            return;
        };
        let raw = surface.raw.clone();
        let waits_too_long = surface.queued.len() >= MOST_THAT_WAIT;
        let mut change = surface.next();

        if let Some(Some(attached)) = &mut change.attached {
            self.lending.is_committed(attached);
        }

        let fences = match &surface.timed {
            Some(timed) => timeline::agreed(timed, &mut change).into_iter().collect(),
            None => change
                .attached
                .iter()
                .flatten()
                .flat_map(Attached::fences)
                .collect(),
        };

        surface.queued.push_back(Queued {
            number,
            change,
            fences,
            crossing: Crossing::default(),
        });
        self.let_through(id);

        if waits_too_long {
            self.cut_off(&raw, "too many of its pictures wait");
        }
    }

    fn is_told_nothing_by_the_x_server(&self, id: SurfaceId) -> bool {
        self.surfaces.get(&id).is_some_and(|surface| {
            surface.stack == [id]
                && surface.pending.says_nothing()
                && self.x11.is_of_the_server(&surface.raw)
        })
    }

    fn let_through(&mut self, id: SurfaceId) {
        let mut next = Some(id);

        while let Some(id) = next {
            while self.may_pass(id) {
                let waits = self.waits(id);
                let Some(surface) = self.surfaces.get_mut(&id) else {
                    return;
                };

                if let Some(Queued { change, .. }) = surface.queued.pop_front() {
                    if let Some(attached) = &change.attached {
                        surface.was_carried_over = attached
                            .as_ref()
                            .is_some_and(|attached| attached.copy.is_some());
                    }

                    surface.waiting.followed_by(change);
                }

                if !waits {
                    self.apply_what_waited(id);
                }
            }

            next = self
                .surfaces
                .get(&id)
                .and_then(Surface::part)
                .and_then(|part| part.of);
        }
    }

    fn may_pass(&mut self, id: SurfaceId) -> bool {
        if let Some(first) = self
            .surfaces
            .get_mut(&id)
            .and_then(|surface| surface.queued.front_mut())
        {
            first.fences.retain(|fence| !fence.is_reached());
        }

        if self.waits_to_be_carried(id) || self.is_held(id) {
            return false;
        }

        let Some(surface) = self.surfaces.get_mut(&id) else {
            return false;
        };
        let Some(first) = surface.queued.front() else {
            return false;
        };

        if !first.fences.is_empty() {
            return false;
        }

        let number = first.number;
        let parts = first
            .change
            .stack
            .as_ref()
            .unwrap_or(&surface.stack)
            .clone();
        let is_held_up = |part: &SurfaceId| {
            self.surfaces.get(part).is_some_and(|surface| {
                surface.part().is_some_and(|part| part.waits_for_its_parent)
                    && surface
                        .queued
                        .front()
                        .is_some_and(|queued| queued.number < number)
            })
        };

        !parts.iter().any(is_held_up)
    }

    fn apply_what_waited(&mut self, id: SurfaceId) {
        let stale = self
            .surfaces
            .get(&id)
            .map(|surface| self.stale_once_applied(id, &surface.waiting))
            .unwrap_or_default();
        let covered = self
            .surfaces
            .get(&id)
            .and_then(|surface| match surface.role {
                Some(Role::Toplevel { window }) if stale == Stale::Everywhere => {
                    Some((window, self.cover_of(window)))
                }

                _ => None,
            });
        let former = self.size_of(id);
        let Some(surface) = self.surfaces.get_mut(&id) else {
            return;
        };
        let mut change: Change = mem::take(&mut surface.waiting);

        let geometry = change.geometry.take();
        let icon = change.icon.take();
        let serial = change.serial.take();
        let is_bare = matches!(change.attached, Some(None));
        let is_drawn_anew = matches!(change.attached, Some(Some(_)));
        let moved = change.moved;

        if change.sets_a_beat {
            surface.awaits_a_beat = Some(self.now);
        }

        let places = surface.take_on(change);

        surface.answers_the_oldest_callbacks(self.now);
        surface.refuses_what_cannot_be_read();

        if let (Some(viewport), Some((fault, why))) = (&surface.viewport, surface.fault()) {
            viewport.post_error(fault, why);
        }

        let parts = surface.stack.clone();

        if is_bare {
            self.forgotten.push(id);
        }

        for (moved, to) in places {
            if let Some(Surface {
                role: Some(Role::Part(part)),
                ..
            }) = self.surfaces.get_mut(&moved)
            {
                part.at = to;
            }
        }

        for part in parts {
            let waited = self
                .surfaces
                .get(&part)
                .and_then(Surface::part)
                .is_some_and(|part| part.waits_for_its_parent);

            if part != id && waited {
                self.apply_what_waited(part);
            }
        }

        if let Some(serial) = serial {
            self.is_drawn_with(id, serial);
        }

        if is_drawn_anew {
            self.shows_a_sign_of_life(id);
        }

        let before = self.origin_of(id);
        let role = self.surfaces.get(&id).and_then(|surface| surface.role);

        match role {
            Some(Role::Toplevel { window }) => {
                let mut icon_changed = false;

                if let Some(toplevel) = self.toplevels.get_mut(&window) {
                    toplevel.shown = geometry.or(toplevel.shown);

                    if let Some(icon) = icon
                        && toplevel.icon != icon
                    {
                        toplevel.icon = icon;
                        icon_changed = true;
                        self.is_stale |= toplevel.wants_a_bar;
                    }
                }

                let lay = self.desktop.window(window).map(|known| known.floating);

                self.x11_is_drawn(window);
                self.frame_the_window(window);
                self.settle(window);
                self.adjust_popups();

                let lies = self.desktop.window(window).map(|known| known.floating);

                if icon_changed {
                    self.ask_for_icons();
                    self.tell_the_watchers();
                    self.is_stale |= self.has_a_switcher();
                } else if lies != lay && !self.is_in_the_hand(window) {
                    self.tell_the_watchers();
                }
            }

            Some(Role::Popup) => {
                self.settle_popup(id, geometry);
                self.adjust_popups();
            }

            Some(Role::ShellPart) => self.settle_part(id),

            Some(Role::Pointer | Role::Tool(_)) => {
                self.shift_the_look(id, moved);
                self.has_the_pointer_moved = true;
            }

            Some(Role::Loose | Role::InputPopup) => self.is_stale |= stale == Stale::Everywhere,
            _ => {}
        }

        self.is_stale |= self.origin_of(id) != before;
        self.is_stale |= matches!(
            role,
            Some(Role::Toplevel { .. } | Role::ShellPart | Role::Part(_))
        ) && self.size_of(id) != former;
        self.stale.join(stale);
        self.captures.has_something_new |= !self.is_locked()
            && self
                .window_of(id)
                .is_some_and(|window| self.captures.watches(window));

        if covered.is_some_and(|(window, before)| self.cover_of(window) != before) {
            self.look_who_is_seen();
        }

        if self.has_miniatures(id) {
            self.look_at_the_miniatures();
        }
    }

    fn above(&self, id: SurfaceId) -> Vec<SurfaceId> {
        let mut above = Vec::new();
        let mut next = Some(id);

        while let Some(parent) = next
            .and_then(|id| self.surfaces.get(&id))
            .and_then(Surface::part)
            .and_then(|part| part.of)
        {
            above.push(parent);
            next = Some(parent);
        }

        above
    }

    fn waits(&self, id: SurfaceId) -> bool {
        let waits = |id: &SurfaceId| {
            self.surfaces
                .get(id)
                .and_then(Surface::part)
                .is_some_and(|part| part.of.is_some() && part.waits_for_its_parent)
        };

        waits(&id) || self.above(id).iter().any(waits)
    }

    fn take_out(&mut self, id: SurfaceId) {
        let parent = self
            .surfaces
            .get_mut(&id)
            .and_then(|surface| match &mut surface.role {
                Some(Role::Part(part)) => part.of.take(),
                _ => None,
            });

        if let Some(parent) = parent.and_then(|parent| self.surfaces.get_mut(&parent)) {
            parent.stack.retain(|part| *part != id);

            if let Some(stack) = &mut parent.pending.stack {
                stack.retain(|part| *part != id);
            }

            if let Some(stack) = &mut parent.waiting.stack {
                stack.retain(|part| *part != id);
            }

            self.is_stale = true;
        }
    }

    fn forget(&mut self, id: SurfaceId) {
        self.take_out(id);

        let Some(mut surface) = self.surfaces.remove(&id) else {
            return;
        };

        self.keeps_what_is_behind(id, &mut surface);
        self.close_popup(id);
        self.dismiss_those_of(id);
        self.leave_a_part(id);
        self.forget_the_input_popups_on(id);
        self.asking.forget(id);
        self.x11_without(id);

        if let Some(Role::Toplevel { window }) = surface.role
            && self.desktop.window(window).is_some()
        {
            self.keep_where_it_was(window);
            self.desktop.close(window);
            self.tell_windows();
        }

        for part in surface.stack {
            if let Some(Surface {
                role: Some(Role::Part(part)),
                ..
            }) = self.surfaces.get_mut(&part)
            {
                part.of = None;
            }
        }

        presented::discard(
            [
                surface.feedbacks,
                surface.waiting.feedbacks,
                surface.pending.feedbacks,
            ]
            .into_iter()
            .flatten(),
        );
        self.pads_are_without(id);
        self.is_without(id);
        self.drags_without(id);
        self.holds_without(id);
        self.forgotten.push(id);
        self.raised.retain(|_, raised| *raised != id);
        self.is_stale = true;
        self.look_at_the_miniatures();
    }
}

const fn nearest(at: i32, first: i32, last: i32) -> i32 {
    if at - first <= last - at { first } else { last }
}

fn shifted(at: Point, geometry: Option<Rect>) -> Point {
    let inset = geometry.unwrap_or_default().origin;

    Point {
        x: at.x.saturating_sub(inset.x),
        y: at.y.saturating_sub(inset.y),
    }
}
