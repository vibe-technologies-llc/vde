use vde_wm::WindowId;
use wayland_protocols::{
    wp::keyboard_shortcuts_inhibit::zv1::server::{
        zwp_keyboard_shortcuts_inhibit_manager_v1::{self, ZwpKeyboardShortcutsInhibitManagerV1},
        zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
    },
    xwayland::keyboard_grab::zv1::server::{
        zwp_xwayland_keyboard_grab_manager_v1::{self, ZwpXwaylandKeyboardGrabManagerV1},
        zwp_xwayland_keyboard_grab_v1::{self, ZwpXwaylandKeyboardGrabV1},
    },
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::{Shell, Visitor, surface::SurfaceId};

#[derive(Debug)]
enum Asked {
    ByAProgram(ZwpKeyboardShortcutsInhibitorV1),
    ByAGrab {
        raw: ZwpXwaylandKeyboardGrabV1,
        above: Option<WindowId>,
    },
}

#[derive(Debug)]
pub struct Inhibitor {
    by: Asked,
    surface: SurfaceId,
    is_active: bool,
}

impl Shell {
    pub fn takes_all_keys(&self) -> bool {
        self.inhibitors
            .iter()
            .any(|inhibitor| inhibitor.is_active && Some(inhibitor.surface) == self.typed_into())
            || self.gives_all_keys_by_a_rule()
    }

    pub(super) fn cover_that_grabbed_the_keys(&self) -> Option<SurfaceId> {
        let focused = || self.desktop.focused().map(|window| window.id);

        self.inhibitors
            .iter()
            .rev()
            .find(|inhibitor| {
                matches!(inhibitor.by, Asked::ByAGrab { above, .. } if above == focused())
                    && self.covers_a_screen_loosely(inhibitor.surface)
            })
            .map(|inhibitor| inhibitor.surface)
    }

    pub(super) fn heed_the_covers(&mut self) {
        let has_a_grab = self
            .inhibitors
            .iter()
            .any(|inhibitor| matches!(inhibitor.by, Asked::ByAGrab { .. }));

        if has_a_grab {
            self.focus();
        }
    }

    fn gives_all_keys_by_a_rule(&self) -> bool {
        self.typed_into()
            .filter(|surface| self.ruling.hears_the_shortcuts != Some(*surface))
            .and_then(|surface| self.ruled_of(surface))
            .is_some_and(|ruled| ruled.gets_all_keys == Some(true))
    }

    pub fn learns_a_key(&self) -> bool {
        const SETTINGS: &str = "vde-settings";

        self.takes_all_keys()
            && self
                .desktop
                .focused()
                .and_then(|window| self.toplevels.get(&window.id))
                .filter(|toplevel| toplevel.app_id == SETTINGS)
                .and_then(|toplevel| self.surfaces.get(&toplevel.surface)?.raw.client())
                .and_then(|client| Some(client.get_data::<Visitor>()?.is_ours))
                .unwrap_or_default()
    }

    pub fn hear_the_shortcuts_again(&mut self) {
        let typed_into = self.typed_into();

        self.ruling.hears_the_shortcuts = typed_into;

        for inhibitor in &mut self.inhibitors {
            if inhibitor.is_active && Some(inhibitor.surface) == typed_into {
                inhibitor.is_active = false;

                if let Asked::ByAProgram(raw) = &inhibitor.by {
                    raw.inactive();
                }
            }
        }
    }

    pub(super) fn take_back_all_keys(&mut self) {
        let all = std::mem::take(&mut self.inhibitors);
        let (kept, refused): (Vec<Inhibitor>, Vec<Inhibitor>) =
            all.into_iter().partition(|inhibitor| {
                match &inhibitor.by {
                    Asked::ByAProgram(raw) => raw.client(),
                    Asked::ByAGrab { raw, .. } => raw.client(),
                }
                .is_some_and(|client| self.lets::<ZwpKeyboardShortcutsInhibitManagerV1>(&client))
            });

        self.inhibitors = kept;

        for gone in refused.iter().filter(|gone| gone.is_active) {
            if let Asked::ByAProgram(raw) = &gone.by {
                raw.inactive();
            }
        }
    }

    pub(super) fn gives_all_keys_to(&mut self, surface: SurfaceId) {
        self.ruling.hears_the_shortcuts = None;

        for inhibitor in &mut self.inhibitors {
            if inhibitor.surface == surface && !inhibitor.is_active {
                inhibitor.is_active = true;

                if let Asked::ByAProgram(raw) = &inhibitor.by {
                    raw.active();
                }
            }
        }
    }
}

impl Dispatch<ZwpKeyboardShortcutsInhibitManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwpKeyboardShortcutsInhibitManagerV1,
        request: zwp_keyboard_shortcuts_inhibit_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zwp_keyboard_shortcuts_inhibit_manager_v1::Request::InhibitShortcuts {
            id,
            surface,
            ..
        } = request
        else {
            return;
        };
        let made = data.init(id, ());
        let Some(&surface) = surface.data::<SurfaceId>() else {
            return;
        };

        if shell
            .inhibitors
            .iter()
            .any(|inhibitor| inhibitor.surface == surface)
        {
            raw.post_error(
                zwp_keyboard_shortcuts_inhibit_manager_v1::Error::AlreadyInhibited,
                "the surface is given all keys already",
            );
            return;
        }

        if !shell.lets::<ZwpKeyboardShortcutsInhibitManagerV1>(client) {
            return;
        }

        shell.inhibitors.push(Inhibitor {
            by: Asked::ByAProgram(made),
            surface,
            is_active: false,
        });

        if shell.typed_into() == Some(surface) {
            shell.gives_all_keys_to(surface);
        }
    }
}

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpKeyboardShortcutsInhibitorV1,
        _: zwp_keyboard_shortcuts_inhibitor_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpKeyboardShortcutsInhibitorV1, (): &()) {
        shell
            .inhibitors
            .retain(|inhibitor| !matches!(&inhibitor.by, Asked::ByAProgram(known) if known == raw));
    }
}

impl Dispatch<ZwpXwaylandKeyboardGrabManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwpXwaylandKeyboardGrabManagerV1,
        request: zwp_xwayland_keyboard_grab_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zwp_xwayland_keyboard_grab_manager_v1::Request::GrabKeyboard { id, surface, .. } =
            request
        else {
            return;
        };
        let made = data.init(id, ());
        let Some(&surface) = surface.data::<SurfaceId>() else {
            return;
        };

        if !shell.lets::<ZwpKeyboardShortcutsInhibitManagerV1>(client) {
            return;
        }

        shell.inhibitors.push(Inhibitor {
            by: Asked::ByAGrab {
                raw: made,
                above: shell.desktop.focused().map(|window| window.id),
            },
            surface,
            is_active: false,
        });
        shell.focus();

        if shell.typed_into() == Some(surface) {
            shell.gives_all_keys_to(surface);
        }
    }
}

impl Dispatch<ZwpXwaylandKeyboardGrabV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpXwaylandKeyboardGrabV1,
        _: zwp_xwayland_keyboard_grab_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpXwaylandKeyboardGrabV1, (): &()) {
        shell.inhibitors.retain(
            |inhibitor| !matches!(&inhibitor.by, Asked::ByAGrab { raw: known, .. } if known == raw),
        );
        shell.focus();
    }
}
