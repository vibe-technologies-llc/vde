use std::{collections::HashMap, time::Duration};

use vde_protocol::server::vde_asking_v1::{self, VdeAskingV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

use super::{Audience, Shell, surface::SurfaceId};

const BEFORE_IT_TAKES_A_PRESS: Duration = Duration::from_millis(700);

#[derive(Debug, Default)]
pub struct Asking {
    questions: HashMap<SurfaceId, Option<Duration>>,
}

impl Asking {
    pub fn is_a_question(&self, surface: SurfaceId) -> bool {
        self.questions.contains_key(&surface)
    }

    pub fn forget(&mut self, surface: SurfaceId) {
        self.questions.remove(&surface);
    }
}

impl Shell {
    pub(super) fn is_asking(&self) -> bool {
        !self.is_locked() && self.a_question_is_shown().is_some()
    }

    pub(super) fn holds_off_a_press(&mut self, surface: SurfaceId) -> bool {
        let root = self.root_of(surface);
        let now = self.now;

        match self.asking.questions.get_mut(&root) {
            Some(Some(appeared)) if now < *appeared + BEFORE_IT_TAKES_A_PRESS => {
                *appeared = now;
                true
            }

            Some(appeared) => appeared.is_none(),
            None => false,
        }
    }

    pub(super) fn a_question_appears(&mut self, surface: SurfaceId) {
        if let Some(appeared) = self.asking.questions.get_mut(&surface) {
            *appeared = Some(self.now);
            self.heed_the_gates_of_remotes();
        }
    }

    pub(super) fn the_questions_appear_anew(&mut self) {
        for appeared in self.asking.questions.values_mut() {
            *appeared = Some(self.now);
        }
    }

    fn asks_the_person_on(&mut self, surface: SurfaceId) {
        self.asking
            .questions
            .entry(surface)
            .or_insert(Some(self.now));
        self.is_stale = true;
        self.heed_the_gates_of_remotes();
        self.focus();
    }
}

impl GlobalDispatch<VdeAskingV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeAskingV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeAskingV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeAskingV1,
        request: vde_asking_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let vde_asking_v1::Request::Ask { surface } = request
            && let Some(id) = surface.data::<SurfaceId>().copied()
        {
            shell.asks_the_person_on(id);
        }
    }
}
