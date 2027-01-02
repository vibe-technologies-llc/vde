use std::os::fd::AsFd;

use vde_core::{Picture, Point, Rect, Size};
use vde_protocol::server::{
    vde_lookout_v1::{self, VdeLookoutV1},
    vde_window_v1::{self, State, VdeWindowV1},
    vde_windows_seen_v1::{self, VdeWindowsSeenV1},
    vde_windows_v1::{self, VdeWindowsV1},
};
use vde_wm::{Placement, WindowId};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{
    Shell, Stands,
    icons::{SENT_ICON, held},
    offering::Audience,
    screens::Screen,
    seat::Grab,
    surface::SurfaceId,
    toplevels::identifier_of,
};
use crate::words;

const LIES_SINCE: u32 = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Said {
    process: Option<u32>,
    title: String,
    app_id: String,
    icon_name: Option<String>,
    icon: Option<Picture>,
    screen: String,
    desk: (u32, bool),
    state: State,
    size: Size,
    is_maximized: bool,
    is_filling: bool,
    stays_on_top: bool,
    is_kept_from_captures: bool,
    is_hung: bool,
    asks_to_be_seen: bool,
}

#[derive(Clone, Debug)]
struct Open {
    window: WindowId,
    said: Said,
    lies: Option<Rect>,
}

#[derive(Debug)]
struct Known {
    window: WindowId,
    raw: VdeWindowV1,
    said: Said,
    lies: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Desks {
    screen: String,
    count: u32,
    shown: u32,
    asking: u32,
}

#[derive(Clone, Copy, Debug)]
struct Beside<'a> {
    kept_lit_by: Option<&'a String>,
    films: u32,
    remotes: u32,
    layout: u32,
    is_sent_elsewhere: bool,
    is_locked: bool,
    desks: &'a [Desks],
}

#[derive(Debug)]
pub struct Watcher {
    raw: VdeWindowsV1,
    known: Vec<Known>,
    kept_lit_by: Option<String>,
    films: u32,
    remotes: u32,
    layout: u32,
    is_sent_elsewhere: bool,
    is_locked: bool,
    desks: Vec<Desks>,
}

impl Known {
    fn lies_elsewhere(&self, now: Option<Rect>) -> bool {
        now.is_some() && now != self.lies
    }

    fn tell_where_it_lies(&mut self, now: Option<Rect>) {
        if self.lies_elsewhere(now) {
            say_where_it_lies(&self.raw, now);
            self.lies = now;
        }
    }

    fn tell(&mut self, now: &Said) {
        if self.said.title != now.title {
            self.raw.title(now.title.clone());
        }

        if self.said.app_id != now.app_id {
            self.raw.app_id(now.app_id.clone());
        }

        if self.said.icon_name != now.icon_name {
            self.raw
                .icon_name(now.icon_name.clone().unwrap_or_default());
        }

        if self.said.icon != now.icon {
            match &now.icon {
                Some(picture) => send_icon(&self.raw, picture),
                None => self.raw.no_icon(),
            }
        }

        if self.said.screen != now.screen {
            self.raw.screen(now.screen.clone());
        }

        if self.said.desk != now.desk {
            self.raw.desk(now.desk.0, now.desk.1.into());
        }

        if self.said.state != now.state {
            self.raw.state(now.state);
        }

        if self.said.size != now.size {
            self.raw.size(now.size.width, now.size.height);
        }

        if self.said.is_maximized != now.is_maximized {
            self.raw.maximized(now.is_maximized.into());
        }

        if self.said.is_filling != now.is_filling {
            self.raw.fills(now.is_filling.into());
        }

        if self.said.stays_on_top != now.stays_on_top {
            self.raw.on_top(now.stays_on_top.into());
        }

        if self.said.is_kept_from_captures != now.is_kept_from_captures {
            self.raw
                .kept_from_captures(now.is_kept_from_captures.into());
        }

        if self.said.is_hung != now.is_hung {
            self.raw.answers((!now.is_hung).into());
        }

        if self.said.asks_to_be_seen != now.asks_to_be_seen {
            self.raw.asks(now.asks_to_be_seen.into());
        }

        self.said = now.clone();
    }
}

impl Watcher {
    fn hears(
        &mut self,
        open: &[Open],
        Beside {
            kept_lit_by,
            films,
            remotes,
            layout,
            is_sent_elsewhere,
            is_locked,
            desks,
        }: Beside<'_>,
        handle: &DisplayHandle,
    ) {
        let program = kept_lit_by.map(|program| {
            if program.is_empty() {
                words::a_program().to_owned()
            } else {
                program.clone()
            }
        });
        let mut is_news = program != self.kept_lit_by;

        if is_news {
            self.raw.kept_lit(program.clone().unwrap_or_default());
            self.kept_lit_by = program;
        }

        if desks != self.desks {
            for told in desks.iter().filter(|now| !self.desks.contains(now)) {
                self.raw
                    .desks(told.screen.clone(), told.count, told.shown + 1, told.asking);
            }

            self.desks = desks.to_vec();
            is_news = true;
        }

        if films != self.films {
            self.raw.films(films);
            self.films = films;
            is_news = true;
        }

        if remotes != self.remotes {
            self.raw.remotes(remotes);
            self.remotes = remotes;
            is_news = true;
        }

        if layout != self.layout {
            self.raw.layout(layout);
            self.layout = layout;
            is_news = true;
        }

        if is_sent_elsewhere != self.is_sent_elsewhere {
            self.raw.elsewhere(is_sent_elsewhere.into());
            self.is_sent_elsewhere = is_sent_elsewhere;
            is_news = true;
        }

        if is_locked != self.is_locked {
            self.raw.locked(is_locked.into());
            self.is_locked = is_locked;
            is_news = true;
        }

        let gone = self.known.extract_if(.., |known| {
            !open.iter().any(|now| now.window == known.window)
        });

        for known in gone {
            known.raw.closed();
            is_news = true;
        }

        for now in open {
            match self
                .known
                .iter_mut()
                .find(|known| known.window == now.window)
            {
                Some(known) if known.said == now.said && !known.lies_elsewhere(now.lies) => {}

                Some(known) => {
                    known.tell(&now.said);
                    known.tell_where_it_lies(now.lies);
                    is_news = true;
                }

                None => {
                    if let Some(raw) = self.announced(now.window, &now.said, handle) {
                        say_where_it_lies(&raw, now.lies);
                        self.known.push(Known {
                            window: now.window,
                            raw,
                            said: now.said.clone(),
                            lies: now.lies,
                        });
                        is_news = true;
                    }
                }
            }
        }

        if is_news {
            self.raw.done();
        }
    }

    fn announced(
        &self,
        window: WindowId,
        now: &Said,
        handle: &DisplayHandle,
    ) -> Option<VdeWindowV1> {
        let made = self
            .raw
            .client()?
            .create_resource::<VdeWindowV1, _, Shell>(handle, self.raw.version(), window)
            .ok()?;

        self.raw.window(&made);
        made.identifier(identifier_of(window));

        if let Some(process) = now.process {
            made.process(process);
        }

        made.title(now.title.clone());
        made.app_id(now.app_id.clone());

        if let Some(name) = &now.icon_name {
            made.icon_name(name.clone());
        }

        if let Some(picture) = &now.icon {
            send_icon(&made, picture);
        }

        made.screen(now.screen.clone());
        made.desk(now.desk.0, now.desk.1.into());
        made.state(now.state);
        made.size(now.size.width, now.size.height);

        if now.is_maximized {
            made.maximized(1);
        }

        if now.is_filling {
            made.fills(1);
        }

        if now.stays_on_top {
            made.on_top(1);
        }

        if now.is_kept_from_captures {
            made.kept_from_captures(1);
        }

        if now.is_hung {
            made.answers(0);
        }

        if now.asks_to_be_seen {
            made.asks(1);
        }

        Some(made)
    }
}

impl Shell {
    pub(super) fn let_watch(&mut self, raw: VdeWindowsV1) {
        let mut watcher = Watcher {
            raw,
            known: Vec::new(),
            kept_lit_by: None,
            films: 0,
            remotes: 0,
            layout: 0,
            is_sent_elsewhere: false,
            is_locked: false,
            desks: Vec::new(),
        };
        let (open, desks) = (self.said_of_the_windows(), self.desks_told());
        let beside = Beside {
            kept_lit_by: self.idle.kept_lit_by.as_ref(),
            films: self.captures.films,
            remotes: self.remotes(),
            layout: self.seat.keys().modifiers().group,
            is_sent_elsewhere: self.is_sent_elsewhere(),
            is_locked: self.is_locked(),
            desks: &desks,
        };

        watcher.hears(&open, beside, &self.handle);

        self.watchers.push(watcher);
    }

    pub(super) fn tell_the_watchers(&mut self) {
        self.tell_the_listeners();
        self.see_the_one_that_is_typed_into();
        self.tell_the_pagers();

        if self.watchers.is_empty() {
            return;
        }

        let (open, desks) = (self.said_of_the_windows(), self.desks_told());
        let beside = Beside {
            kept_lit_by: self.idle.kept_lit_by.as_ref(),
            films: self.captures.films,
            remotes: self.remotes(),
            layout: self.seat.keys().modifiers().group,
            is_sent_elsewhere: self.is_sent_elsewhere(),
            is_locked: self.is_locked(),
            desks: &desks,
        };

        for watcher in &mut self.watchers {
            watcher.hears(&open, beside, &self.handle);
        }
    }

    pub(super) fn show_the_menu_of(&self, window: WindowId, within: Point) {
        let window = self.desktop.head_of(window);
        let Some(known) = self.desktop.window(window) else {
            return;
        };
        let at = self.area_of_window(known).origin;
        let at = Point {
            x: at.x.saturating_add(within.x),
            y: at.y.saturating_add(within.y),
        };
        let screen = self.screen_below(self.area_of_window(known));
        let Some((screen, at)) = screen.and_then(|screen| self.seen_from_its_panel(screen, at))
        else {
            return;
        };

        for watcher in &self.watchers {
            if let Some(known) = watcher.known.iter().find(|known| known.window == window) {
                known.raw.menu(screen.clone(), at.x, at.y);
                watcher.raw.done();
            }
        }
    }

    pub(super) fn show_the_menu_of_the_desktop(&self) {
        let Some(at) = self.pointer().map(|pointer| pointer.at) else {
            return;
        };
        let screen = self.screens.iter().find(|screen| screen.area.holds(at));
        let Some((screen, at)) = screen.and_then(|screen| self.seen_from_its_panel(screen, at))
        else {
            return;
        };

        for watcher in &self.watchers {
            watcher.raw.menu(screen.clone(), at.x, at.y);
            watcher.raw.done();
        }
    }

    fn seen_from_its_panel(&self, screen: &Screen, at: Point) -> Option<(String, Point)> {
        let (panel, name) = self.panel_for(&screen.shown.name)?;

        Some((
            name,
            Point {
                x: at.x.saturating_sub(panel.x),
                y: at.y.saturating_sub(panel.y),
            },
        ))
    }

    fn desks_told(&self) -> Vec<Desks> {
        self.screens_with_desks()
            .into_iter()
            .map(|screen| Desks {
                count: self.desktop.desks(),
                shown: self.desktop.shown_on(&screen),
                asking: self
                    .desks_asking(&screen)
                    .fold(0, |asking, desk| asking | 1_u32.unbounded_shl(desk)),
                screen,
            })
            .collect()
    }

    pub(super) fn wants_to_be_seen(&mut self, surface: &WlSurface) {
        let window = surface
            .data::<SurfaceId>()
            .and_then(|id| self.window_of(*id))
            .map(|window| self.desktop.head_of(window));

        if let Some(window) = window {
            self.asks_for_a_look(window);
        }
    }

    pub(super) fn asks_for_a_look(&mut self, window: WindowId) {
        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.asks_to_be_seen = true;
            self.tell_the_watchers();
        }
    }

    fn see_the_one_that_is_typed_into(&mut self) {
        let seen = self
            .desktop
            .focused()
            .map(|window| self.desktop.head_of(window.id));

        if let Some(toplevel) = seen.and_then(|window| self.toplevels.get_mut(&window)) {
            toplevel.asks_to_be_seen = false;
        }
    }

    pub(super) const fn is_in_the_hand(&self, window: WindowId) -> bool {
        match self.grabs() {
            Some(
                Grab::Moves { window: held, .. }
                | Grab::Resizes { window: held, .. }
                | Grab::Shares { window: held, .. }
                | Grab::Branches { window: held, .. },
            ) => held.0 == window.0,

            None => false,
        }
    }

    fn said_of_the_windows(&self) -> Vec<Open> {
        let focused = self
            .desktop
            .focused()
            .map(|window| self.desktop.head_of(window.id));
        let mut open: Vec<Open> = self
            .toplevels
            .iter()
            .filter(|(id, _)| self.desktop.head_of(**id) == **id)
            .filter(|(_, toplevel)| toplevel.ruled.in_the_taskbar != Some(false))
            .filter_map(|(id, toplevel)| {
                let window = self.desktop.window(*id)?;
                let area = self.area_of_window(window);
                let screen = self.screen_below(area);
                let lies = screen
                    .filter(|_| !self.is_in_the_hand(*id))
                    .map(|screen| in_thousandths(area, screen.area));
                let state = if window.is_minimized {
                    State::Minimized
                } else if focused == Some(*id) {
                    State::Active
                } else {
                    State::Behind
                };

                let stands = self.stands(*id);

                Some(Open {
                    window: *id,
                    lies,
                    said: Said {
                        process: toplevel
                            .of_x11()
                            .is_none()
                            .then(|| self.process_of(toplevel.surface))
                            .flatten()
                            .and_then(|process| process.try_into().ok()),
                        title: if stands == Stands::IsPaused {
                            words::paused(toplevel.title.as_str())
                        } else {
                            toplevel.title.clone()
                        },
                        app_id: toplevel.app_id.clone(),
                        icon_name: toplevel.icon.as_ref().and_then(|icon| icon.name.clone()),
                        icon: toplevel
                            .icon
                            .as_ref()
                            .and_then(|icon| icon.best_for(SENT_ICON)),
                        desk: (
                            window.desk.map_or(0, |desk| desk + 1),
                            self.desktop.is_here(*id),
                        ),
                        screen: screen.map_or_else(String::new, |screen| screen.shown.name.clone()),
                        state,
                        size: toplevel.rests_at,
                        is_maximized: window.placement == Placement::Maximized,
                        is_filling: window.placement == Placement::Fullscreen,
                        stays_on_top: window.stays_on_top,
                        is_kept_from_captures: self.is_kept_from_captures(toplevel.surface),
                        is_hung: stands == Stands::Hangs,
                        asks_to_be_seen: toplevel.asks_to_be_seen,
                    },
                })
            })
            .collect();

        open.sort_by_key(|open| open.window.0);
        open
    }
}

impl GlobalDispatch<VdeLookoutV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeLookoutV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeLookoutV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeLookoutV1,
        request: vde_lookout_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_lookout_v1::Request::GetWindows { id } => {
                let made = data.init(id, ());

                shell.let_watch(made);
            }

            vde_lookout_v1::Request::GetWindowsSeen { id } => {
                let made = data.init(id, ());

                shell.tell_what_is_seen(&made);
            }

            _ => {}
        }
    }
}

impl Dispatch<VdeWindowsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeWindowsV1,
        request: vde_windows_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let vde_windows_v1::Request::Show { desk, screen } = request
            && let Some(desk) = desk.checked_sub(1)
        {
            shell.go_to_the_desk(desk, &screen);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeWindowsV1, (): &()) {
        shell.watchers.retain(|watcher| watcher.raw != *raw);
    }
}

impl Dispatch<VdeWindowsSeenV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeWindowsSeenV1,
        _: vde_windows_seen_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<VdeWindowV1, WindowId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeWindowV1,
        request: vde_window_v1::Request,
        window: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_window_v1::Request::Activate => {
                shell.close_the_overlay();
                shell.bring(*window);
                shell.turns_away_from_what_waits();
            }

            vde_window_v1::Request::Press => shell.put_away_or_bring(*window),
            vde_window_v1::Request::Minimize => shell.minimize(*window),
            vde_window_v1::Request::Maximize => shell.turn(*window, Placement::Maximized),
            vde_window_v1::Request::Fill => shell.turn(*window, Placement::Fullscreen),
            vde_window_v1::Request::MoveTo { output } => shell.move_to(*window, output),

            vde_window_v1::Request::StayOnTop { stays_on_top } => {
                shell.stays_on_top(*window, stays_on_top > 0);
            }

            vde_window_v1::Request::Put { tile } => {
                if let Ok(tile) = tile.parse() {
                    shell.tile(*window, tile);
                }
            }

            vde_window_v1::Request::Close => shell.ask_to_close(*window),

            vde_window_v1::Request::Send { desk } => {
                shell.send_to_the_desk(*window, desk.checked_sub(1));
            }

            vde_window_v1::Request::End => shell.end(*window),

            vde_window_v1::Request::Button {
                output,
                x,
                y,
                width,
                height,
            } => shell.has_its_button_at(*window, output, Rect::new(x, y, width, height)),

            _ => {}
        }
    }
}

fn in_thousandths(area: Rect, screen: Rect) -> Rect {
    const WHOLE: i64 = 1000;

    let share = |length: i32, of: i32| {
        i32::try_from(i64::from(length) * WHOLE / i64::from(of.max(1))).unwrap_or(0)
    };

    Rect::new(
        share(
            area.origin.x.saturating_sub(screen.origin.x),
            screen.size.width,
        ),
        share(
            area.origin.y.saturating_sub(screen.origin.y),
            screen.size.height,
        ),
        share(area.size.width, screen.size.width),
        share(area.size.height, screen.size.height),
    )
}

fn say_where_it_lies(raw: &VdeWindowV1, lies: Option<Rect>) {
    if let Some(Rect { origin, size }) = lies
        && raw.version() >= LIES_SINCE
    {
        raw.lies(origin.x, origin.y, size.width, size.height);
    }
}

fn send_icon(raw: &VdeWindowV1, picture: &Picture) {
    match held(picture) {
        Ok(memory) => raw.icon(picture.size.width, picture.size.height, memory.as_fd()),

        Err(error) => tracing::warn!(
            error = &error as &dyn std::error::Error,
            "an icon could not be sent to the panel"
        ),
    }
}
