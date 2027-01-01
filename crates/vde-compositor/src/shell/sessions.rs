use std::{path::PathBuf, time::Duration};

use vde_protocol::session_management::server::{
    xdg_session_manager_v1::{self, Reason, XdgSessionManagerV1},
    xdg_session_v1::{self, XdgSessionV1},
    xdg_toplevel_session_v1::{self, XdgToplevelSessionV1},
};
use vde_wm::{Placement, WindowId, whole_within};
use wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum, backend::ClientId,
};

use super::{
    Shell,
    kept_sessions::{Kept, Place, SessionId, Store, load},
    returning::Found,
    tally::{Counted, Counts},
};

#[derive(Debug)]
struct Named {
    raw: XdgToplevelSessionV1,
    window: WindowId,
    name: String,
    awaits_restore: bool,
}

#[derive(Debug)]
struct Open {
    raw: XdgSessionV1,
    id: SessionId,
    reason: Reason,
    windows: Vec<Named>,
    _counted: Option<Counted>,
}

#[derive(Clone, Debug)]
struct Back {
    window: WindowId,
    above: u32,
    session: SessionId,
    process: Option<i32>,
    is_launched: bool,
    at: Duration,
}

#[derive(Debug, Default)]
pub struct Sessions {
    store: Option<Store>,
    kept: Kept,
    open: Vec<Open>,
    back: Vec<Back>,
    keeps_at: Option<Duration>,
}

impl Back {
    fn comes_with(&self, other: &Self) -> bool {
        let is_of_the_program = self.process.is_some() && self.process == other.process;

        self.session == other.session
            || is_of_the_program && !self.is_launched && !other.is_launched
    }
}

impl Sessions {
    fn write(&self) {
        if let Some(store) = &self.store {
            store.write(self.kept.written());
        }
    }
}

impl Shell {
    pub fn keeps_the_sessions_at(&mut self, path: PathBuf) {
        self.sessions.kept = load(&path);
        self.sessions.store = Store::at(path)
            .inspect_err(|error| {
                tracing::warn!(
                    error = error as &dyn std::error::Error,
                    "programs will not find their windows where they were after logging in again"
                );
            })
            .ok();
    }

    pub fn keep_the_sessions_now(&mut self) {
        self.sessions.keeps_at = None;

        let windows: Vec<WindowId> = self
            .sessions
            .open
            .iter()
            .flat_map(|open| open.windows.iter().map(|named| named.window))
            .collect();
        let mut is_news = false;

        for window in windows {
            is_news |= self.remember_in_the_sessions(window, false);
        }

        if is_news {
            self.sessions.write();
        }
    }

    pub(super) fn sessions_have_moved(&mut self) {
        const ONCE_THEY_REST: Duration = Duration::from_millis(500);

        let has_windows = self
            .sessions
            .open
            .iter()
            .any(|open| !open.windows.is_empty());

        if has_windows && self.sessions.keeps_at.is_none() {
            self.sessions.keeps_at = Some(self.now + ONCE_THEY_REST);
        }
    }

    pub(super) const fn keeps_the_sessions_next(&self) -> Option<Duration> {
        self.sessions.keeps_at
    }

    pub(super) fn keep_the_sessions_when_due(&mut self) {
        if self.sessions.keeps_at.is_some_and(|at| at <= self.now) {
            self.keep_the_sessions_now();
        }
    }

    pub(super) fn keep_where_it_was(&mut self, window: WindowId) {
        self.remember_its_place(window);

        if self.remember_in_the_sessions(window, true) {
            self.sessions.write();
        }
    }

    pub(super) fn leave_the_sessions(&mut self, window: WindowId) {
        self.keep_where_it_was(window);

        for open in &mut self.sessions.open {
            open.windows.retain(|named| named.window != window);
        }
    }

    fn remember_in_the_sessions(&mut self, window: WindowId, is_leaving: bool) -> bool {
        let Some(known) = self.desktop.window(window) else {
            return false;
        };
        let place = Place {
            floating: known.floating,
            placement: known.placement,
            is_minimized: known.is_minimized,
            desk: self.desktop.desk_of(window).unwrap_or_default(),
            above: self.desktop.those_below(window),
        };

        let Sessions { kept, open, .. } = &mut self.sessions;
        let mut is_news = false;

        for open in open {
            for named in open.windows.iter().filter(|named| named.window == window) {
                let above = kept
                    .place_of(&open.id, &named.name)
                    .filter(|_| is_leaving)
                    .map_or(place.above, |before| before.above);

                is_news |= kept.keep(&open.id, &named.name, Place { above, ..place });
            }
        }

        is_news
    }

    pub(super) fn restore_from_its_session(&mut self, window: WindowId) {
        let found = self.sessions.open.iter_mut().find_map(|open| {
            let named = open
                .windows
                .iter_mut()
                .find(|named| named.window == window && named.awaits_restore)?;

            named.awaits_restore = false;

            let place = self.sessions.kept.place_of(&open.id, &named.name)?;

            Some((named.raw.clone(), place, open.reason, open.id.clone()))
        });
        let Some((raw, place, reason, session)) = found else {
            return;
        };

        let process = self
            .toplevels
            .get(&window)
            .and_then(|toplevel| self.process_of(toplevel.surface));

        raw.restored();
        self.sessions.back.push(Back {
            window,
            above: place.above,
            session,
            process,
            is_launched: reason == Reason::Launch,
            at: self.now,
        });

        let is_on_a_screen = self
            .screens
            .iter()
            .any(|screen| screen.area.meets(&place.floating));
        let keeps_its_desk = reason != Reason::Launch;

        let floating = match self.screen_below(place.floating) {
            Some(_) if is_on_a_screen && keeps_its_desk => place.floating,
            Some(screen) if is_on_a_screen => whole_within(place.floating, self.free_on(screen)),

            _ => self
                .desktop
                .place_for(place.floating.size, self.free_in_use()),
        };
        let screen = self
            .screen_below(floating)
            .map(|screen| screen.shown.name.clone());
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        if toplevel.wanted == Placement::Floating {
            toplevel.wanted = place.placement;

            if place.placement == Placement::Floating {
                toplevel.asked = Some(toplevel.bounded(floating.size));
            }
        }

        toplevel.wanted_on = toplevel.wanted_on.take().or(screen);
        toplevel.found = Some(Found {
            floating,
            placement: toplevel.wanted,
            desk: keeps_its_desk.then_some(place.desk),
            is_put_away: keeps_its_desk && place.is_minimized,
        });
    }

    pub(super) fn lies_below_those_it_lay_below(&mut self, window: WindowId) {
        const TOGETHER: Duration = Duration::from_secs(10);

        if self.sessions.back.is_empty() {
            return;
        }

        let now = self.now;

        self.sessions
            .back
            .retain(|back| now.saturating_sub(back.at) < TOGETHER);

        let back = &self.sessions.back;
        let Some(own) = back.iter().find(|back| back.window == window) else {
            return;
        };

        let above: Vec<WindowId> = back
            .iter()
            .filter(|other| other.above > own.above && own.comes_with(other))
            .map(|other| other.window)
            .collect();

        self.desktop.goes_below(window, &above);
    }

    fn holds_a_name_for(&self, client: &XdgSessionV1, window: WindowId) -> bool {
        self.sessions
            .open
            .iter()
            .filter(|open| open.raw.id().same_client_as(&client.id()))
            .flat_map(|open| &open.windows)
            .any(|named| named.window == window && named.raw.is_alive())
    }

    fn open_at(&self, raw: &XdgSessionV1) -> Option<usize> {
        self.sessions.open.iter().position(|open| open.raw == *raw)
    }

    fn let_go_of_a_session(&mut self, at: usize) -> Open {
        let windows: Vec<WindowId> = self.sessions.open[at]
            .windows
            .iter()
            .map(|named| named.window)
            .collect();
        let mut is_news = false;

        for window in windows {
            is_news |= self.remember_in_the_sessions(window, true);
        }

        if is_news {
            self.sessions.write();
        }

        self.sessions.open.remove(at)
    }

    fn take_into_a_session(
        &mut self,
        session: &XdgSessionV1,
        raw: XdgToplevelSessionV1,
        toplevel: &XdgToplevel,
        name: String,
        wants_to_be_restored: bool,
    ) {
        let (Some(at), Some(&window)) = (self.open_at(session), toplevel.data::<WindowId>()) else {
            return;
        };

        if wants_to_be_restored
            && self
                .toplevels
                .get(&window)
                .is_some_and(|toplevel| toplevel.was_told())
        {
            session.post_error(
                xdg_session_v1::Error::AlreadyMapped,
                "a window is restored before it is first committed",
            );
            return;
        }

        if self.holds_a_name_for(session, window) {
            session.post_error(
                xdg_session_v1::Error::AlreadyAdded,
                "the window is in a session already",
            );
            return;
        }

        let is_taken = self.sessions.open[at]
            .windows
            .iter()
            .any(|named| named.name == name && named.raw.is_alive());

        if is_taken {
            session.post_error(
                xdg_session_v1::Error::NameInUse,
                "another window has the name",
            );
            return;
        }

        if !self.toplevels.contains_key(&window) {
            return;
        }

        let windows = &mut self.sessions.open[at].windows;

        windows.retain(|named| named.window != window && named.name != name);
        windows.push(Named {
            raw,
            window,
            name,
            awaits_restore: wants_to_be_restored,
        });
        self.sessions_have_moved();
    }

    fn renamed(&mut self, raw: &XdgToplevelSessionV1, name: String) {
        let Some(open) = self
            .sessions
            .open
            .iter_mut()
            .find(|open| open.windows.iter().any(|named| named.raw == *raw))
        else {
            return;
        };

        if open
            .windows
            .iter()
            .any(|named| named.name == name && named.raw != *raw && named.raw.is_alive())
        {
            open.raw.post_error(
                xdg_session_v1::Error::NameInUse,
                "another window has the name",
            );
            return;
        }

        open.windows
            .retain(|named| named.name != name || named.raw == *raw);

        let Some(named) = open.windows.iter_mut().find(|named| named.raw == *raw) else {
            return;
        };
        let before = std::mem::replace(&mut named.name, name);

        if self.sessions.kept.rename(&open.id, &before, &named.name) {
            self.sessions.write();
        }

        self.sessions_have_moved();
    }

    fn get_a_session(
        &mut self,
        manager: &XdgSessionManagerV1,
        raw: XdgSessionV1,
        reason: WEnum<Reason>,
        wanted: Option<String>,
    ) {
        let WEnum::Value(reason) = reason else {
            manager.post_error(
                xdg_session_manager_v1::Error::InvalidReason,
                "there is no such reason",
            );
            return;
        };
        let known = wanted.as_deref().and_then(SessionId::parse).filter(|id| {
            self.sessions.kept.holds(id) || self.sessions.open.iter().any(|open| open.id == *id)
        });

        if let Some(id) = &known {
            let holder = self.sessions.open.iter().position(|open| open.id == *id);

            if let Some(at) = holder {
                if self.sessions.open[at].raw.id().same_client_as(&raw.id()) {
                    manager.post_error(
                        xdg_session_manager_v1::Error::InUse,
                        "the session is in use by this program already",
                    );
                    return;
                }

                self.let_go_of_a_session(at).raw.replaced();
            }
        }

        let id = match known {
            Some(id) => {
                if self.sessions.kept.used(&id) {
                    self.sessions.write();
                }

                raw.restored();
                id
            }

            None => match SessionId::drawn() {
                Ok(id) => {
                    raw.created(id.as_str().to_owned());
                    id
                }

                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "a program is given no session, as no name could be drawn for it"
                    );
                    return;
                }
            },
        };

        let counted = self.count(&raw, Counts::Sessions);

        self.sessions.open.push(Open {
            raw,
            id,
            reason,
            windows: Vec::new(),
            _counted: counted,
        });
    }
}

impl Dispatch<XdgSessionManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        manager: &XdgSessionManagerV1,
        request: xdg_session_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let xdg_session_manager_v1::Request::GetSession {
            id,
            reason,
            session_id,
        } = request
        {
            let raw = data.init(id, ());

            shell.get_a_session(manager, raw, reason, session_id);
        }
    }
}

impl Dispatch<XdgSessionV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgSessionV1,
        request: xdg_session_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_session_v1::Request::Remove => {
                if let Some(at) = shell.open_at(raw) {
                    let gone = shell.sessions.open.remove(at);

                    if shell.sessions.kept.forget(&gone.id) {
                        shell.sessions.write();
                    }
                }
            }

            xdg_session_v1::Request::AddToplevel { id, toplevel, name } => {
                let made = data.init(id, ());

                shell.take_into_a_session(raw, made, &toplevel, name, false);
            }

            xdg_session_v1::Request::RestoreToplevel { id, toplevel, name } => {
                let made = data.init(id, ());

                shell.take_into_a_session(raw, made, &toplevel, name, true);
            }

            xdg_session_v1::Request::RemoveToplevel { name } => {
                let Some(at) = shell.open_at(raw) else {
                    return;
                };
                let open = &mut shell.sessions.open[at];

                open.windows.retain(|named| named.name != name);

                if shell.sessions.kept.forget_a_window(&open.id, &name) {
                    shell.sessions.write();
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &XdgSessionV1, (): &()) {
        if let Some(at) = shell.open_at(raw) {
            shell.let_go_of_a_session(at);
        }
    }
}

impl Dispatch<XdgToplevelSessionV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgToplevelSessionV1,
        request: xdg_toplevel_session_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let xdg_toplevel_session_v1::Request::Rename { name } = request {
            shell.renamed(raw, name);
        }
    }
}
