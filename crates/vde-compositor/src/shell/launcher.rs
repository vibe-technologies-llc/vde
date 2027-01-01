use std::{sync::Arc, time::Duration};

use vde_core::{Key, Point, Rect};
use vde_input::Input;
use vde_protocol::server::{
    vde_launcher_v1::VdeLauncherV1,
    vde_shell_v1::{Pasting, Way},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::{Shell, surface::SurfaceId, window::Toplevel};

const SUPERS: [u16; 2] = [125, 126];
const IS_LOST_AFTER: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct Launcher {
    raw: VdeLauncherV1,
    way: Way,
}

#[derive(Clone, Debug)]
struct Paste {
    inserted: Option<Arc<str>>,
    pasting: Pasting,
    since: Duration,
    awaited: Option<(SurfaceId, u32)>,
}

#[derive(Debug)]
pub struct Launchers {
    pub prefers: Way,
    all: Vec<Launcher>,
    is_on_its_way: bool,
    asked_for: Way,
    asked_at: Duration,
    came: Option<(Way, SurfaceId)>,
    typed_ahead: Vec<(Input, Duration)>,
    pastes: Option<Paste>,
    walks: bool,
}

impl Default for Launchers {
    fn default() -> Self {
        Self {
            prefers: Way::Search,
            all: Vec::new(),
            is_on_its_way: false,
            asked_for: Way::Search,
            asked_at: Duration::ZERO,
            came: None,
            typed_ahead: Vec::new(),
            pastes: None,
            walks: false,
        }
    }
}

impl Launchers {
    fn answers(&self, wanted: Way) -> Way {
        let has = |way| self.all.iter().any(|launcher| launcher.way == way);

        match wanted {
            Way::Search if !has(Way::Search) && has(Way::Menu) => Way::Menu,
            Way::Menu if !has(Way::Menu) && has(Way::Search) => Way::Search,
            _ => wanted,
        }
    }
}

impl Shell {
    pub fn choose_programs_by(&mut self, way: Way) {
        self.launchers.prefers = way;
    }

    pub fn open_the_launcher(&mut self) {
        self.open_a_launcher(self.launchers.prefers);
    }

    pub fn search(&mut self) {
        self.open_a_launcher(Way::Search);
    }

    pub fn show_what_was_copied(&mut self) {
        let is_super_held = self.is_super_held();

        self.open_a_launcher(Way::Copied);
        self.launchers.walks = is_super_held && self.launchers.is_on_its_way;
    }

    pub fn pick_an_emoji(&mut self) {
        self.open_a_launcher(Way::Emoji);
    }

    pub fn walks_what_was_copied(&self) -> bool {
        let is_there = self.launchers.is_on_its_way || self.a_launcher_is_open();

        self.launchers.walks && is_there
    }

    fn a_launcher_is_open(&self) -> bool {
        self.overlay().is_some() && self.prompt_that_has_the_keys().is_none()
    }

    fn is_super_held(&self) -> bool {
        SUPERS.iter().any(|code| self.holds_the_key(*code))
    }

    pub(super) fn lets_go_of_the_walk(&mut self, code: u16) {
        if SUPERS.contains(&code) {
            self.launchers.walks = false;
        }
    }

    pub(super) fn open_a_launcher(&mut self, way: Way) {
        self.leave_the_overview();
        self.launchers.walks = false;

        let way = self.launchers.answers(way);

        if self.launchers.is_on_its_way
            && self.now.saturating_sub(self.launchers.asked_at) > IS_LOST_AFTER
        {
            self.forget_what_was_typed_ahead();
        }

        if self.leaves_it_to_the_panel(way) {
            return;
        }

        let is_the_same = self.launchers.is_on_its_way && self.launchers.asked_for == way
            || self
                .launchers
                .came
                .is_some_and(|(came, by)| came == way && self.what_is_open_of_parts() == Some(by));

        if (self.close_the_overlay() || self.close_the_menus_of_parts()) && is_the_same {
            return;
        }

        let screen = self
            .screen_in_use()
            .map_or_else(String::new, |screen| screen.shown.name.clone());
        let typed_in = self.desktop.focused();
        let over = typed_in
            .and_then(|window| self.toplevels.get(&window.id))
            .map_or_else(String::new, |toplevel| toplevel.app_id.clone());
        let free = self.free_in_use();
        let pointed = self.pointer().map_or_else(Point::default, |pointer| Point {
            x: (pointer.at.x - free.origin.x).clamp(0, free.size.width.max(0)),
            y: (pointer.at.y - free.origin.y).clamp(0, free.size.height.max(0)),
        });
        let caret = self.where_the_caret_is();

        let window = typed_in
            .map(|window| self.area_of_window(window))
            .filter(|window| window.shared_with(&free).is_some());

        let Launchers {
            all,
            is_on_its_way,
            asked_for,
            asked_at,
            ..
        } = &mut self.launchers;

        let is_asked_already = *is_on_its_way && *asked_for == way;
        let asked = all.iter().find(|launcher| launcher.way == way);

        if let Some(launcher) = asked.filter(|_| !is_asked_already) {
            launcher.raw.over(over);
            launcher.raw.pointed(pointed.x, pointed.y);

            if let Some(Rect { origin, size }) = caret {
                launcher.raw.caret(
                    origin.x - free.origin.x,
                    origin.y - free.origin.y,
                    size.width,
                    size.height,
                );
            }

            if let Some(Rect { origin, size }) = window {
                launcher.raw.window(
                    origin.x - free.origin.x,
                    origin.y - free.origin.y,
                    size.width,
                    size.height,
                );
            }

            launcher.raw.asked(screen);
            *is_on_its_way = true;
            *asked_for = way;
            *asked_at = self.now;
        }
    }

    fn leaves_it_to_the_panel(&mut self, way: Way) -> bool {
        if way != Way::Menu || self.a_launcher_is_open() {
            return false;
        }

        let of_the_panel = self.launchers.all.iter().find(|known| known.way == way);
        let Some(panel) = of_the_panel.map(|launcher| launcher.raw.clone()) else {
            return false;
        };

        let on = self
            .what_is_open_of_parts()
            .filter(|open| self.is_of_the_same_process(*open, &panel))
            .and_then(|open| self.screen_named_by(open));
        let is_still_coming = self.launchers.is_on_its_way && self.launchers.asked_for == way;

        let Some(screen) = on.or_else(|| {
            is_still_coming
                .then(|| self.screen_in_use().map(|screen| screen.shown.name.clone()))
                .flatten()
        }) else {
            return false;
        };

        self.forget_what_was_typed_ahead();
        panel.asked(screen);
        true
    }

    fn screen_named_by(&self, open: SurfaceId) -> Option<String> {
        let root = self.root_of(open);

        self.parts
            .iter()
            .find(|part| part.surface == root)
            .map(|part| part.screen.clone())
    }

    fn is_of_the_same_process(&self, surface: SurfaceId, other: &impl Resource) -> bool {
        let process =
            |client: Option<Client>| Some(client?.get_credentials(&self.handle).ok()?.pid);
        let of_the_surface = self
            .surfaces
            .get(&surface)
            .and_then(|surface| process(surface.raw.client()));

        of_the_surface.is_some() && of_the_surface == process(other.client())
    }

    pub(super) fn pastes_once_it_is_typed_into(&mut self, pasting: Pasting) {
        self.is_to_be_pasted(None, pasting);
    }

    pub(super) fn inserts_once_it_is_typed_into(&mut self, text: Arc<str>, pasting: Pasting) {
        if !text.is_empty() {
            self.is_to_be_pasted(Some(text), pasting);
        }
    }

    fn is_to_be_pasted(&mut self, inserted: Option<Arc<str>>, pasting: Pasting) {
        self.launchers.pastes = Some(Paste {
            inserted,
            pasting,
            since: self.now,
            awaited: None,
        });
        self.paste_where_it_is_typed();
    }

    pub(super) fn paste_where_it_is_typed(&mut self) {
        let Some(window) = self.window_to_paste_into() else {
            return;
        };

        let Some(paste) = &self.launchers.pastes else {
            return;
        };

        if let Some(text) = paste.inserted.clone()
            && self.is_a_window_of_x11(window)
        {
            self.lend_as_if_copied(text);
        }

        if self.prompt_that_has_the_keys() == Some(window) {
            if let Some(paste) = self.launchers.pastes.take() {
                self.pastes_now(paste.inserted, paste.pasting);
            }

            return;
        }

        let awaited = self.asks_for_a_sign_of_life(window);

        if let Some(paste) = &mut self.launchers.pastes {
            paste.awaited = awaited.map(|serial| (window, serial));
        }
    }

    fn is_a_window_of_x11(&self, surface: SurfaceId) -> bool {
        self.window_of(surface)
            .and_then(|window| self.toplevels.get(&window))
            .is_some_and(Toplevel::is_of_x11)
    }

    fn window_to_paste_into(&self) -> Option<SurfaceId> {
        self.typed_into().filter(|surface| {
            let is_a_window = self.window_of(*surface).is_some() && self.overlay().is_none();

            !self.is_locked() && (is_a_window || self.prompt_that_has_the_keys() == Some(*surface))
        })
    }

    pub(super) fn paste_once_it_is_awake(&mut self, serial: u32) {
        const PATIENCE: Duration = Duration::from_secs(1);

        let window = self.window_to_paste_into();
        let Some(Paste {
            inserted,
            pasting,
            since,
            awaited,
        }) = self
            .launchers
            .pastes
            .take_if(|paste| paste.awaited.is_some_and(|(_, awaited)| awaited == serial))
        else {
            return;
        };
        let is_there = window.is_some() && window == awaited.map(|(window, _)| window);

        if !is_there || self.now.saturating_sub(since) > PATIENCE {
            return;
        }

        self.pastes_now(inserted, pasting);
    }

    fn pastes_now(&mut self, inserted: Option<Arc<str>>, pasting: Pasting) {
        const CONTROL: u16 = 29;
        const SHIFT: u16 = 42;

        if let Some(text) = inserted {
            if self.writes(&text) {
                return;
            }

            self.lend_as_if_copied(text);
        }

        let Some(letter) = self.code_of(Key::Letter('v')) else {
            return;
        };
        let held: &[u16] = match pasting {
            Pasting::AsInATerminal => &[CONTROL, SHIFT],
            _ => &[CONTROL],
        };

        self.strike(held, letter);
    }

    pub(super) fn let_launch(&mut self, raw: VdeLauncherV1, way: Way) {
        self.forget_what_was_typed_ahead();
        self.launchers.all.retain(|launcher| launcher.way != way);
        self.launchers.all.push(Launcher { raw, way });
    }

    pub(super) fn is_typed_ahead(&mut self, input: Input, at: Duration) -> bool {
        const PATIENCE: Duration = Duration::from_secs(3);

        let launcher = &mut self.launchers;

        if !launcher.is_on_its_way || !matches!(input, Input::Key { .. }) {
            return false;
        }

        let is_lost = launcher
            .typed_ahead
            .first()
            .is_some_and(|(_, first)| at.saturating_sub(*first) > PATIENCE);

        if is_lost {
            self.forget_what_was_typed_ahead();
            return false;
        }

        launcher.typed_ahead.push((input, at));
        true
    }

    fn is_too_late(&self, surface: SurfaceId) -> bool {
        let Launchers {
            all,
            is_on_its_way,
            asked_for,
            ..
        } = &self.launchers;
        let by = |launcher: &Launcher| self.is_of_the_same_process(surface, &launcher.raw);

        *is_on_its_way
            && all
                .iter()
                .find(|launcher| launcher.way == *asked_for)
                .is_some_and(|asked| !by(asked))
            && all.iter().any(by)
    }

    pub(super) fn has_come(&mut self, surface: SurfaceId) {
        if self.is_too_late(surface) {
            self.close_the_part(surface);
            return;
        }

        if self.launchers.is_on_its_way {
            self.launchers.came = Some((self.launchers.asked_for, surface));
        }

        self.type_what_was_typed_ahead();
    }

    fn type_what_was_typed_ahead(&mut self) {
        for (input, at) in self.taken_from_the_launcher() {
            self.hear(input, at);
        }
    }

    pub(super) fn forget_what_was_typed_ahead(&mut self) {
        for (input, at) in self.taken_from_the_launcher() {
            if let Input::Key {
                code,
                is_pressed: false,
            } = input
                && self.holds_the_key(code)
            {
                self.hear(input, at);
            }
        }
    }

    fn taken_from_the_launcher(&mut self) -> Vec<(Input, Duration)> {
        self.launchers.is_on_its_way = false;
        std::mem::take(&mut self.launchers.typed_ahead)
    }
}

impl Dispatch<VdeLauncherV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeLauncherV1,
        _: <VdeLauncherV1 as Resource>::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeLauncherV1, (): &()) {
        let launchers = &mut shell.launchers.all;
        let before = launchers.len();

        launchers.retain(|launcher| launcher.raw != *raw);

        if launchers.len() != before {
            shell.forget_what_was_typed_ahead();
        }
    }
}
