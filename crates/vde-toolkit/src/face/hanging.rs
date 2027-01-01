use std::time::{Duration, Instant};

use vde_wayland::{Arrived, Files, Gift, Source};
use vde_widgets::{Menu, Part, Rect, TabId};

use super::{Face, Over, all_by_the_app};
use crate::{
    app::{App, TabAsked},
    desk::{Offered, Wish},
    grid::GridSaid,
    page::Deed,
};

const CARRIES_AFTER: f32 = 8.0;
const HELD_FOR: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeldOver {
    Tab(TabId),
    Place(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pulled {
    begins: Instant,
    last: Instant,
}

impl Pulled {
    fn from(now: Instant) -> Self {
        const RESTS_FOR: Duration = Duration::from_millis(220);

        let begins = now + RESTS_FOR;

        Self {
            begins,
            last: begins,
        }
    }
}

impl<A: App> Face<A> {
    pub fn hangs(&mut self, at: Option<(f64, f64)>, now: Instant) -> bool {
        self.settle(now);
        self.surface = at;
        self.pointed = at.map(|(x, y)| self.within_surface(x, y));

        let tab = match self.part_at() {
            Some(Part::Tab(tab)) if !self.has_a_leaf() && self.dialog.is_none() => Some(tab),
            _ => None,
        };
        let is_another = self
            .app
            .tabs()
            .is_some_and(|tabs| tab.is_some_and(|tab| tabs.focused().id != tab));

        let hung = self
            .pointed
            .filter(|_| !self.is_covered())
            .and_then(|(x, y)| self.page.taking_at(x, y))
            .filter(|target| {
                self.is_brought_files
                    || target.takes_text()
                    || (self.is_brought_something_to_keep && target.keeps.is_some())
            })
            .map(|target| target.who);

        if hung != self.hung {
            self.hung = hung;
            self.is_stale = true;
        }

        self.mark_where_it_lands();

        let over = tab.filter(|_| is_another).map(HeldOver::Tab).or_else(|| {
            hung.filter(|who| {
                self.page
                    .of(*who)
                    .is_some_and(|target| target.opens.is_some())
            })
            .map(HeldOver::Place)
        });

        if over != self.held_over.map(|(over, _)| over) {
            self.held_over = over.map(|over| (over, Some(now + HELD_FOR)));
        }

        self.pulled = (self.pull_of_what_hangs() != 0.0)
            .then(|| self.pulled.unwrap_or_else(|| Pulled::from(now)));

        hung.is_some()
    }

    pub fn card_hangs(&mut self, at: Option<(f64, f64)>, now: Instant) -> bool {
        self.settle(now);

        let pointed = at.map(|(x, y)| self.within_surface(x, y));
        let takes_at = pointed
            .filter(|_| !self.is_covered())
            .and_then(|(x, y)| match self.page.at(x, y)?.deed {
                Deed::Raise(leaf) => Some(leaf),
                _ => None,
            })
            .filter(|leaf| self.app.takes_a_card(leaf));

        if takes_at != self.takes_a_card_at {
            self.takes_a_card_at = takes_at;
            self.is_stale = true;
        }

        takes_at.is_some()
    }

    pub const fn is_brought_files(&mut self, is_brought_files: bool) {
        self.is_brought_files = is_brought_files;
    }

    pub const fn is_brought_something_to_keep(&mut self, is_brought: bool) {
        self.is_brought_something_to_keep = is_brought;
    }

    pub fn is_given(&mut self, brought: Option<Gift>) {
        self.given = brought;
    }

    pub(super) fn hung_in_light(&self) -> Option<u64> {
        self.hung
            .filter(|who| self.is_brought_files || !self.is_an_editor(*who))
    }

    fn is_an_editor(&self, who: u64) -> bool {
        self.page
            .of(who)
            .is_some_and(|target| matches!(target.deed, Deed::Edit { .. }))
    }

    pub const fn takes_what_hangs(&self) -> bool {
        self.hung.is_some()
    }

    pub const fn is_pulled_by_what_hangs(&self) -> bool {
        self.pulled.is_some()
    }

    pub(super) fn pulled_due(&self, now: Instant) -> Option<Instant> {
        self.pulled.map(|pulled| pulled.begins.max(now))
    }

    fn pull_of_what_hangs(&self) -> f32 {
        if let Some(who) = self
            .hung
            .filter(|who| !self.is_brought_files && self.is_an_editor(*who))
        {
            return self.pull_of_the_editor(who);
        }

        let Some((x, y)) = self
            .pointed
            .filter(|_| !self.is_covered() && self.dialog.is_none())
        else {
            return 0.0;
        };

        let (view, scrolled, most) = self
            .page
            .region_at(x, y)
            .map_or((self.page.view, self.scrolled, self.page.most), |region| {
                (region.view, region.scrolled, region.most)
            });

        if view.holds(x, y) {
            self.pull_near_the_edge(view, y, (scrolled > 0.0, scrolled < most))
        } else {
            0.0
        }
    }

    pub(super) fn pull_near_the_edge(
        &self,
        view: Rect,
        y: f32,
        (can_go_up, can_go_down): (bool, bool),
    ) -> f32 {
        const NEAR_THE_EDGE: f32 = 44.0;

        let near = self
            .measure_for_the_page()
            .of(NEAR_THE_EDGE)
            .min(view.height / 4.0);
        let above = 1.0 - (y - view.y) / near;
        let below = 1.0 - (view.bottom() - y) / near;

        if above > 0.0 && can_go_up {
            -above
        } else if below > 0.0 && can_go_down {
            below
        } else {
            0.0
        }
    }

    pub(super) fn follow_what_hangs(&mut self, now: Instant) {
        const SLOWEST: f32 = 90.0;
        const FASTEST: f32 = 1500.0;
        const LONGEST_STEP: f32 = 0.05;

        let Some(pulled) = self.pulled.filter(|pulled| pulled.begins <= now) else {
            return;
        };
        let pull = self.pull_of_what_hangs();
        let step = now
            .saturating_duration_since(pulled.last)
            .as_secs_f32()
            .min(LONGEST_STEP);
        let speed = SLOWEST + (FASTEST - SLOWEST) * pull * pull;

        self.pulled = Some(Pulled {
            last: now,
            ..pulled
        });

        let by = self.measure_for_the_page().of(speed).copysign(pull) * step;
        let editor = self
            .hung
            .filter(|who| !self.is_brought_files && self.is_an_editor(*who));

        if !editor.is_some_and(|who| self.scroll_the_editor_below(who, by)) {
            self.scroll_what_is_below(by);
        }

        self.hangs(self.surface, now);
    }

    pub fn held_due(&self) -> Option<Instant> {
        self.held_over.and_then(|(_, due)| due)
    }

    pub(super) fn open_what_is_held_over(&mut self, now: Instant) {
        let Some((over, Some(due))) = self.held_over else {
            return;
        };

        if due > now {
            return;
        }

        self.held_over = Some((over, None));

        match over {
            HeldOver::Tab(tab) => {
                let focused = self.app.tabs().map(|tabs| tabs.focused().id);

                self.tab_before_carrying = self.tab_before_carrying.or(focused);
                self.ask_for_a_tab(TabAsked::Focus(tab), now);
            }

            HeldOver::Place(who) => {
                if let Some(means) = self.page.of(who).and_then(|target| target.opens.clone()) {
                    self.say(means, now);
                }
            }
        }
    }

    pub fn carrying_ends(&mut self, is_dropped: bool, now: Instant) {
        self.held_over = None;
        self.pulled = None;

        let before = self.tab_before_carrying.take();

        self.app.carrying_ends(is_dropped, &mut self.desk);
        self.take_back(now);

        if let Some(tab) = before.filter(|_| !is_dropped) {
            self.ask_for_a_tab(TabAsked::Focus(tab), now);
        }
    }

    pub fn dropped(&mut self, arrived: Arrived, now: Instant) {
        let Source::Dropped { x, y } = arrived.from else {
            return;
        };

        let given = self.given.take();

        self.is_brought_files = !arrived.files.is_empty();
        self.is_brought_something_to_keep = given.is_some();
        self.hangs(Some((x.into(), y.into())), now);
        self.held_over = None;
        self.pulled = None;

        let hung = self.hung.take();

        self.mark_where_it_lands();

        let Some(who) = hung else {
            return;
        };

        self.is_stale = true;

        match self
            .page
            .of(who)
            .map(|target| (&target.deed, &target.takes, &target.keeps))
        {
            Some((Deed::Type { .. }, ..)) => {
                self.drop_into_a_field(who, &arrived.text, now);
            }

            Some((_, Some(takes), _)) if !arrived.files.is_empty() => {
                let message = takes(arrived.files);

                self.say(message, now);
            }

            Some((_, _, Some(keeps))) if let Some(given) = given => {
                let message = keeps(given);

                self.say(message, now);
            }

            Some((Deed::Cells, ..)) => {
                let said = if arrived.files.is_empty() {
                    GridSaid::Dropped(arrived.text)
                } else {
                    GridSaid::Brought(arrived.files)
                };

                self.drop_into_the_cells(who, said, now);
            }

            Some((Deed::Edit { .. }, ..)) => {
                self.drop_into_an_editor(who, &arrived.text, now);
            }

            _ => {}
        }
    }

    pub fn pasted(&mut self, files: Files, text: String, now: Instant) {
        if self.over.is_some()
            || self.dialog.is_some()
            || self.is_typing_in_a_field()
            || self.is_writing()
            || self.who_types_into_cells().is_some()
        {
            self.paste(&text, now);
        } else {
            self.app.pasted(files, &mut self.desk);
            self.take_back(now);
        }
    }

    pub(super) fn open_what_is_offered(&mut self, offered: Offered<A::Message>) {
        if self.has_a_leaf() && offered.at.is_none() {
            let at = self
                .offered_at
                .filter(|_| self.has_just_picked)
                .or(self.pointed)
                .unwrap_or_default();
            let menu = Menu::of(all_by_the_app(offered.menu.clone()), at);

            if menu.is_some_and(|menu| self.lays_on_the_leaf(&menu, at)) {
                return;
            }
        }

        let window = self.extent.window();
        let wished = offered
            .at
            .map(|(x, y)| self.extent.within(x.into(), y.into()));
        let pointed = self.surface.map(|(x, y)| self.extent.within(x, y));

        let goes_on_from = self
            .menu_of
            .filter(|_| self.has_just_picked)
            .and_then(|who| {
                let owner = self.page.of(who)?;
                let is_in_a_list = matches!(owner.deed, Deed::Pick { .. } | Deed::Picks(_));

                (!is_in_a_list).then_some((who, owner.rect))
            });
        let chosen_at = self
            .menu_at
            .filter(|_| self.has_just_picked && goes_on_from.is_none());
        let at = wished
            .or(chosen_at)
            .or(self.offered_at.filter(|_| self.has_just_picked))
            .or(pointed)
            .unwrap_or((window.width / 2.0, window.height / 2.0));

        self.begin_to_rise();
        self.menu_of = goes_on_from.map(|(who, _)| who);
        self.menu_beside = goes_on_from.map(|(_, rect)| self.beside(rect));
        self.menu_owner_at = goes_on_from.map(|(_, rect)| (rect.x, rect.y));
        self.menu_takes_the_keys = self.takes_the_keys_now();

        let at = goes_on_from.map_or(at, |(_, rect)| (rect.x, rect.bottom()));

        self.menu_at = Some(at);
        self.offered_at = Some(at);
        self.over = Menu::of(all_by_the_app(offered.menu), at).map(Over::Menu);
    }

    pub(super) fn is_far_enough_to_carry(&self, from: (f32, f32), (x, y): (f32, f32)) -> bool {
        (x - from.0).hypot(y - from.1) >= self.measure_for_the_page().of(CARRIES_AFTER)
    }

    pub(super) fn carry_the_picture(&mut self, who: u64, from: (f32, f32), at: (f32, f32)) {
        if !self.is_far_enough_to_carry(from, at) {
            return;
        }

        if let Some(Deed::Look(Some(gives))) = self.deed(who) {
            self.holding = None;
            self.wish(Wish::Carry(gives()));
        }
    }

    pub(super) fn carry_what_is_chosen(&mut self, list: u64, from: (f32, f32), (x, y): (f32, f32)) {
        if !self.is_far_enough_to_carry(from, (x, y)) {
            return;
        }

        let gives = match self.page.of(list).map(|target| &target.deed) {
            Some(Deed::Picks(listed)) => listed.picks.gives.clone(),
            _ => None,
        };

        if let Some(gives) = gives {
            self.holding = None;

            let carried = gives();

            if !carried.paths.is_empty() || !self.app.carry_deferred(&mut self.desk) {
                self.wish(Wish::Carry(carried));
            }
        }
    }
}
