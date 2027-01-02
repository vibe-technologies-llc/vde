use vde_core::{Edge, Rect};
use vde_protocol::client::{
    vde_hands_v1::VdeHandsV1,
    vde_shell_surface_v1::{Hiding, VdeShellSurfaceV1},
    vde_shell_v1::{self, VdeShellV1},
};
use wayland_client::{
    Proxy, QueueHandle,
    protocol::{wl_output::WlOutput, wl_surface::WlSurface},
};
use wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface;
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use crate::{Error, Result, hearing::Globals, popup::Raised, state::State};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hides {
    #[default]
    Never,
    WhenTouched,
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bearing {
    pub floats: u32,
    pub shades: u32,
    pub clears: u32,
    pub hides: Hides,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Station {
    Panel {
        edge: Edge,
        thickness: u32,
        bearing: Bearing,
    },
    Wallpaper,
    Overlay,
    Notices,
    Level,
    List,
    Lock,
    Cover,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Screen(pub(crate) u32);

#[derive(Clone, Debug)]
pub(crate) enum Frame {
    Window(XdgSurface),
    Part(VdeShellSurfaceV1),
    Cover(ZwlrLayerSurfaceV1),
    Popup(Raised),
}

impl From<Hides> for Hiding {
    fn from(hides: Hides) -> Self {
        match hides {
            Hides::Never => Self::Never,
            Hides::WhenTouched => Self::WhenTouched,
            Hides::Always => Self::Always,
        }
    }
}

impl Frame {
    pub fn is_seen_as(&self, (left, top, width, height): (i32, i32, i32, i32)) {
        match self {
            Self::Window(window) | Self::Popup(Raised { shell: window, .. }) => {
                window.set_window_geometry(left, top, width, height);
            }

            Self::Part(_) | Self::Cover(_) => {}
        }
    }

    pub fn has_its_card_at(&self, card: Rect) {
        let Rect { origin, size } = card;

        if let Self::Part(part) = self {
            part.card(origin.x, origin.y, size.width, size.height);
        }
    }

    pub fn asks_for_the_keys(&self, wanted: bool) {
        if let Self::Part(part) = self {
            part.take_keys(u32::from(wanted));
        }
    }

    pub fn bears_itself(&self, thickness: u32, bearing: Bearing) {
        if let Self::Part(part) = self {
            part.thicken(thickness);
            part.float(bearing.floats, bearing.shades);
            part.clear(bearing.clears);
            part.hide(bearing.hides.into());
        }
    }

    pub fn hides_its_keys(&self) {
        if let Self::Part(part) = self {
            part.hides_its_keys();
        }
    }

    pub fn stays(&self, wanted: bool) {
        if let Self::Part(part) = self {
            part.stay(u32::from(wanted));
        }
    }

    pub fn acknowledge(&self, serial: u32) {
        match self {
            Self::Window(window) | Self::Popup(Raised { shell: window, .. }) => {
                window.ack_configure(serial);
            }

            Self::Part(part) => part.ack_configure(serial),
            Self::Cover(cover) => cover.ack_configure(serial),
        }
    }

    pub fn destroy(&self) {
        match self {
            Self::Window(window) => window.destroy(),
            Self::Part(part) => part.destroy(),
            Self::Cover(cover) => cover.destroy(),

            Self::Popup(Raised { shell, popup, .. }) => {
                popup.destroy();
                shell.destroy();
            }
        }
    }
}

impl Station {
    pub(crate) fn taken(
        self,
        screen: Option<Screen>,
        surface: &WlSurface,
        globals: &Globals,
        queue: &QueueHandle<State>,
    ) -> Result<Frame> {
        const OUTPUT: u32 = 1;
        const SHOWS_LEVELS: u32 = 2;

        let output: Option<WlOutput> =
            screen.map(|screen| globals.registry().bind(screen.0, OUTPUT, queue, ()));
        let named_one = || {
            output
                .as_ref()
                .ok_or(Error::NoScreenGiven { station: self })
        };

        let is_a_part = || {
            globals.contents().with_list(|offered| {
                offered
                    .iter()
                    .any(|global| global.interface == VdeShellV1::interface().name)
            })
        };

        if self == Self::Cover || matches!(self, Self::Overlay | Self::Level) && !is_a_part() {
            let cover = covered(surface, output.as_ref(), globals, queue)?;

            if self == Self::Level {
                lies_at_the_top_without_the_keys(&cover);
            }

            return Ok(Frame::Cover(cover));
        }

        if self == Self::Notices && !is_a_part() {
            return card(surface, output.as_ref(), globals, queue).map(Frame::Part);
        }

        let shell: VdeShellV1 = globals
            .bind(queue, 1..=2, ())
            .map_err(|_| Error::NotOffered {
                interface: VdeShellV1::interface().name,
            })?;
        let part = match self {
            Self::Wallpaper => shell.get_wallpaper(surface, named_one()?, queue, ()),

            Self::Level if shell.version() >= SHOWS_LEVELS => {
                shell.get_level(surface, output.as_ref(), queue, ())
            }

            Self::Notices | Self::Level => shell.get_notices(surface, output.as_ref(), queue, ()),

            Self::List => shell.get_list(surface, output.as_ref(), queue, ()),
            Self::Overlay => shell.get_overlay(surface, output.as_ref(), queue, ()),
            Self::Lock | Self::Cover => shell.get_lock(surface, named_one()?, queue, ()),

            Self::Panel {
                edge,
                thickness,
                bearing,
            } => {
                let panel =
                    shell.get_panel(surface, output.as_ref(), named(edge), thickness, queue, ());

                if bearing.floats > 0 {
                    panel.float(bearing.floats, bearing.shades);
                }

                if bearing.clears > 0 {
                    panel.clear(bearing.clears);
                }

                if bearing.hides != Hides::Never {
                    panel.hide(bearing.hides.into());
                }

                panel
            }
        };

        shell.destroy();
        Ok(Frame::Part(part))
    }
}

fn covered(
    surface: &WlSurface,
    output: Option<&WlOutput>,
    globals: &Globals,
    queue: &QueueHandle<State>,
) -> Result<ZwlrLayerSurfaceV1> {
    const OVER_EVERYTHING: i32 = -1;

    let shell: ZwlrLayerShellV1 =
        globals
            .bind(queue, 3..=4, ())
            .map_err(|_| Error::NotOffered {
                interface: ZwlrLayerShellV1::interface().name,
            })?;
    let cover = shell.get_layer_surface(
        surface,
        output,
        Layer::Overlay,
        "cover".to_owned(),
        queue,
        (),
    );

    cover.set_anchor(Anchor::all());
    cover.set_exclusive_zone(OVER_EVERYTHING);
    cover.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    shell.destroy();
    Ok(cover)
}

fn lies_at_the_top_without_the_keys(level: &ZwlrLayerSurfaceV1) {
    const HEIGHT: u32 = 100;

    level.set_anchor(Anchor::Top | Anchor::Left | Anchor::Right);
    level.set_size(0, HEIGHT);
    level.set_keyboard_interactivity(KeyboardInteractivity::None);
}

fn card(
    surface: &WlSurface,
    output: Option<&WlOutput>,
    globals: &Globals,
    queue: &QueueHandle<State>,
) -> Result<VdeShellSurfaceV1> {
    let hands: VdeHandsV1 = globals
        .bind(queue, 1..=1, ())
        .map_err(|_| Error::NotOffered {
            interface: VdeHandsV1::interface().name,
        })?;

    Ok(hands.get_card(surface, output, queue, ()))
}

const fn named(edge: Edge) -> vde_shell_v1::Edge {
    match edge {
        Edge::Top => vde_shell_v1::Edge::Top,
        Edge::Bottom => vde_shell_v1::Edge::Bottom,
        Edge::Left => vde_shell_v1::Edge::Left,
        Edge::Right => vde_shell_v1::Edge::Right,
    }
}
