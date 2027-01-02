use vde_wm::WindowId;
use vde_words::common;
use wayland_protocols::ext::workspace::v1::server::{
    ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1, GroupCapabilities},
    ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1, State, WorkspaceCapabilities},
    ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_output::WlOutput,
};

use super::{
    Shell,
    offering::{Audience, Withdrawn},
    seat::Grab,
};

pub(super) const EVERYWHERE: &str = "";

#[derive(Debug)]
struct Told {
    raw: ExtWorkspaceHandleV1,
    state: State,
    name: String,
}

#[derive(Debug)]
pub struct Pager {
    raw: ExtWorkspaceManagerV1,
    groups: Vec<Group>,
    wanted: Option<(String, u32)>,
}

#[derive(Debug)]
struct Group {
    screen: String,
    raw: ExtWorkspaceGroupHandleV1,
    outputs: Vec<WlOutput>,
    told: Vec<Told>,
}

#[derive(Debug)]
struct Desks {
    screen: String,
    states: Vec<State>,
    names: Vec<String>,
}

impl Pager {
    fn hears(
        &mut self,
        desks: &[Desks],
        outputs_of: impl Fn(&str) -> Vec<WlOutput>,
        handle: &DisplayHandle,
    ) {
        let is_known = |group: &mut Group| desks.iter().any(|desks| desks.screen == group.screen);
        let mut is_news = false;

        for mut gone in self.groups.extract_if(.., |group| !is_known(group)) {
            gone.hears(&self.raw, (&[], &[]), Vec::new(), handle);
            gone.raw.removed();
            is_news = true;
        }

        for Desks {
            screen,
            states,
            names,
        } in desks
        {
            let known = self.groups.iter().position(|group| group.screen == *screen);
            let Some(at) = known.or_else(|| self.grouped(screen, handle)) else {
                continue;
            };

            is_news |= known.is_none();
            is_news |=
                self.groups[at].hears(&self.raw, (states, names), outputs_of(screen), handle);
        }

        if is_news {
            self.raw.done();
        }
    }

    fn grouped(&mut self, screen: &str, handle: &DisplayHandle) -> Option<usize> {
        let raw = self
            .raw
            .client()?
            .create_resource::<ExtWorkspaceGroupHandleV1, _, Shell>(handle, self.raw.version(), ())
            .ok()?;

        self.raw.workspace_group(&raw);
        raw.capabilities(GroupCapabilities::empty());
        self.groups.push(Group {
            screen: screen.to_owned(),
            raw,
            outputs: Vec::new(),
            told: Vec::new(),
        });

        Some(self.groups.len() - 1)
    }
}

impl Group {
    fn hears(
        &mut self,
        manager: &ExtWorkspaceManagerV1,
        (states, names): (&[State], &[String]),
        outputs: Vec<WlOutput>,
        handle: &DisplayHandle,
    ) -> bool {
        let mut is_news = false;

        for gone in self.told.drain(states.len().min(self.told.len())..) {
            self.raw.workspace_leave(&gone.raw);
            gone.raw.removed();
            is_news = true;
        }

        for (told, (state, name)) in self.told.iter_mut().zip(states.iter().zip(names)) {
            if told.state != *state {
                told.raw.state(*state);
                told.state = *state;
                is_news = true;
            }

            if told.name != *name {
                told.raw.name(name.clone());
                told.name.clone_from(name);
                is_news = true;
            }
        }

        let untold = (0..).zip(states.iter().zip(names)).skip(self.told.len());

        for (desk, (state, name)) in untold {
            if let Some(raw) = self.announced(manager, desk, name, *state, handle) {
                self.told.push(Told {
                    raw,
                    state: *state,
                    name: name.clone(),
                });
                is_news = true;
            }
        }

        for gone in self.outputs.iter().filter(|known| !outputs.contains(known)) {
            if gone.is_alive() {
                self.raw.output_leave(gone);
                is_news = true;
            }
        }

        for come in outputs.iter().filter(|come| !self.outputs.contains(come)) {
            self.raw.output_enter(come);
            is_news = true;
        }

        self.outputs = outputs;
        is_news
    }

    fn announced(
        &self,
        manager: &ExtWorkspaceManagerV1,
        desk: u32,
        name: &str,
        state: State,
        handle: &DisplayHandle,
    ) -> Option<ExtWorkspaceHandleV1> {
        let raw = manager
            .client()?
            .create_resource::<ExtWorkspaceHandleV1, _, Shell>(handle, manager.version(), desk)
            .ok()?;

        manager.workspace(&raw);
        raw.name(name.to_owned());
        raw.coordinates(desk.to_ne_bytes().to_vec());
        raw.capabilities(WorkspaceCapabilities::Activate);
        raw.state(state);
        self.raw.workspace_enter(&raw);
        Some(raw)
    }
}

impl Shell {
    pub fn speaks_anew(&mut self) {
        self.tell_windows();
    }

    pub fn names_the_desks(&mut self, names: &[String]) {
        if self.names_of_desks != names {
            self.names_of_desks = names.to_vec();
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub fn name_of_the_desk(&self, desk: u32) -> String {
        self.names_of_desks
            .get(desk as usize)
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map_or_else(|| common::desktop_numbered(desk + 1), str::to_owned)
    }

    pub(super) fn add_a_desk(&mut self) -> Option<u32> {
        let another = self.desktop.desks();

        if another >= vde_config::Desks::MOST {
            return None;
        }

        self.has_desks(another + 1, self.desktop.are_apart());
        self.wished_desks = Some(another + 1);
        self.look_who_is_seen();
        Some(another)
    }

    pub const fn take_the_wished_desks(&mut self) -> Option<u32> {
        self.wished_desks.take()
    }

    pub fn has_desks(&mut self, count: u32, are_apart: bool) {
        if self.desktop.desks() != count || self.desktop.are_apart() != are_apart {
            self.desktop.has_desks(count);
            self.desktop.stand_apart(are_apart);
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub(super) fn name_of_the_screen_in_use(&self) -> String {
        self.screen_in_use()
            .map_or_else(String::new, |screen| screen.shown.name.clone())
    }

    pub fn go_to_the_desk(&mut self, desk: u32, screen: &str) {
        self.stop_switching(false);
        self.close_the_overlay();

        if let Some(Grab::Moves { window, .. }) = self.grabs() {
            self.desktop.send(window, Some(desk));
        }

        if self.desktop.go_to(desk, screen) {
            self.dismiss_menus();
            self.is_stale = true;
            self.tell_windows();
            self.look_below_the_pointer(0);
        }
    }

    pub fn go_straight_to(&mut self, place: usize, takes_the_window: bool) {
        let Some(desk) = u32::try_from(place)
            .ok()
            .filter(|desk| *desk < self.desktop.desks())
        else {
            return;
        };

        let (window, screen) = self.what_goes(takes_the_window);

        self.go_with(window, desk, &screen);
    }

    pub fn step_the_desk(&mut self, is_backwards: bool, takes_the_window: bool) {
        let (window, screen) = self.what_goes(takes_the_window);

        if let Some(desk) = self.desktop.desk_beside(is_backwards, &screen) {
            self.go_with(window, desk, &screen);
        }
    }

    fn what_goes(&self, takes_the_window: bool) -> (Option<WindowId>, String) {
        let window = self.desktop.focused().filter(|_| takes_the_window);
        let below = window
            .and_then(|window| self.desktop.window(self.desktop.head_of(window.id)))
            .and_then(|head| self.screen_below(head.floating))
            .map(|screen| screen.shown.name.clone());

        (
            window.map(|window| window.id),
            below.unwrap_or_else(|| self.name_of_the_screen_in_use()),
        )
    }

    fn go_with(&mut self, window: Option<WindowId>, desk: u32, screen: &str) {
        let Some(window) = window.map(|window| self.desktop.head_of(window)) else {
            self.go_to_the_desk(desk, screen);
            return;
        };

        if !self.follows_the_window {
            self.send_to_the_desk(window, Some(desk));
            return;
        }

        let was_arranged = self.may_be_arranged(window);

        self.desktop.send(window, Some(desk));
        self.go_to_the_desk(desk, screen);
        self.settles_where_it_came(window, was_arranged);
    }

    pub const fn goes_along_with_a_window(&mut self, follows: bool) {
        self.follows_the_window = follows;
    }

    pub(super) fn drop_on_the_desk(&mut self, window: WindowId, desk: u32, screen: &str) {
        let head = self.desktop.head_of(window);
        let lies_there = self
            .desktop
            .window(head)
            .and_then(|head| self.screen_below(head.floating))
            .is_some_and(|below| below.shown.name == screen);

        if !lies_there && let Some(known) = self.desktop.window(head) {
            self.put_there(head, Some(screen.to_owned()), known.placement);
        }

        self.send_to_the_desk(head, Some(desk));
    }

    pub(super) fn send_to_the_desk(&mut self, window: WindowId, desk: Option<u32>) {
        let head = self.desktop.head_of(window);
        let was_arranged = self.may_be_arranged(head);

        self.desktop.send(window, desk);
        self.is_stale = true;
        self.tell_windows();
        self.floats_if_it_must(window);
        self.settles_where_it_came(head, was_arranged);
        self.look_below_the_pointer(0);
    }

    pub(super) fn take_back_the_desktops(&mut self) {
        let pagers = std::mem::take(&mut self.pagers);
        let (kept, refused): (Vec<Pager>, Vec<Pager>) = pagers
            .into_iter()
            .partition(|pager| self.still_lets::<ExtWorkspaceManagerV1>(&pager.raw));

        self.pagers = kept;

        for mut pager in refused {
            pager.hears(&[], |_| Vec::new(), &self.handle);
            self.offering
                .withdraw(self.now, Withdrawn::Pager(pager.raw));
        }
    }

    pub(super) fn desks_asking(&self, screen: &str) -> impl Iterator<Item = u32> {
        self.toplevels
            .iter()
            .filter(|(_, toplevel)| toplevel.asks_to_be_seen)
            .filter_map(|(window, _)| self.desktop.window(self.desktop.head_of(*window)))
            .filter(move |window| {
                screen == EVERYWHERE
                    || self
                        .screen_below(window.floating)
                        .is_some_and(|below| below.shown.name == screen)
            })
            .filter_map(|window| window.desk)
    }

    pub(super) fn screens_with_desks(&self) -> Vec<String> {
        if self.desktop.are_apart() && !self.screens.is_empty() {
            self.screens
                .iter()
                .map(|screen| screen.shown.name.clone())
                .collect()
        } else {
            vec![EVERYWHERE.to_owned()]
        }
    }

    pub(super) fn tell_the_pagers(&mut self) {
        if self.pagers.is_empty() || self.is_locked() {
            return;
        }

        let names: Vec<String> = (0..self.desktop.desks())
            .map(|desk| self.name_of_the_desk(desk))
            .collect();
        let desks: Vec<Desks> = self
            .screens_with_desks()
            .into_iter()
            .map(|screen| {
                let asking: Vec<u32> = self.desks_asking(&screen).collect();
                let shown = self.desktop.shown_on(&screen);

                let states = (0..self.desktop.desks())
                    .map(|desk| {
                        let mut state = State::empty();

                        state.set(State::Active, desk == shown);
                        state.set(State::Urgent, asking.contains(&desk));
                        state
                    })
                    .collect();

                Desks {
                    screen,
                    states,
                    names: names.clone(),
                }
            })
            .collect();

        for pager in &mut self.pagers {
            let program = pager.raw.id();
            let outputs_of = |name: &str| {
                self.screens
                    .iter()
                    .filter(|screen| name == EVERYWHERE || screen.shown.name == name)
                    .flat_map(|screen| &screen.bound)
                    .filter(|output| output.id().same_client_as(&program))
                    .cloned()
                    .collect()
            };

            pager.hears(&desks, outputs_of, &self.handle);
        }
    }
}

impl GlobalDispatch<ExtWorkspaceManagerV1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<ExtWorkspaceManagerV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let raw = data.init(new, ());

        shell.gives_or_asks::<ExtWorkspaceManagerV1>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            if !may {
                raw.done();
                shell.offering.withdraw(shell.now, Withdrawn::Pager(raw));
                return;
            }

            shell.pagers.push(Pager {
                raw,
                groups: Vec::new(),
                wanted: None,
            });
            shell.tell_the_pagers();
        });
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<ExtWorkspaceManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtWorkspaceManagerV1,
        request: ext_workspace_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_workspace_manager_v1::Request::Commit => {
                let wanted = shell
                    .pagers
                    .iter_mut()
                    .find(|pager| pager.raw == *raw)
                    .and_then(|pager| pager.wanted.take());

                if let Some((screen, desk)) = wanted.filter(|_| !shell.is_locked()) {
                    shell.go_to_the_desk(desk, &screen);
                }
            }

            ext_workspace_manager_v1::Request::Stop => {
                shell.pagers.retain(|pager| pager.raw != *raw);
                shell.offering.keeps_back(raw);
                raw.finished();
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtWorkspaceManagerV1, (): &()) {
        shell.pagers.retain(|pager| pager.raw != *raw);
        shell.offering.keeps_back(raw);
    }
}

impl Dispatch<ExtWorkspaceGroupHandleV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtWorkspaceGroupHandleV1,
        _: ext_workspace_group_handle_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ExtWorkspaceHandleV1, u32> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ExtWorkspaceHandleV1,
        request: ext_workspace_handle_v1::Request,
        desk: &u32,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ext_workspace_handle_v1::Request::Activate = request {
            for pager in &mut shell.pagers {
                let group = pager
                    .groups
                    .iter()
                    .find(|group| group.told.iter().any(|told| told.raw == *raw));

                if let Some(group) = group {
                    pager.wanted = Some((group.screen.clone(), *desk));
                }
            }
        }
    }
}
