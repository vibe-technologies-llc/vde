use std::{collections::HashMap, time::Duration};

use vde_core::{Point, Rect, Size};
use vde_protocol::server::vde_asking_v1::{self, VdeAskingV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

use super::{
    Audience, Shell,
    parts::centred,
    surface::{Surface, SurfaceId},
};

#[derive(Clone, Copy, Debug)]
struct Appeared {
    first: Duration,
    takes_presses_from: Duration,
}

#[derive(Debug, Default)]
pub struct Asking {
    questions: HashMap<SurfaceId, Appeared>,
    waiting: HashMap<SurfaceId, Waiting>,
    carried: Option<Carried>,
}

#[derive(Clone, Copy, Debug)]
struct Waiting {
    turned: Turned,
    moved_by: Point,
}

#[derive(Clone, Copy, Debug)]
struct Carried {
    surface: SurfaceId,
    taken_at: Point,
    was_moved_by: Point,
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
        self.asking
            .waiting
            .get(&surface)
            .is_some_and(|waiting| waiting.turned == Turned::Away)
            && self.desktop.focused().is_some()
    }

    pub(super) fn turns_away_from_what_waits(&mut self) {
        if self.asking.waiting.is_empty() {
            return;
        }

        for waiting in self.asking.waiting.values_mut() {
            waiting.turned = Turned::Away;
        }

        self.focus();
    }

    pub(super) fn turns_by_a_press(&mut self, below: SurfaceId) {
        let root = self.root_of(below);

        if let Some(waiting) = self.asking.waiting.get_mut(&root) {
            waiting.turned = Turned::ToIt;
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
        self.asking.waiting.entry(surface).or_insert(Waiting {
            turned: Turned::ToIt,
            moved_by: Point::default(),
        });
        self.focus();
    }

    fn takes_a_prompt(&mut self, surface: SurfaceId) {
        let is_held = self.seat.is_pressed()
            && self
                .seat
                .pointed_at
                .is_some_and(|below| self.root_of(below) == surface);

        if let Some(waiting) = self.asking.waiting.get(&surface)
            && let Some(pointer) = self.pointer().filter(|_| is_held)
        {
            self.asking.carried = Some(Carried {
                surface,
                taken_at: pointer.at,
                was_moved_by: waiting.moved_by,
            });
        }
    }

    pub(super) fn carries_a_prompt(&mut self) {
        let Some(carried) = self.asking.carried else {
            return;
        };
        let Some(pointer) = self.pointer() else {
            return;
        };

        if let Some(waiting) = self.asking.waiting.get_mut(&carried.surface) {
            waiting.moved_by = Point {
                x: carried.was_moved_by.x + pointer.at.x - carried.taken_at.x,
                y: carried.was_moved_by.y + pointer.at.y - carried.taken_at.y,
            };
            self.is_stale = true;
        }
    }

    pub(super) fn puts_the_prompt_down(&mut self) {
        let Some(carried) = self.asking.carried.take() else {
            return;
        };

        let lies = self
            .parts
            .iter()
            .find(|part| part.surface == carried.surface);
        let kept = lies.and_then(|part| {
            let (area, size) = (self.area_of_a_part(part)?, self.size_of(part.surface)?);

            let (at, usual) = (self.origin_of_a_part(part.surface)?, centred(size, area));

            Some(Point {
                x: at.x - usual.x,
                y: at.y - usual.y,
            })
        });

        if let Some(waiting) = self.asking.waiting.get_mut(&carried.surface)
            && let Some(kept) = kept
        {
            waiting.moved_by = kept;
        }
    }

    pub(super) fn where_a_prompt_lies(&self, surface: SurfaceId, size: Size, area: Rect) -> Point {
        let usual = centred(size, area);
        let Some(Waiting { moved_by, .. }) = self.asking.waiting.get(&surface) else {
            return usual;
        };
        let card = self
            .surfaces
            .get(&surface)
            .and_then(Surface::touched_within)
            .unwrap_or(Rect::new(0, 0, size.width, size.height));
        let kept = |at: i32, (card, length): (i32, i32), (from, room): (i32, i32)| {
            at.clamp(from - card, from - card + (room - length).max(0))
        };

        Point {
            x: kept(
                usual.x + moved_by.x,
                (card.origin.x, card.size.width),
                (area.origin.x, area.size.width),
            ),
            y: kept(
                usual.y + moved_by.y,
                (card.origin.y, card.size.height),
                (area.origin.y, area.size.height),
            ),
        }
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

            vde_asking_v1::Request::Carry { surface } => {
                if let Some(id) = surface.data::<SurfaceId>() {
                    shell.takes_a_prompt(*id);
                }
            }

            _ => {}
        }
    }
}
