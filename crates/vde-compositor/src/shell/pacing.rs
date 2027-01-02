use std::time::Duration;

use vde_config::Allowed;
use wayland_protocols::wp::{
    alpha_modifier::v1::server::{
        wp_alpha_modifier_surface_v1::{self, WpAlphaModifierSurfaceV1},
        wp_alpha_modifier_v1::{self, WpAlphaModifierV1},
    },
    commit_timing::v1::server::{
        wp_commit_timer_v1::{self, WpCommitTimerV1},
        wp_commit_timing_manager_v1::{self, WpCommitTimingManagerV1},
    },
    content_type::v1::server::{
        wp_content_type_manager_v1::{self, WpContentTypeManagerV1},
        wp_content_type_v1::{self, Type, WpContentTypeV1},
    },
    fifo::v1::server::{
        wp_fifo_manager_v1::{self, WpFifoManagerV1},
        wp_fifo_v1::{self, WpFifoV1},
    },
    tearing_control::v1::server::{
        wp_tearing_control_manager_v1::{self, WpTearingControlManagerV1},
        wp_tearing_control_v1::{self, PresentationHint, WpTearingControlV1},
    },
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::{
    Shell,
    beating::Giver,
    screens::Screen,
    surface::{Change, Surface, SurfaceId},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beat {
    pub shown: Duration,
    pub period: Duration,
    pub varies: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Haste {
    #[default]
    AtTheBeat,
    AtOnce,
}

#[derive(Debug, Default)]
pub struct Paced {
    fifo: Option<WpFifoV1>,
    timer: Option<WpCommitTimerV1>,
    content: Option<WpContentTypeV1>,
    clearness: Option<WpAlphaModifierSurfaceV1>,
    haste: Option<WpTearingControlV1>,
}

impl Shell {
    pub fn time_is(&mut self, now: Duration) {
        self.now = now;
        self.forget_the_screens_long_gone();
        self.forget_what_was_withdrawn();
        self.grow_idle();
        self.look_once_covered_long_enough();
        self.pace_what_is_out_of_sight();
        self.forget_who_left();
        self.forget_what_the_gone_wanted();
        self.count_the_films();
        self.keep_the_controls();
        self.give_up_on_the_silent();
        self.keep_the_windows();
        self.keep_the_sessions_when_due();
        self.move_the_overview();
        self.indicate_where_it_lands_when_due();
        self.keep_moving();
        self.look_below_the_pointer_when_due();
        self.stride_again_when_due();
        self.linger_no_longer_when_due();
        self.clear_press_notice_when_due();
        self.ask_the_x_server_no_longer_when_due();
        self.follow_the_pointer_once_it_rested();
        self.wait_no_longer_for_owed_pictures();
        self.enlarge_the_pointer();
        self.clicks_once_it_rested();
        self.do_what_the_corner_does();
        self.stop_waiting_for_those_that_filled();
        self.bring_what_is_held_over();
        self.let_go_of_what_stays_too_long();
        self.take_back_what_was_lent_when_due();
        self.play_macros_due();
    }

    pub fn beats_on(&mut self, screen: &str, beat: Beat) {
        if let Some(known) = self
            .screens
            .iter_mut()
            .find(|known| known.shown.name == screen)
        {
            known.beat = Some(beat);
        }
    }

    pub fn draws_what_is_seen_at(&mut self, seen: Option<Duration>) {
        self.seen_at = seen;
    }

    pub(super) fn seen_at(&self) -> Duration {
        self.seen_at.unwrap_or(self.now)
    }

    pub(super) fn begins_on(&self, screen: &Screen) -> Duration {
        screen
            .beat
            .map_or(self.now, |beat| beat.shown.saturating_sub(beat.period))
    }

    pub(super) fn begins_now(&self) -> Duration {
        self.screen_in_use()
            .map_or(self.now, |screen| self.begins_on(screen))
    }

    pub fn haste_of(&self, id: SurfaceId) -> Haste {
        self.surfaces
            .get(&id)
            .map(
                |surface| match self.ruled_of(id).and_then(|ruled| ruled.tearing) {
                    Some(Allowed::Always) => Haste::AtOnce,
                    Some(Allowed::Never) => Haste::AtTheBeat,
                    None => surface.haste,
                },
            )
            .unwrap_or_default()
    }

    pub fn has_to_look_at(&self) -> Option<Duration> {
        self.surfaces
            .iter()
            .filter_map(|(id, surface)| {
                let first = surface.queued.front()?;

                self.held_until(*id, surface, &first.change)
            })
            .chain(self.grows_idle_at())
            .chain(self.pulses.gives_up_at())
            .chain(self.keeps_the_windows_next())
            .chain(self.keeps_the_sessions_next())
            .chain(self.offering.forgets_next())
            .chain(self.captures.older_films_end_at())
            .chain(self.looks_again_who_is_seen_at())
            .chain(self.paces_what_is_out_of_sight_next())
            .chain(self.looks_below_the_pointer_again_at())
            .chain(self.strides_again_at())
            .chain(self.lingers_until())
            .chain(self.press_notice_ends_at())
            .chain(self.asks_the_x_server_until())
            .chain(self.follows_the_pointer_at())
            .chain(self.waits_for_an_owed_picture_until())
            .chain(self.enlarges_the_pointer_next())
            .chain(self.rests_the_pointer_until())
            .chain(self.does_what_the_corner_does_at())
            .chain(self.indicates_where_it_lands_at())
            .chain(self.stops_waiting_for_one_that_filled_at())
            .chain(self.brings_what_is_held_over_at())
            .chain(self.what_stays_goes_at())
            .chain(self.clipboard.takes_back_at())
            .chain(self.looks_at_the_controls_at())
            .chain(self.macros_due_at())
            .min()
    }

    pub(super) fn is_held(&self, id: SurfaceId) -> bool {
        self.surfaces.get(&id).is_some_and(|surface| {
            surface
                .queued
                .front()
                .is_some_and(|first| self.held_until(id, surface, &first.change).is_some())
        })
    }

    fn held_until(&self, id: SurfaceId, surface: &Surface, change: &Change) -> Option<Duration> {
        const LONGEST_BEAT: Duration = Duration::from_millis(200);

        if !change.follows_a_beat && change.not_before.is_none() || self.waits(id) {
            return None;
        }

        let until_the_beat = surface
            .awaits_a_beat
            .filter(|_| change.follows_a_beat)
            .map(|since| since + LONGEST_BEAT)
            .filter(|until| *until > self.now);

        until_the_beat.or_else(|| self.too_soon_until(id, change.not_before?))
    }

    fn too_soon_until(&self, id: SurfaceId, wanted: Duration) -> Option<Duration> {
        const AGAIN: Duration = Duration::from_millis(1);
        const JITTER_OF_STAMPS: Duration = Duration::from_micros(500);

        let screen = match self.giver_of(id, &self.lit_screens()) {
            Giver::AnyScreen => self.screens.first(),
            Giver::Screen(screen) => Some(screen),
            Giver::Nobody => None,
        };
        let beat = screen.and_then(|screen| screen.beat);
        let Some(Beat {
            shown,
            period,
            varies,
        }) = beat
        else {
            return (self.now < wanted).then_some(wanted);
        };

        (shown + JITTER_OF_STAMPS < wanted).then(|| {
            if varies {
                wanted.saturating_sub(shown.saturating_sub(self.now))
            } else {
                shown
                    .max(wanted.saturating_sub(period * 2))
                    .max(self.now + AGAIN)
            }
        })
    }
}

macro_rules! given_once {
    ($manager:ident, $requests:ident, $get:ident, $kept:ident, $exists:ident) => {
        impl Dispatch<$manager, ()> for Shell {
            fn request(
                shell: &mut Self,
                _: &Client,
                raw: &$manager,
                request: $requests::Request,
                (): &(),
                _: &DisplayHandle,
                data: &mut DataInit<'_, Self>,
            ) {
                let $requests::Request::$get { id, surface } = request else {
                    return;
                };
                let Some(&known) = surface.data::<SurfaceId>() else {
                    return;
                };
                let made = data.init(id, known);

                if let Some(surface) = shell.surfaces.get_mut(&known) {
                    if surface.paced.$kept.is_some() {
                        raw.post_error($requests::Error::$exists, "the surface has one already");
                    } else {
                        surface.paced.$kept = Some(made);
                    }
                }
            }
        }
    };
}

given_once!(
    WpFifoManagerV1,
    wp_fifo_manager_v1,
    GetFifo,
    fifo,
    AlreadyExists
);
given_once!(
    WpCommitTimingManagerV1,
    wp_commit_timing_manager_v1,
    GetTimer,
    timer,
    CommitTimerExists
);
given_once!(
    WpContentTypeManagerV1,
    wp_content_type_manager_v1,
    GetSurfaceContentType,
    content,
    AlreadyConstructed
);
given_once!(
    WpAlphaModifierV1,
    wp_alpha_modifier_v1,
    GetSurface,
    clearness,
    AlreadyConstructed
);
given_once!(
    WpTearingControlManagerV1,
    wp_tearing_control_manager_v1,
    GetTearingControl,
    haste,
    TearingControlExists
);

impl Dispatch<WpFifoV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WpFifoV1,
        request: wp_fifo_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, wp_fifo_v1::Request::Destroy) {
            return;
        }

        let Some(surface) = shell.surfaces.get_mut(id) else {
            raw.post_error(wp_fifo_v1::Error::SurfaceDestroyed, "the surface is gone");
            return;
        };

        match request {
            wp_fifo_v1::Request::SetBarrier => surface.pending.sets_a_beat = true,
            wp_fifo_v1::Request::WaitBarrier => surface.pending.follows_a_beat = true,
            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpFifoV1, id: &SurfaceId) {
        if let Some(surface) = shell.surfaces.get_mut(id) {
            surface.paced.fifo.take_if(|known| known == raw);
        }
    }
}

impl Dispatch<WpCommitTimerV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WpCommitTimerV1,
        request: wp_commit_timer_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        const NANOS_OF_A_SECOND: u32 = 1_000_000_000;

        let wp_commit_timer_v1::Request::SetTimestamp {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
        } = request
        else {
            return;
        };
        let Some(surface) = shell.surfaces.get_mut(id) else {
            raw.post_error(
                wp_commit_timer_v1::Error::SurfaceDestroyed,
                "the surface is gone",
            );
            return;
        };

        if tv_nsec >= NANOS_OF_A_SECOND {
            raw.post_error(
                wp_commit_timer_v1::Error::InvalidTimestamp,
                "a second has fewer nanoseconds",
            );
        } else if surface.pending.not_before.is_some() {
            raw.post_error(
                wp_commit_timer_v1::Error::TimestampExists,
                "the time was said already",
            );
        } else {
            surface.pending.not_before = Some(Duration::new(
                u64::from(tv_sec_hi) << 32 | u64::from(tv_sec_lo),
                tv_nsec,
            ));
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpCommitTimerV1, id: &SurfaceId) {
        if let Some(surface) = shell.surfaces.get_mut(id) {
            surface.paced.timer.take_if(|known| known == raw);
        }
    }
}

impl Dispatch<WpContentTypeV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WpContentTypeV1,
        request: wp_content_type_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wp_content_type_v1::Request::SetContentType { content_type } = request
            && let Some(surface) = shell.surfaces.get_mut(id)
        {
            surface.pending.content = content_type.into_result().ok();
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpContentTypeV1, id: &SurfaceId) {
        if let Some(surface) = shell.surfaces.get_mut(id)
            && surface
                .paced
                .content
                .take_if(|known| known == raw)
                .is_some()
        {
            surface.pending.content = Some(Type::None);
        }
    }
}

impl Dispatch<WpTearingControlV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WpTearingControlV1,
        request: wp_tearing_control_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wp_tearing_control_v1::Request::SetPresentationHint { hint } = request
            && let Some(surface) = shell.surfaces.get_mut(id)
        {
            surface.pending.haste = match hint.into_result() {
                Ok(PresentationHint::Async) => Some(Haste::AtOnce),
                _ => Some(Haste::AtTheBeat),
            };
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpTearingControlV1, id: &SurfaceId) {
        if let Some(surface) = shell.surfaces.get_mut(id)
            && surface.paced.haste.take_if(|known| known == raw).is_some()
        {
            surface.pending.haste = Some(Haste::AtTheBeat);
        }
    }
}

impl Dispatch<WpAlphaModifierSurfaceV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WpAlphaModifierSurfaceV1,
        request: wp_alpha_modifier_surface_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let wp_alpha_modifier_surface_v1::Request::SetMultiplier { factor } = request else {
            return;
        };

        match shell.surfaces.get_mut(id) {
            Some(surface) => {
                surface.pending.opacity = Some((f64::from(factor) / f64::from(u32::MAX)) as f32);
            }

            None => raw.post_error(
                wp_alpha_modifier_surface_v1::Error::NoSurface,
                "the surface is gone",
            ),
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpAlphaModifierSurfaceV1, id: &SurfaceId) {
        if let Some(surface) = shell.surfaces.get_mut(id)
            && surface
                .paced
                .clearness
                .take_if(|known| known == raw)
                .is_some()
        {
            surface.pending.opacity = Some(1.0);
        }
    }
}
