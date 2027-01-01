use std::{collections::HashMap, time::Duration};

use vde_protocol::server::vde_asking_v1::{self, VdeAskingV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

use super::{Audience, Shell, surface::SurfaceId};

#[derive(Clone, Copy, Debug)]
struct Appeared {
    first: Duration,
    takes_presses_from: Duration,
}

#[derive(Debug, Default)]
pub struct Asking {
    questions: HashMap<SurfaceId, Appeared>,
    waiting: HashMap<SurfaceId, Turned>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turned {
    ToIt,
    Away,
}

impl Appeared {
    fn at(now: Duration) -> Self {
        const BEFORE_IT_TAKES_A_PRESS: Duration = Duration::from_millis(400);

        Self {
            first: now,
            takes_presses_from: now + BEFORE_IT_TAKES_A_PRESS,
        }
    }

    fn is_pressed_too_soon(&mut self, now: Duration) -> bool {
        const BETWEEN_HASTY_PRESSES: Duration = Duration::from_millis(250);
        const AT_MOST: Duration = Duration::from_millis(900);

        let is_too_soon = now < self.takes_presses_from;

        if is_too_soon {
            self.takes_presses_from = self
                .takes_presses_from
                .max(now + BETWEEN_HASTY_PRESSES)
                .min(self.first + AT_MOST);
        }

        is_too_soon
    }
}

impl Asking {
    pub fn is_a_question(&self, surface: SurfaceId) -> bool {
        self.questions.contains_key(&surface)
    }

    pub fn forget(&mut self, surface: SurfaceId) {
        self.questions.remove(&surface);
        self.waiting.remove(&surface);
    }

    pub fn waits(&self, surface: SurfaceId) -> bool {
        self.waiting.contains_key(&surface)
    }
}

impl Shell {
    pub(super) fn is_asking(&self) -> bool {
        !self.is_locked() && self.a_question_is_shown().is_some()
    }

    pub(super) fn holds_off_a_press(&mut self, surface: SurfaceId) -> bool {
        let root = self.root_of(surface);
        let now = self.now;

        self.asking
            .questions
            .get_mut(&root)
            .is_some_and(|appeared| appeared.is_pressed_too_soon(now))
    }

    pub(super) fn a_question_appears(&mut self, surface: SurfaceId) {
        if let Some(appeared) = self.asking.questions.get_mut(&surface) {
            *appeared = Appeared::at(self.now);
            self.heed_the_gates_of_remotes();
        }
    }

    pub(super) fn the_questions_appear_anew(&mut self) {
        for appeared in self.asking.questions.values_mut() {
            *appeared = Appeared::at(self.now);
        }
    }

    pub(super) fn is_turned_away_from(&self, surface: SurfaceId) -> bool {
        self.asking.waiting.get(&surface) == Some(&Turned::Away) && self.desktop.focused().is_some()
    }

    pub(super) fn turns_away_from_what_waits(&mut self) {
        for turned in self.asking.waiting.values_mut() {
            *turned = Turned::Away;
        }
    }

    pub(super) fn turns_by_a_press(&mut self, below: SurfaceId) {
        let root = self.root_of(below);

        if let Some(turned) = self.asking.waiting.get_mut(&root) {
            *turned = Turned::ToIt;
            self.focus();
        } else if self.window_of(below).is_some() {
            self.turns_away_from_what_waits();
        }
    }

    pub(super) fn prompt_that_has_the_keys(&self) -> Option<SurfaceId> {
        self.overlay()
            .filter(|overlay| !self.is_locked() && self.asking.waits(*overlay))
    }

    fn waits_for_an_answer_on(&mut self, surface: SurfaceId) {
        self.asking.waiting.entry(surface).or_insert(Turned::ToIt);
        self.focus();
    }

    fn asks_the_person_on(&mut self, surface: SurfaceId) {
        self.asking
            .questions
            .entry(surface)
            .or_insert(Appeared::at(self.now));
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
        match request {
            vde_asking_v1::Request::Ask { surface } => {
                if let Some(id) = surface.data::<SurfaceId>() {
                    shell.asks_the_person_on(*id);
                }
            }

            vde_asking_v1::Request::Wait { surface } => {
                if let Some(id) = surface.data::<SurfaceId>() {
                    shell.waits_for_an_answer_on(*id);
                }
            }

            _ => {}
        }
    }
}
