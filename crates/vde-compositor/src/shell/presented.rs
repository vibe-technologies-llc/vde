use std::{rc::Rc, time::Duration};

use wayland_protocols::wp::presentation_time::server::{
    wp_presentation::{self, WpPresentation},
    wp_presentation_feedback::{self, Kind, WpPresentationFeedback},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
    protocol::{wl_callback::WlCallback, wl_output::WlOutput},
};

use super::{
    Shell,
    locking::Told,
    offering::Audience,
    pacing::Haste,
    surface::{Surface, SurfaceId},
    tally::{Counts, Held},
};

#[derive(Debug, Default)]
pub struct Due {
    callbacks: Vec<Held<WlCallback>>,
    feedbacks: Vec<(SurfaceId, Held<WpPresentationFeedback>, Vec<WlOutput>)>,
    locks: Vec<Rc<Told>>,
    as_they_are: Vec<SurfaceId>,
}

impl Due {
    #[cfg(test)]
    pub const fn is_empty(&self) -> bool {
        self.callbacks.is_empty() && self.feedbacks.is_empty()
    }

    pub fn join(&mut self, other: Self) {
        self.callbacks.extend(other.callbacks);
        self.feedbacks.extend(other.feedbacks);
        self.locks.extend(other.locks);
    }

    pub fn are_shown_as_they_are(&mut self, surfaces: Vec<SurfaceId>) {
        self.as_they_are = surfaces;
    }

    pub fn was_shown(&mut self, at: Duration, period: Duration, haste: Haste) {
        let (seconds, period) = (at.as_secs(), period.as_nanos() as u32);
        let how = match haste {
            Haste::AtTheBeat => Kind::Vsync | Kind::HwClock | Kind::HwCompletion,
            Haste::AtOnce => Kind::HwClock | Kind::HwCompletion,
        };

        self.locks.clear();

        for callback in self.callbacks.drain(..) {
            callback.raw.done(at.as_millis() as u32);
        }

        for (surface, feedback, outputs) in self.feedbacks.drain(..) {
            let how = if self.as_they_are.contains(&surface) {
                how | Kind::ZeroCopy
            } else {
                how
            };

            for output in &outputs {
                feedback.raw.sync_output(output);
            }

            feedback.raw.presented(
                (seconds >> 32) as u32,
                seconds as u32,
                at.subsec_nanos(),
                period,
                0,
                0,
                how,
            );
        }
    }

    pub fn may_draw_again(&mut self, at: Duration) {
        for callback in self.callbacks.drain(..) {
            callback.raw.done(at.as_millis() as u32);
        }
    }

    pub fn was_never_shown(&mut self, at: Duration) {
        self.may_draw_again(at);
        discard(self.feedbacks.drain(..).map(|(_, feedback, _)| feedback));
    }
}

impl Shell {
    pub fn due_on(&mut self, screen: &str) -> Due {
        let locks = self.told_on(screen).into_iter().collect();
        let due = self.due_of(screen, |_| true);

        Due { locks, ..due }
    }

    pub fn due_of_the_cursors_on(&mut self, screen: &str) -> Due {
        self.due_of(screen, Surface::is_a_cursor)
    }

    fn due_of(&mut self, screen: &str, is_meant: impl Fn(&Surface) -> bool) -> Due {
        let elsewhere = self.waiting_for_other_screens_than(screen);
        let outputs = self
            .screens
            .iter()
            .find(|known| known.shown.name == screen)
            .map(|known| known.bound.as_slice())
            .unwrap_or_default();
        let mut due = Due::default();

        for (id, surface) in &mut self.surfaces {
            if elsewhere.contains(id) || !is_meant(surface) {
                continue;
            }

            surface.awaits_a_beat = None;
            due.callbacks.append(&mut surface.callbacks);

            for feedback in std::mem::take(&mut surface.feedbacks) {
                let theirs = outputs
                    .iter()
                    .filter(|output| output.id().same_client_as(&feedback.raw.id()))
                    .cloned()
                    .collect();

                due.feedbacks.push((*id, feedback, theirs));
            }
        }

        due
    }
}

pub fn discard(feedbacks: impl IntoIterator<Item = Held<WpPresentationFeedback>>) {
    for feedback in feedbacks {
        feedback.raw.discarded();
    }
}

impl GlobalDispatch<WpPresentation, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpPresentation>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        const MONOTONIC: u32 = 1;

        data.init(new, ()).clock_id(MONOTONIC);
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<WpPresentation, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WpPresentation,
        request: wp_presentation::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_presentation::Request::Feedback { surface, callback } = request {
            let feedback = data.init(callback, ());
            let Some(&id) = surface
                .data::<SurfaceId>()
                .filter(|id| shell.surfaces.contains_key(id))
            else {
                feedback.discarded();
                return;
            };
            let counted = shell.count(&feedback, Counts::Feedbacks);

            if let Some(surface) = shell.surfaces.get_mut(&id) {
                surface.pending.feedbacks.push(Held::new(feedback, counted));
            }
        }
    }
}

impl Dispatch<WpPresentationFeedback, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpPresentationFeedback,
        _: wp_presentation_feedback::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
