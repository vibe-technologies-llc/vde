use std::time::Instant;

use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_render::PlacedCells;
use vde_wayland::{Can, Sides, States};
use vde_widgets::{Answer, Measure, Question, Rect, Room, Shape};

use super::{Face, dialog::Of};
use crate::{
    app::{App, Place},
    extent::Extent,
    page::{Deed, Page, Target},
};

pub(super) struct Behind {
    extent: Extent,
    measure: Measure,
    shapes: Vec<Shape>,
    cells: Vec<PlacedCells>,
    typed_at: Option<Rect>,
    is_unseen: bool,
    is_in_front: bool,
    wanted: (u32, u32),
    tallest: Option<u32>,
}

impl<A: App> Face<A> {
    pub fn stands_its_dialogs_apart(&mut self) {
        self.stands_dialogs_apart = self.app.place() == Place::Window;

        if self.stands_dialogs_apart
            && let Some(super::Over::Question(question)) = self
                .over
                .take_if(|over| matches!(over, super::Over::Question(_)))
        {
            self.asks_apart(question);
            self.take_the_dialog();
        }
    }

    pub(super) fn is_apart(&self) -> bool {
        self.behind
            .as_ref()
            .is_some_and(|behind| !behind.is_in_front)
    }

    pub const fn wants_a_window_for_its_dialog(&self) -> bool {
        self.stands_dialogs_apart && self.dialog.is_some()
    }

    pub fn states_of_the_window(&self) -> States {
        match &self.behind {
            Some(behind) if !behind.is_in_front => behind.extent.states,
            _ => self.extent.states,
        }
    }

    pub fn title_in_front(&self) -> String {
        self.dialog_title()
            .map_or_else(|| self.app.title(), str::to_owned)
    }

    pub fn dialog_stands_apart(&mut self) {
        let wanted = self.size_of_the_dialog(None);

        let extent = Extent {
            width: wanted.0,
            height: wanted.1,
            states: States::default(),
            can: Can::default(),
            ..self.extent
        };

        self.behind = Some(Behind {
            extent: std::mem::replace(&mut self.extent, extent),
            measure: self.measure.clone(),
            shapes: std::mem::take(&mut self.shapes),
            cells: std::mem::take(&mut self.cells),
            typed_at: self.typed_at.take(),
            is_unseen: true,
            is_in_front: false,
            wanted,
            tallest: None,
        });
        self.is_looked_at_anew();
    }

    pub fn dialog_is_gone(&mut self) {
        let Some(behind) = self.behind.take() else {
            return;
        };

        self.extent = behind.extent;
        self.measure = behind.measure;
        self.shapes = behind.shapes;
        self.cells = behind.cells;
        self.typed_at = None;
        self.is_looked_at_anew();
    }

    fn is_looked_at_anew(&mut self) {
        self.surface = None;
        self.pointed = None;
        self.holding = None;
        self.hint = None;
        self.clear_risen_scale();
        self.is_stale = true;
        self.is_unseen = true;
    }

    pub fn turn_around(&mut self) {
        let Some(behind) = &mut self.behind else {
            return;
        };

        std::mem::swap(&mut self.extent, &mut behind.extent);
        std::mem::swap(&mut self.measure, &mut behind.measure);
        std::mem::swap(&mut self.shapes, &mut behind.shapes);
        std::mem::swap(&mut self.cells, &mut behind.cells);
        std::mem::swap(&mut self.typed_at, &mut behind.typed_at);
        std::mem::swap(&mut self.is_unseen, &mut behind.is_unseen);
        behind.is_in_front = !behind.is_in_front;
    }

    pub const fn is_no_taller_than(&mut self, tallest: Option<u32>) {
        if let Some(behind) = &mut self.behind {
            behind.tallest = tallest;
            self.is_stale = true;
        }
    }

    pub fn size_the_dialog_wants(&self) -> Option<(u32, u32)> {
        self.behind.as_ref().map(|behind| behind.wanted)
    }

    pub fn dialog_is_sized(&mut self, (width, height): (u32, u32), now: Instant) {
        self.extent.width = width;
        self.extent.height = height;
        self.is_unseen = true;

        if !self.is_stale {
            self.sketch_the_dialog(now);
        }
    }

    pub(super) fn edges_at(&self, x: f64, y: f64) -> Option<Sides> {
        if self.is_apart() {
            None
        } else {
            self.extent.edges_at(x, y)
        }
    }

    pub(super) fn sketch_apart(&mut self, now: Instant) {
        self.turn_around();
        self.sketch_what_is_behind(now);
        self.turn_around();
        self.sketch_the_dialog(now);
    }

    fn sketch_what_is_behind(&mut self, now: Instant) {
        self.lay_out();
        self.turn_to_the_section(now);

        let wear = self.worn(now);
        let measure = self.measure.clone();

        let mut on = self.new_sketch(&wear, &measure);

        let cells = self
            .draw_what_the_window_holds((self.scrolled_behind, None, true), &mut on)
            .as_ref()
            .map_or_else(Vec::new, Page::cells);

        self.draw_the_title_bar(None, &mut on);

        if let Some(message) = &self.message {
            message.draw_above_the_foot(&self.room, &mut on);
        }

        self.shows(on, cells);
    }

    fn sketch_the_dialog(&mut self, now: Instant) {
        let wanted =
            self.size_of_the_dialog(self.behind.as_ref().and_then(|behind| behind.tallest));
        let whole = self.extent.window();
        let window = Rect::new(0.0, 0.0, whole.width, whole.height);

        if let Some(behind) = &mut self.behind {
            behind.wanted = wanted;
        }

        self.chrome = None;
        self.room = Room::within(None, window, window);
        self.take_the_fields();
        self.is_stale = false;

        let wear = self.worn(now);
        let (measure, composing) = (self.measure.clone(), self.composing.clone());

        let mut on = self.new_sketch(&wear, &measure);

        on.composing = composing.reveal();

        let ground = self
            .dialog
            .as_ref()
            .map_or(wear.ground, |dialog| dialog.ground(&wear));

        on.fill(window, ground, 0.0);

        let once_it_has_grown = Rect {
            height: self.extent.pixels(wanted.1) as f32,
            ..window
        };
        let page = self
            .dialog
            .as_ref()
            .map(|dialog| self.draw_what_the_dialog_holds(dialog, once_it_has_grown, &mut on));

        let cells = page.as_ref().map_or_else(Vec::new, Page::cells);

        self.dialog_card = Some(window);

        if self.takes_up_the_page(page, false, now) {
            self.sketch_the_dialog(now);
            return;
        }

        self.draw_what_lies_over(&mut on);
        self.typed_at = on.typed_at;
        self.shows(on, cells);
        self.sketch_what_is_raised(&wear);
        self.is_untold |= self.is_heard;
    }

    pub(super) fn asks_apart(&mut self, question: Question<A::Message>) {
        self.leave_what_is_raised();
        self.asked_apart = Some(question);
    }

    pub(super) fn answer_the_question(&mut self, answer: Answer, now: Instant) {
        let answered = self
            .asked_apart
            .take()
            .and_then(|question| question.answered(answer));

        match answered {
            Some(means) => self.say(means, now),
            None => self.take_back(now),
        }
    }

    pub(super) fn stand_a_leaf_apart(&mut self, name: &'static str) {
        if self.leaf_apart == Some(name) {
            self.leave_the_leaf_apart();
            return;
        }

        self.leave_what_is_raised();
        self.leave_the_leaf_apart();
        self.app.leaf_turned(name, true, &mut self.desk);

        if self.app.leaf(name).is_some() {
            self.leaf_apart = Some(name);
        } else {
            self.app.leaf_turned(name, false, &mut self.desk);
        }

        self.view = super::view_of(&self.app);
        self.is_stale = true;
    }

    pub(super) fn leave_the_leaf_apart(&mut self) {
        let Some(name) = self.leaf_apart.take() else {
            return;
        };

        self.fields.retain(|_, field| !field.is_secret());
        self.composing.clear();
        self.app.leaf_turned(name, false, &mut self.desk);
        self.view = super::view_of(&self.app);
        self.is_stale = true;
    }

    pub(super) fn answers_the_dialog(&mut self, event: &KeyEvent, now: Instant) -> bool {
        let is_a_letter_of_a_question =
            self.dialog_is_of() == Some(Of::AQuestion) && matches!(event.key, Key::Letter(_));
        let is_for_the_dialog = self.dialog.is_some()
            && self.over.is_none()
            && (self.focused.is_none() || is_a_letter_of_a_question)
            && event.stroke != Stroke::Release
            && event.modifiers.without_locks().is_empty();

        if !is_for_the_dialog {
            return false;
        }

        if self.dialog_is_of() == Some(Of::AQuestion) {
            return self.answers_the_question(event, now);
        }

        match self.page.main {
            Some(main) if event.key == Key::Enter => {
                self.do_the_deed(main, now);
                true
            }

            _ => false,
        }
    }

    fn answers_the_question(&mut self, event: &KeyEvent, now: Instant) -> bool {
        let Some(question) = &mut self.asked_apart else {
            return false;
        };

        if matches!(event.key, Key::Left | Key::Right) {
            let usual = question
                .clone()
                .typed(&KeyEvent::pressed(Key::Enter, Modifiers::NONE));

            self.focused = self.page.targets.iter().find_map(|target| match target {
                Target {
                    who,
                    deed: Deed::Answer(answer),
                    ..
                } if Some(*answer) == usual => Some(*who),
                _ => None,
            });
            return false;
        }

        if event.key == Key::Tab {
            return false;
        }

        let answer = question.typed(event);
        let is_answered = answer.is_some();

        if let Some(answer) = answer {
            self.answer_the_question(answer, now);
        }

        is_answered
    }
}
