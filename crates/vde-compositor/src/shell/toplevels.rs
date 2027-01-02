use std::process;

use vde_core::Rect;
use vde_wm::{Placement, WindowId};
use wayland_protocols::ext::foreign_toplevel_list::v1::server::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};
use wayland_protocols_wlr::foreign_toplevel::v1::server::{
    zwlr_foreign_toplevel_handle_v1::{self, State, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_output::WlOutput,
};

use super::{
    Shell,
    offering::{Audience, Withdrawn},
    screens::Screen,
    surface::SurfaceId,
};

const FULLSCREEN_SINCE: u32 = 2;
const PARENT_SINCE: u32 = 3;

#[derive(Debug)]
struct Known {
    window: WindowId,
    title: String,
    app_id: String,
    raw: ExtForeignToplevelHandleV1,
}

#[derive(Debug)]
pub struct Listener {
    raw: ExtForeignToplevelListV1,
    known: Vec<Known>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct About {
    title: String,
    app_id: String,
    is_maximized: bool,
    is_minimized: bool,
    is_activated: bool,
    is_fullscreen: bool,
    screens: Vec<String>,
    parent: Option<WindowId>,
}

#[derive(Debug)]
struct Shown {
    window: WindowId,
    raw: Option<ZwlrForeignToplevelHandleV1>,
    about: About,
    outputs: Vec<WlOutput>,
    parent_told: Option<WindowId>,
}

#[derive(Debug)]
pub struct ForeignManager {
    raw: ZwlrForeignToplevelManagerV1,
    shown: Vec<Shown>,
}

impl Listener {
    fn hears(&mut self, open: &[(WindowId, String, String)], handle: &DisplayHandle) {
        for gone in self
            .known
            .extract_if(.., |known| !open.iter().any(|(id, ..)| *id == known.window))
        {
            gone.raw.closed();
        }

        for (window, title, app_id) in open {
            if let Some(known) = self.known.iter_mut().find(|known| known.window == *window) {
                let is_same = known.title == *title && known.app_id == *app_id;

                if !is_same {
                    known.title.clone_from(title);
                    known.app_id.clone_from(app_id);
                    known.tell();
                }
            } else if let Some(raw) = self.announced(*window, handle) {
                let known = Known {
                    window: *window,
                    title: title.clone(),
                    app_id: app_id.clone(),
                    raw,
                };

                known.raw.identifier(identifier_of(*window));
                known.tell();
                self.known.push(known);
            }
        }
    }

    fn announced(
        &self,
        window: WindowId,
        handle: &DisplayHandle,
    ) -> Option<ExtForeignToplevelHandleV1> {
        let made = self
            .raw
            .client()?
            .create_resource::<ExtForeignToplevelHandleV1, _, Shell>(
                handle,
                self.raw.version(),
                window,
            )
            .ok()?;

        self.raw.toplevel(&made);
        Some(made)
    }
}

impl Known {
    fn tell(&self) {
        self.raw.title(self.title.clone());
        self.raw.app_id(self.app_id.clone());
        self.raw.done();
    }
}

impl ForeignManager {
    fn hears(&mut self, open: &[(WindowId, About)], screens: &[Screen], handle: &DisplayHandle) {
        for gone in self
            .shown
            .extract_if(.., |shown| !open.iter().any(|(id, _)| *id == shown.window))
        {
            if let Some(raw) = gone.raw {
                raw.closed();
            }
        }

        let mut newly_added: Vec<WindowId> = Vec::new();

        for (window, about) in open {
            if self.shown.iter().any(|shown| shown.window == *window) {
                continue;
            }

            if let Some(raw) = self.announced(*window, handle) {
                self.shown.push(Shown {
                    window: *window,
                    raw: Some(raw),
                    about: about.clone(),
                    outputs: Vec::new(),
                    parent_told: None,
                });
                newly_added.push(*window);
            }
        }

        for (window, now) in open {
            let is_new = newly_added.contains(window);
            let parent_handle = now.parent.and_then(|parent| {
                self.shown
                    .iter()
                    .find(|known| known.window == parent)
                    .and_then(|known| known.raw.clone())
            });
            let desired_outputs: Vec<WlOutput> = screens
                .iter()
                .filter(|screen| now.screens.contains(&screen.shown.name))
                .flat_map(|screen| &screen.bound)
                .filter(|output| output.id().same_client_as(&self.raw.id()) && output.is_alive())
                .cloned()
                .collect();

            let Some(shown) = self.shown.iter_mut().find(|shown| shown.window == *window) else {
                continue;
            };
            let Some(raw) = &shown.raw else {
                continue;
            };

            shown.outputs.retain(Resource::is_alive);

            if is_new {
                raw.title(now.title.clone());
                raw.app_id(now.app_id.clone());

                for output in &desired_outputs {
                    raw.output_enter(output);
                }

                raw.state(packed_states(now, raw.version()));

                if raw.version() >= PARENT_SINCE && parent_handle.is_some() {
                    raw.parent(parent_handle.as_ref());
                    shown.parent_told = now.parent;
                }

                raw.done();
                shown.about = now.clone();
                shown.outputs = desired_outputs;
                continue;
            }

            let mut changed = false;

            if shown.about.title != now.title {
                raw.title(now.title.clone());
                changed = true;
            }

            if shown.about.app_id != now.app_id {
                raw.app_id(now.app_id.clone());
                changed = true;
            }

            for old in &shown.outputs {
                if !desired_outputs.contains(old) {
                    raw.output_leave(old);
                    changed = true;
                }
            }

            for added in &desired_outputs {
                if !shown.outputs.contains(added) {
                    raw.output_enter(added);
                    changed = true;
                }
            }

            if packed_states(&shown.about, raw.version()) != packed_states(now, raw.version()) {
                raw.state(packed_states(now, raw.version()));
                changed = true;
            }

            if raw.version() >= PARENT_SINCE && shown.parent_told != now.parent {
                raw.parent(parent_handle.as_ref());
                shown.parent_told = now.parent;
                changed = true;
            }

            shown.outputs = desired_outputs;
            shown.about = now.clone();

            if changed {
                raw.done();
            }
        }
    }

    fn announced(
        &self,
        window: WindowId,
        handle: &DisplayHandle,
    ) -> Option<ZwlrForeignToplevelHandleV1> {
        let made = self
            .raw
            .client()?
            .create_resource::<ZwlrForeignToplevelHandleV1, _, Shell>(
                handle,
                self.raw.version(),
                window,
            )
            .ok()?;

        self.raw.toplevel(&made);
        Some(made)
    }

    fn forgets(&mut self, handle: &ZwlrForeignToplevelHandleV1) {
        for shown in &mut self.shown {
            if shown.raw.as_ref() == Some(handle) {
                shown.raw = None;
            }
        }
    }
}

impl Shell {
    pub(super) fn take_back_the_lists_of_windows(&mut self) {
        let listeners = std::mem::take(&mut self.listeners);
        let (kept, refused): (Vec<Listener>, Vec<Listener>) = listeners
            .into_iter()
            .partition(|listener| self.still_lets::<ExtForeignToplevelListV1>(&listener.raw));

        self.listeners = kept;

        for listener in refused {
            for known in &listener.known {
                known.raw.closed();
            }

            listener.raw.finished();
        }

        let managers = std::mem::take(&mut self.foreign_managers);
        let (kept, refused): (Vec<ForeignManager>, Vec<ForeignManager>) = managers
            .into_iter()
            .partition(|manager| self.still_lets::<ZwlrForeignToplevelManagerV1>(&manager.raw));

        self.foreign_managers = kept;

        for manager in refused {
            for raw in manager.shown.into_iter().filter_map(|shown| shown.raw) {
                raw.closed();
            }

            self.offering
                .withdraw(self.now, Withdrawn::WindowManager(manager.raw));
        }
    }

    pub(super) fn tell_the_listeners(&mut self) {
        if self.is_locked() {
            return;
        }

        if !self.listeners.is_empty() {
            let mut open: Vec<(WindowId, String, String)> = self
                .toplevels
                .iter()
                .filter(|(id, _)| self.desktop.window(**id).is_some())
                .map(|(id, toplevel)| (*id, toplevel.title.clone(), toplevel.app_id.clone()))
                .collect();

            open.sort_by_key(|(window, ..)| window.0);

            for listener in &mut self.listeners {
                listener.hears(&open, &self.handle);
            }
        }

        self.tell_the_foreign_managers();
    }

    fn tell_the_foreign_managers(&mut self) {
        if self.foreign_managers.is_empty() || self.is_locked() {
            return;
        }

        let focused = self.desktop.focused().map(|window| window.id);
        let mut open: Vec<(WindowId, About)> = self
            .toplevels
            .iter()
            .filter_map(|(id, toplevel)| {
                let window = self.desktop.window(*id)?;
                let area = self.area_of_window(window);

                let screens = if window.is_minimized || !self.desktop.is_here(*id) {
                    Vec::new()
                } else {
                    self.screens
                        .iter()
                        .filter(|screen| screen.area.meets(&area))
                        .map(|screen| screen.shown.name.clone())
                        .collect()
                };

                Some((
                    *id,
                    About {
                        title: toplevel.title.clone(),
                        app_id: toplevel.app_id.clone(),
                        is_maximized: window.placement == Placement::Maximized,
                        is_minimized: window.is_minimized,
                        is_activated: focused == Some(*id),
                        is_fullscreen: window.placement == Placement::Fullscreen,
                        screens,
                        parent: window.parent,
                    },
                ))
            })
            .collect();

        open.sort_by_key(|(window, _)| window.0);

        for manager in &mut self.foreign_managers {
            manager.hears(&open, &self.screens, &self.handle);
        }
    }
}

impl GlobalDispatch<ExtForeignToplevelListV1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<ExtForeignToplevelListV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let raw = data.init(new, ());

        shell.gives_or_asks::<ExtForeignToplevelListV1>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            if !may {
                raw.finished();
                return;
            }

            shell.listeners.push(Listener {
                raw,
                known: Vec::new(),
            });
            shell.tell_the_listeners();
        });
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtForeignToplevelListV1,
        request: ext_foreign_toplevel_list_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let is_listening = shell.listeners.iter().any(|listener| listener.raw == *raw);

        if is_listening && matches!(request, ext_foreign_toplevel_list_v1::Request::Stop) {
            shell.listeners.retain(|listener| listener.raw != *raw);
            raw.finished();
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtForeignToplevelListV1, (): &()) {
        shell.listeners.retain(|listener| listener.raw != *raw);
    }
}

impl Dispatch<ExtForeignToplevelHandleV1, WindowId> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtForeignToplevelHandleV1,
        _: ext_foreign_toplevel_handle_v1::Request,
        _: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ZwlrForeignToplevelManagerV1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<ZwlrForeignToplevelManagerV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let raw = data.init(new, ());

        shell.gives_or_asks::<ZwlrForeignToplevelManagerV1>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            if !may {
                shell
                    .offering
                    .withdraw(shell.now, Withdrawn::WindowManager(raw));
                return;
            }

            shell.foreign_managers.push(ForeignManager {
                raw,
                shown: Vec::new(),
            });
            shell.tell_the_foreign_managers();
        });
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwlrForeignToplevelManagerV1,
        request: zwlr_foreign_toplevel_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, zwlr_foreign_toplevel_manager_v1::Request::Stop) {
            shell.foreign_managers.retain(|manager| manager.raw != *raw);
            shell.offering.keeps_back(raw);
            raw.finished();
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrForeignToplevelManagerV1, (): &()) {
        shell.foreign_managers.retain(|manager| manager.raw != *raw);
        shell.offering.keeps_back(raw);
    }
}

impl Dispatch<ZwlrForeignToplevelHandleV1, WindowId> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwlrForeignToplevelHandleV1,
        request: zwlr_foreign_toplevel_handle_v1::Request,
        window: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, zwlr_foreign_toplevel_handle_v1::Request::Destroy) {
            return;
        }

        if shell.is_locked() || !shell.lets::<ZwlrForeignToplevelManagerV1>(client) {
            return;
        }

        let Some(known) = shell.desktop.window(*window).copied() else {
            return;
        };

        match request {
            zwlr_foreign_toplevel_handle_v1::Request::SetMaximized => {
                if known.placement != Placement::Maximized {
                    shell.put(*window, Placement::Maximized);
                }
            }

            zwlr_foreign_toplevel_handle_v1::Request::UnsetMaximized => {
                if known.placement == Placement::Maximized {
                    shell.put(*window, Placement::Floating);
                }
            }

            zwlr_foreign_toplevel_handle_v1::Request::SetMinimized => {
                shell.minimize(*window);
            }

            zwlr_foreign_toplevel_handle_v1::Request::UnsetMinimized => {
                if known.is_minimized {
                    shell.bring(*window);
                }
            }

            zwlr_foreign_toplevel_handle_v1::Request::Activate { .. } => {
                shell.close_the_overlay();
                shell.bring(*window);
                shell.turns_away_from_what_waits();
            }

            zwlr_foreign_toplevel_handle_v1::Request::Close => {
                shell.ask_to_close(*window);
            }

            zwlr_foreign_toplevel_handle_v1::Request::SetRectangle {
                surface,
                x,
                y,
                width,
                height,
            } => {
                if width < 0 || height < 0 {
                    raw.post_error(
                        zwlr_foreign_toplevel_handle_v1::Error::InvalidRectangle,
                        "a rectangle cannot have a negative size",
                    );
                } else if let Some(panel) = surface.data::<SurfaceId>() {
                    shell.has_its_button_elsewhere(*window, *panel, Rect::new(x, y, width, height));
                }
            }

            zwlr_foreign_toplevel_handle_v1::Request::SetFullscreen { output } => {
                if let Some(screen) = output.and_then(|output| output.data::<String>().cloned()) {
                    shell.bring_to_a_screen(*window, screen);
                }

                if known.placement != Placement::Fullscreen {
                    shell.put(*window, Placement::Fullscreen);
                }
            }

            zwlr_foreign_toplevel_handle_v1::Request::UnsetFullscreen
                if known.placement == Placement::Fullscreen =>
            {
                shell.stop_filling(*window);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrForeignToplevelHandleV1, _: &WindowId) {
        for manager in &mut shell.foreign_managers {
            manager.forgets(raw);
        }
    }
}

pub(super) fn identifier_of(window: WindowId) -> String {
    format!("vde-{}-{}", process::id(), window.0)
}

fn packed_states(about: &About, version: u32) -> Vec<u8> {
    let states = [
        (about.is_maximized, State::Maximized),
        (about.is_minimized, State::Minimized),
        (about.is_activated, State::Activated),
        (
            about.is_fullscreen && version >= FULLSCREEN_SINCE,
            State::Fullscreen,
        ),
    ];

    states
        .into_iter()
        .filter(|(holds, _)| *holds)
        .flat_map(|(_, state)| u32::from(state).to_ne_bytes())
        .collect()
}
