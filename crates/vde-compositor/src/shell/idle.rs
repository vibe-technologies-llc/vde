use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use vde_protocol::server::vde_awake_v1::{self, VdeAwakeV1};
use wayland_protocols::{
    ext::idle_notify::v1::server::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
    },
    wp::idle_inhibit::zv1::server::{
        zwp_idle_inhibit_manager_v1::{self, ZwpIdleInhibitManagerV1},
        zwp_idle_inhibitor_v1::{self, ZwpIdleInhibitorV1},
    },
};
use wayland_protocols_wlr::output_power_management::v1::server::{
    zwlr_output_power_manager_v1::{self, ZwlrOutputPowerManagerV1},
    zwlr_output_power_v1::{self, Mode, ZwlrOutputPowerV1},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::{Shell, surface::SurfaceId};

#[derive(Debug)]
struct Notice {
    raw: ExtIdleNotificationV1,
    after: Duration,
    since: Duration,
    heeds_what_is_shown: bool,
    is_idle: bool,
}

#[derive(Debug)]
struct PowerControl {
    raw: ZwlrOutputPowerV1,
    screen: String,
    told: Mode,
}

#[derive(Debug, Default)]
pub struct Idle {
    pub rests_after: Option<Duration>,
    pub rests_after_on_battery: Option<Duration>,
    on_battery: bool,
    power_changed_at: Option<Duration>,
    last_input: Option<Duration>,
    kept_awake: Option<Duration>,
    is_kept_awake: bool,
    is_resting: bool,
    notices: Vec<Notice>,
    inhibitors: HashMap<ZwpIdleInhibitorV1, SurfaceId>,
    awake: HashMap<VdeAwakeV1, String>,
    dark: HashSet<String>,
    darkened: Duration,
    power: Vec<PowerControl>,
    pub kept_lit_by: Option<String>,
}

impl Idle {
    fn since(&self, heeds_what_is_shown: bool) -> Duration {
        let kept_awake = self.kept_awake.filter(|_| heeds_what_is_shown);

        self.last_input.max(kept_awake).unwrap_or_default()
    }

    fn due(&self, notice: &Notice) -> Duration {
        self.since(notice.heeds_what_is_shown).max(notice.since) + notice.after
    }

    fn rests_from(&self, is_locked: bool) -> Option<Duration> {
        const ONCE_LOCKED: Duration = Duration::from_secs(60);
        const AFTER_POWER_CHANGE: Duration = Duration::from_secs(10);

        let after = if self.on_battery {
            self.rests_after_on_battery
        } else {
            self.rests_after
        }?;
        let from = self.since(true)
            + if is_locked {
                after.min(ONCE_LOCKED)
            } else {
                after
            };

        Some(match self.power_changed_at {
            Some(changed) => from.max(changed.saturating_add(AFTER_POWER_CHANGE)),
            None => from,
        })
    }
}

impl Shell {
    pub fn someone_is_here(&mut self, now: Duration) {
        self.idle.last_input = Some(now);
        self.idle.power_changed_at = None;
        self.idle.is_resting = false;

        for notice in &mut self.idle.notices {
            if std::mem::take(&mut notice.is_idle) {
                notice.raw.resumed();
            }
        }

        self.tell_the_power();
    }

    pub fn someone_touches_something(&mut self, now: Duration) {
        const UNTIL_THE_KEYS_ARE_LET_GO: Duration = Duration::from_secs(1);

        let lights = !self.idle.dark.is_empty()
            && now.saturating_sub(self.idle.darkened) >= UNTIL_THE_KEYS_ARE_LET_GO;

        if lights {
            self.idle.dark.clear();
        }

        self.someone_is_here(now);

        if lights {
            self.look_who_is_seen();
        }
    }

    pub const fn rests_after(&mut self, after: Option<Duration>) {
        self.idle.rests_after = after;
    }

    pub const fn rests_after_on_battery(&mut self, after: Option<Duration>) {
        self.idle.rests_after_on_battery = after;
    }

    pub fn on_battery(&mut self, is_on_battery: bool) {
        if self.idle.on_battery == is_on_battery {
            return;
        }

        let was_at_rest = self.is_at_rest();

        self.idle.on_battery = is_on_battery;

        if !was_at_rest {
            self.idle.power_changed_at = Some(self.now);
        }

        self.tell_the_power();
    }

    pub fn rest_the_screens(&mut self) {
        self.idle.is_resting = true;
        self.tell_the_power();
    }

    pub fn wake_the_screens(&mut self) {
        if self.idle.is_resting {
            self.someone_is_here(self.now);
        }
    }

    pub fn is_at_rest(&self) -> bool {
        self.idle.is_resting || self.is_idle_at_rest()
    }

    pub fn is_idle_at_rest(&self) -> bool {
        !self.idle.is_kept_awake
            && self
                .idle
                .rests_from(self.is_locked())
                .is_some_and(|from| from <= self.now)
    }

    pub fn is_screen_at_rest(&self, screen: &str) -> bool {
        self.is_at_rest() || self.idle.dark.contains(screen)
    }

    pub fn are_all_screens_at_rest(&self) -> bool {
        self.is_at_rest()
            || (!self.screens.is_empty()
                && self
                    .screens
                    .iter()
                    .all(|screen| self.idle.dark.contains(&screen.shown.name)))
    }

    pub(super) fn take_back_what_keeps_awake(&mut self) {
        let held = std::mem::take(&mut self.idle.inhibitors);

        self.idle.inhibitors = held
            .into_iter()
            .filter(|(raw, _)| self.still_lets::<ZwpIdleInhibitManagerV1>(raw))
            .collect();
    }

    pub(super) fn take_back_the_power(&mut self) {
        let power = std::mem::take(&mut self.idle.power);
        let (kept, refused): (Vec<PowerControl>, Vec<PowerControl>) = power
            .into_iter()
            .partition(|control| self.still_lets::<ZwlrOutputPowerManagerV1>(&control.raw));

        self.idle.power = kept;

        for control in refused {
            self.idle.dark.remove(&control.screen);
            control.raw.failed();
        }

        self.tell_the_power();
    }

    pub(super) fn power_without_gone_screens(&mut self) {
        self.idle
            .dark
            .retain(|name| self.screens.iter().any(|screen| screen.shown.name == *name));

        for gone in self.idle.power.extract_if(.., |control| {
            !self
                .screens
                .iter()
                .any(|screen| screen.shown.name == control.screen)
        }) {
            gone.raw.failed();
        }
    }

    fn power_mode_of(&self, screen: &str) -> Mode {
        if self.is_screen_at_rest(screen) {
            Mode::Off
        } else {
            Mode::On
        }
    }

    fn tell_the_power(&mut self) {
        let is_at_rest = self.is_at_rest();

        for control in &mut self.idle.power {
            let mode = if is_at_rest || self.idle.dark.contains(&control.screen) {
                Mode::Off
            } else {
                Mode::On
            };

            if control.told != mode {
                control.told = mode;
                control.raw.mode(mode);
            }
        }

        self.heed_the_gates_of_remotes();

        if std::mem::replace(&mut self.was_at_rest, is_at_rest) != is_at_rest {
            self.look_who_is_seen();
        }
    }

    pub(super) fn keep_awake(&mut self, held: VdeAwakeV1, program: String) {
        self.idle.awake.insert(held, program);
    }

    pub(super) fn grow_idle(&mut self) {
        let kept_lit_by = self.what_keeps_the_screens_lit();
        let is_kept_awake = kept_lit_by.is_some();

        self.idle.last_input.get_or_insert(self.now);
        self.idle.is_kept_awake = is_kept_awake;

        if is_kept_awake {
            self.idle.kept_awake = Some(self.now);
        }

        if kept_lit_by != self.idle.kept_lit_by {
            self.idle.kept_lit_by = kept_lit_by;
            self.tell_the_watchers();
        }

        let mut notices = std::mem::take(&mut self.idle.notices);

        for notice in &mut notices {
            let is_due =
                !(notice.heeds_what_is_shown && is_kept_awake) && self.idle.due(notice) <= self.now;

            if is_due && !notice.is_idle {
                notice.is_idle = true;
                notice.raw.idled();
            }
        }

        self.idle.notices = notices;
        self.tell_the_power();
    }

    fn what_keeps_the_screens_lit(&self) -> Option<String> {
        let seen = self
            .idle
            .inhibitors
            .values()
            .find(|surface| self.is_seen(**surface));

        if let Some(surface) = seen {
            let program = self
                .window_of(*surface)
                .and_then(|window| self.toplevels.get(&window))
                .map(|toplevel| toplevel.app_id.clone());

            return Some(program.unwrap_or_default());
        }

        let by_its_rule = self
            .toplevels
            .values()
            .filter(|toplevel| toplevel.ruled.keeps_awake == Some(true))
            .find(|toplevel| self.is_seen(toplevel.surface));

        if let Some(toplevel) = by_its_rule {
            return Some(toplevel.app_id.clone());
        }

        self.idle
            .awake
            .values()
            .min()
            .filter(|_| !self.is_locked())
            .cloned()
    }

    pub(super) fn grows_idle_at(&self) -> Option<Duration> {
        let Idle {
            is_kept_awake,
            notices,
            ..
        } = &self.idle;

        notices
            .iter()
            .filter(|notice| !notice.is_idle && !(notice.heeds_what_is_shown && *is_kept_awake))
            .map(|notice| self.idle.due(notice))
            .chain(
                self.idle
                    .rests_from(self.is_locked())
                    .filter(|from| !is_kept_awake && *from > self.now),
            )
            .min()
    }

    fn is_seen(&self, surface: SurfaceId) -> bool {
        !self.is_put_away(surface)
            && self
                .surfaces
                .get(&surface)
                .is_some_and(|surface| !surface.on.is_empty())
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ExtIdleNotifierV1,
        request: ext_idle_notifier_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let (id, timeout, heeds_what_is_shown) = match request {
            ext_idle_notifier_v1::Request::GetIdleNotification { id, timeout, .. } => {
                (id, timeout, true)
            }

            ext_idle_notifier_v1::Request::GetInputIdleNotification { id, timeout, .. } => {
                (id, timeout, false)
            }

            _ => return,
        };

        let notice = Notice {
            raw: data.init(id, ()),
            after: Duration::from_millis(timeout.into()),
            since: shell.now,
            heeds_what_is_shown,
            is_idle: false,
        };

        shell.idle.notices.push(notice);
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtIdleNotificationV1,
        _: ext_idle_notification_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtIdleNotificationV1, (): &()) {
        shell.idle.notices.retain(|notice| notice.raw != *raw);
    }
}

impl Dispatch<ZwpIdleInhibitManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwpIdleInhibitManagerV1,
        request: zwp_idle_inhibit_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_idle_inhibit_manager_v1::Request::CreateInhibitor { id, surface } = request {
            let inhibitor = data.init(id, ());

            if let Some(&surface) = surface
                .data::<SurfaceId>()
                .filter(|_| shell.lets::<ZwpIdleInhibitManagerV1>(client))
            {
                shell.idle.inhibitors.insert(inhibitor, surface);
            }
        }
    }
}

impl Dispatch<ZwpIdleInhibitorV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpIdleInhibitorV1,
        _: zwp_idle_inhibitor_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpIdleInhibitorV1, (): &()) {
        shell.idle.inhibitors.remove(raw);
    }
}

impl Dispatch<VdeAwakeV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeAwakeV1,
        _: vde_awake_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeAwakeV1, (): &()) {
        shell.idle.awake.remove(raw);
    }
}

impl Dispatch<ZwlrOutputPowerManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwlrOutputPowerManagerV1,
        request: zwlr_output_power_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zwlr_output_power_manager_v1::Request::GetOutputPower { id, output } = request else {
            return;
        };
        let raw = data.init(id, ());
        let wanted = output.data::<String>().cloned();

        shell.gives_or_asks::<ZwlrOutputPowerManagerV1>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            let screen = wanted.filter(|_| may).filter(|name| {
                shell
                    .screens
                    .iter()
                    .any(|screen| screen.shown.name == *name)
            });

            match screen {
                Some(screen) => {
                    let told = shell.power_mode_of(&screen);

                    raw.mode(told);
                    shell.idle.power.push(PowerControl { raw, screen, told });
                }

                None => raw.failed(),
            }
        });
    }
}

impl Dispatch<ZwlrOutputPowerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwlrOutputPowerV1,
        request: zwlr_output_power_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let zwlr_output_power_v1::Request::SetMode { mode } = request else {
            return;
        };
        let Ok(mode) = mode.into_result() else {
            raw.post_error(
                zwlr_output_power_v1::Error::InvalidMode,
                "the power mode is not known",
            );
            return;
        };
        let Some(screen) = shell
            .idle
            .power
            .iter()
            .find(|control| control.raw == *raw)
            .map(|control| control.screen.clone())
        else {
            return;
        };

        match mode {
            Mode::Off => {
                shell.idle.dark.insert(screen);
                shell.idle.darkened = shell.now;
            }

            Mode::On => {
                shell.idle.dark.remove(&screen);

                if shell.is_at_rest() {
                    shell.someone_is_here(shell.now);
                }
            }

            _ => return,
        }

        shell.tell_the_power();
        shell.look_who_is_seen();
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrOutputPowerV1, (): &()) {
        shell.idle.power.retain(|control| control.raw != *raw);
    }
}
