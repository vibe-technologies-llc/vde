use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_wayland::PointerButton;
use vde_widgets::Rect;

use super::{Face, Holding, pointing::AGAIN_WITHIN};
use crate::{
    album::LaidAlbum,
    app::{App, Input},
    page::Deed,
    picking::{Listed, Pick},
};

const MOVES_AFTER: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub list: u64,
    from: (f32, f32),
    to: (f32, f32),
    held: Modifiers,
    has_moved: bool,
    pressed: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct NamesNext {
    list: u64,
    at: usize,
    pub due: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct Laid {
    rect: Rect,
    columns: usize,
    step: (f32, f32),
    count: usize,
    album: Option<Rc<LaidAlbum>>,
}

impl Band {
    fn keeps(&self) -> bool {
        adds(self.held)
    }

    pub fn shown(&self) -> Option<Rect> {
        self.has_moved.then(|| {
            Rect::new(
                self.from.0.min(self.to.0),
                self.from.1.min(self.to.1),
                (self.from.0 - self.to.0).abs(),
                (self.from.1 - self.to.1).abs(),
            )
        })
    }
}

impl<A: App> Face<A> {
    pub fn holds(&mut self, held: Modifiers) {
        self.keys_held = held.without_locks();
    }

    pub fn is_told_what_is_held(&mut self, held: Modifiers, now: Instant) {
        self.holds(held);
        self.tell_the_app(Input::Held(held), now);
    }

    fn list(&self, who: u64) -> Option<Listed<A::Message>> {
        match self.page.of(who)?.deed.clone() {
            Deed::Picks(listed) => Some(listed),
            _ => None,
        }
    }

    fn pick(&mut self, list: u64, pick: Pick, now: Instant) {
        if let Some(listed) = self.list(list) {
            self.say((listed.picks.said)(pick), now);
        }
    }

    pub(super) fn is_grabbed(
        &self,
        list: u64,
        (grabs, name): (Option<Rect>, Option<Rect>),
        (x, y): (f32, f32),
    ) -> bool {
        let Some(grabs) = grabs else {
            return true;
        };
        let can_be_carried = self
            .list(list)
            .is_some_and(|listed| listed.picks.gives.is_some());

        if can_be_carried {
            grabs.holds(x, y)
        } else {
            name.is_none_or(|name| x < name.right())
        }
    }

    pub(super) fn has_left(&self, from: (f32, f32), to: (f32, f32)) -> bool {
        (to.0 - from.0).hypot(to.1 - from.1) > self.measure_for_the_page().of(MOVES_AFTER)
    }

    pub(super) fn press_an_item(
        &mut self,
        (who, list, at): (u64, u64, usize),
        button: PointerButton,
        (place, grabbed): ((f32, f32), bool),
        is_again: bool,
        now: Instant,
    ) {
        let Some(listed) = self.list(list) else {
            return;
        };
        let is_chosen = listed.picks.chosen.holds(at);

        let is_carried = grabbed || is_chosen && listed.picks.gives.is_some();

        self.focused = Some(list);

        match button {
            PointerButton::Left if is_again => self.pick(list, Pick::Open(at), now),

            PointerButton::Left if !is_carried || adds(self.keys_held) => {
                self.begin_a_band(list, &listed, place, Some(at));
            }

            PointerButton::Left => {
                self.holding = Some(Holding::Item {
                    list,
                    at,
                    from: place,
                });

                if !is_chosen {
                    self.pick(list, Pick::Only(at), now);
                }
            }

            PointerButton::Middle => self.pick(list, Pick::OpenElsewhere(at), now),

            PointerButton::Right => {
                if !is_chosen {
                    self.pick(list, Pick::Only(at), now);
                    self.settle(now);
                }

                self.open_the_menu(who, place, false);
            }

            _ => {}
        }
    }

    pub(super) fn press_a_list(
        &mut self,
        list: u64,
        button: PointerButton,
        place: (f32, f32),
        now: Instant,
    ) {
        let Some(listed) = self.list(list) else {
            return;
        };

        self.focused = Some(list);

        if !adds(self.keys_held) {
            self.pick(list, Pick::Nothing, now);
        }

        match button {
            PointerButton::Left => self.begin_a_band(list, &listed, place, None),

            PointerButton::Right => {
                self.settle(now);
                self.open_the_menu(list, place, false);
            }

            _ => {}
        }
    }

    fn begin_a_band(
        &mut self,
        list: u64,
        listed: &Listed<A::Message>,
        place: (f32, f32),
        pressed: Option<usize>,
    ) {
        let from = (place.0 - listed.rect.x, place.1 - listed.rect.y);

        self.holding = Some(Holding::Band(Band {
            list,
            from,
            to: from,
            held: self.keys_held,
            has_moved: false,
            pressed,
        }));
    }

    fn click_an_item(&mut self, (list, at): (u64, usize), held: Modifiers, now: Instant) {
        let pick = match (held.has(Modifiers::CONTROL), held.has(Modifiers::SHIFT)) {
            (true, true) => Pick::AlsoUpTo(at),
            (true, false) => Pick::Also(at),
            (false, true) => Pick::UpTo(at),
            (false, false) => Pick::Only(at),
        };

        self.pick(list, pick, now);
    }

    pub(super) fn let_go_of_a_band(&mut self, band: Band, now: Instant) {
        self.edge_due = None;

        if let Some(at) = band.pressed.filter(|_| !band.has_moved) {
            self.click_an_item((band.list, at), band.held, now);
        }
    }

    pub(super) fn may_name_what_is_pressed(&mut self, (list, at): (u64, usize), now: Instant) {
        const ACTIVE_FOR: Duration = Duration::from_millis(300);

        let is_alone = self.list(list).is_some_and(|listed| {
            listed.picks.chosen.count() == 1 && listed.picks.chosen.holds(at)
        });
        let has_been_active = self.extent.states.is_active
            && self
                .active_since
                .is_none_or(|since| now.saturating_duration_since(since) > ACTIVE_FOR);

        if is_alone && has_been_active && self.keys_held == Modifiers::NONE {
            self.names_next = Some(NamesNext {
                list,
                at,
                due: None,
            });
        }
    }

    pub(super) fn name_what_was_pressed_slowly(&mut self, now: Instant) {
        let Some(NamesNext { list, at, .. }) = self
            .names_next
            .take_if(|next| next.due.is_some_and(|due| due <= now))
        else {
            return;
        };

        self.pick(list, Pick::Name(at), now);
    }

    pub(super) fn let_go_of_an_item(&mut self, list: u64, at: usize, now: Instant) {
        if let Some(next) = &mut self.names_next {
            next.due = Some(now + Duration::from_millis(AGAIN_WITHIN.into()));
        }

        let is_one_of_several = self
            .list(list)
            .is_some_and(|listed| listed.picks.chosen.count() > 1);

        if is_one_of_several {
            self.pick(list, Pick::Only(at), now);
        }
    }

    pub(super) fn stretch(&mut self, band: Band, (x, y): (f32, f32), now: Instant) {
        let Some(listed) = self.list(band.list) else {
            return;
        };
        let to = (x - listed.rect.x, y - listed.rect.y);
        let has_moved = band.has_moved || self.has_left(band.from, to);

        let band = Band {
            to,
            has_moved,
            ..band
        };
        let pulled = has_moved && self.pull_of_the_edge(band.list, y) != 0.0;

        self.holding = Some(Holding::Band(band));
        self.edge_due = pulled.then(|| self.edge_due.unwrap_or(now));

        if let Some(shown) = band.shown() {
            let items = listed.within(shown.moved(listed.rect.x, listed.rect.y));
            let keeps = band.keeps();

            self.pick(band.list, Pick::Within { items, keeps }, now);
        }
    }

    pub(super) fn view_of_a_list(&self, list: u64) -> Rect {
        self.page
            .region_of(list)
            .map_or(self.page.view, |region| region.view)
    }

    pub(super) fn pull_of_the_edge(&self, list: u64, y: f32) -> f32 {
        const NEAR_THE_EDGE: f32 = 20.0;
        const MOST: f32 = 120.0;

        let view = self.view_of_a_list(list);
        let near = self.measure_for_the_page().of(NEAR_THE_EDGE);
        let most = self.measure_for_the_page().of(MOST);

        let above = (y - view.y - near).min(0.0);
        let below = (y - view.bottom() + near).max(0.0);

        (above + below).clamp(-most, most)
    }

    pub(super) fn scroll_at_the_edge(&mut self, now: Instant) {
        const EVERY: Duration = Duration::from_millis(16);
        const PART_OF_THE_PULL: f32 = 0.5;

        if self.edge_due.is_none_or(|due| due > now) {
            return;
        }

        self.edge_due = None;

        let Some((x, y)) = self.pointed else {
            return;
        };
        let list = match self.holding {
            Some(Holding::Band(band)) => band.list,

            Some(Holding::Shuffled {
                who,
                has_moved: true,
                ..
            }) => who,

            _ => return,
        };

        let pull = self.pull_of_the_edge(list, y);
        let by = (pull * PART_OF_THE_PULL).abs().ceil().copysign(pull);

        if by != 0.0 && self.scroll_a_list(list, by) {
            self.is_stale = true;
            self.settle(now);

            match self.holding {
                Some(Holding::Band(band)) => self.stretch(band, (x, y), now),
                _ => self.shuffle((x, y), now),
            }

            self.edge_due = Some(now + EVERY);
        }
    }

    pub(super) fn keeps_what_is_under_the_pointer(&mut self) -> bool {
        let mut has_scrolled = false;

        for (list, listed) in self.page.lists() {
            let Some(region) = self.page.region_of(list) else {
                continue;
            };
            let now = Laid {
                rect: listed.rect,
                columns: listed.columns,
                step: listed.step,
                count: listed.count,
                album: listed.album.clone(),
            };

            let Some(before) = self.laid.insert(region.key.clone(), now.clone()) else {
                continue;
            };
            let is_another_album = match (&before.album, &now.album) {
                (Some(before), Some(now)) => !Rc::ptr_eq(before, now) && before != now,
                (before, now) => before.is_some() != now.is_some(),
            };

            let is_laid_anew =
                before.step != now.step || before.columns != now.columns || is_another_album;
            let is_at_the_top = region.scrolled == 0.0;

            if is_at_the_top || !is_laid_anew || before.count != now.count {
                continue;
            }

            let then = Listed {
                rect: before.rect,
                columns: before.columns,
                step: before.step,
                album: before.album,
                ..listed.clone()
            };
            let point = self
                .pointed
                .filter(|(x, y)| region.view.holds(*x, *y))
                .unwrap_or((region.view.x + 1.0, region.view.y.max(before.rect.y) + 1.0));

            let Some(at) = then.nearest_to(point) else {
                continue;
            };
            let (lay, lies) = (then.rect_of(at), listed.rect_of(at));

            let (tall_then, tall_now) = if listed.album.is_some() {
                (lay.height, lies.height)
            } else {
                (then.step.1, listed.step.1)
            };
            let share = ((point.1 - lay.y) / tall_then).clamp(0.0, 1.0);

            let wanted = lies.y + share * tall_now;
            let scrolled = (region.scrolled + wanted - point.1)
                .round()
                .clamp(0.0, region.most);

            if scrolled != region.scrolled {
                self.regions.insert(region.key.clone(), scrolled);
                has_scrolled = true;
            }
        }

        has_scrolled
    }

    fn scroll_a_list(&mut self, list: u64, by: f32) -> bool {
        if let Some(region) = self.page.region_of(list) {
            let scrolled = (region.scrolled + by).clamp(0.0, region.most);
            let has_room = scrolled != region.scrolled;

            self.regions.insert(region.key.clone(), scrolled);
            has_room
        } else {
            let before = self.scrolled;

            self.scrolled = (self.scrolled + by).clamp(0.0, self.page.most);
            self.scrolled != before
        }
    }

    pub(super) fn walk_through_a_list(&mut self, event: &KeyEvent, now: Instant) -> bool {
        const FAR: isize = isize::MAX / 4096;

        let has_the_keys = |who: &u64| {
            self.list(*who)
                .is_none_or(|listed| listed.picks.has_the_keys)
        };

        let list = if self.is_typing_in_a_field() {
            self.page.list_with_the_keys()
        } else {
            self.focused
                .filter(has_the_keys)
                .or_else(|| self.page.list_with_the_keys())
        };
        let Some((list, listed)) = list.and_then(|list| Some((list, self.list(list)?))) else {
            return false;
        };
        let held = event.modifiers.without_locks();
        let stands_at = listed.picks.chosen.stands_at();
        let opens = event.key == Key::Enter;

        if self.walk_through_a_tree(list, &listed, event, now) {
            return true;
        }

        let rows_in_view = self.view_of_a_list(list).height / listed.step.1.max(1.0);
        let a_page = (rows_in_view.floor() as isize - 1).max(1);

        let next = match event.key {
            Key::Left => listed.beside(-1, 0),
            Key::Right => listed.beside(1, 0),
            Key::Up => listed.beside(0, -1),
            Key::Down => listed.beside(0, 1),
            Key::PageUp => listed.beside(0, -a_page),
            Key::PageDown => listed.beside(0, a_page),
            Key::Home => listed.beside(-FAR, 0),
            Key::End => listed.beside(FAR, 0),
            _ => None,
        };

        let pick = match (next, held) {
            (Some(next), Modifiers::NONE) => Pick::Only(next),
            (Some(next), Modifiers::SHIFT) => Pick::UpTo(next),
            (Some(next), Modifiers::CONTROL) => Pick::Stand(next),

            (Some(next), held) if held == Modifiers::CONTROL | Modifiers::SHIFT => {
                Pick::AlsoUpTo(next)
            }

            (Some(_), _) => return false,

            (None, Modifiers::NONE) if opens => match stands_at {
                Some(at) => Pick::Open(at),
                None => return false,
            },

            (None, Modifiers::CONTROL) if event.key == Key::Letter('a') => Pick::All,
            (None, Modifiers::CONTROL) if event.key == Key::Letter(' ') => match stands_at {
                Some(at) => Pick::Also(at),
                None => return false,
            },
            (None, Modifiers::NONE) if event.key == Key::Escape => Pick::Nothing,
            (None, Modifiers::NONE) if event.key == Key::Backspace => Pick::Out,

            (None, Modifiers::NONE) if event.key == Key::Menu => {
                self.open_a_menu_in_a_list(list, &listed);
                return true;
            }

            (None, Modifiers::NONE | Modifiers::SHIFT) => match event.text.chars().next() {
                Some(letter) if !letter.is_control() => Pick::Letter(letter),
                _ => return false,
            },

            _ => return false,
        };

        self.focused = Some(list);
        self.is_led_by_keys = true;
        self.pick(list, pick, now);
        true
    }

    fn walk_through_a_tree(
        &mut self,
        list: u64,
        listed: &Listed<A::Message>,
        event: &KeyEvent,
        now: Instant,
    ) -> bool {
        let chosen = &listed.picks.chosen;
        let Some(at) = chosen
            .stands_at()
            .filter(|_| event.modifiers.without_locks() == Modifiers::NONE)
        else {
            return false;
        };
        let Some(branch) = listed.branch(at) else {
            return false;
        };

        let said = match (event.key, branch.unfolds) {
            (Key::Right, Some((false, unfolds))) | (Key::Left, Some((true, unfolds))) => {
                Some(unfolds)
            }

            (Key::Right, unfolds) => {
                let child = at + 1;
                let is_unfolded = unfolds.is_some();

                (is_unfolded
                    && listed
                        .branch(child)
                        .is_some_and(|next| next.depth > branch.depth))
                .then(|| (listed.picks.said)(Pick::Only(child)))
            }

            (Key::Left, _) => branch
                .parent
                .map(|parent| (listed.picks.said)(Pick::Only(parent))),

            (Key::Letter(' '), _) => match branch.tick {
                Some((_, ticks)) => Some(ticks),
                None => return false,
            },

            _ => return false,
        };

        self.focused = Some(list);
        self.is_led_by_keys = true;

        if let Some(said) = said {
            self.say(said, now);
        }

        true
    }

    fn open_a_menu_in_a_list(&mut self, list: u64, listed: &Listed<A::Message>) {
        let chosen = &listed.picks.chosen;
        let item = chosen
            .stands_at()
            .filter(|at| chosen.holds(*at))
            .and_then(|at| {
                let who = self.page.item_of(list, at)?;

                Some((who, listed.rect_of(at)))
            });
        let aside = self.measure_for_the_page().of(20.0);

        match item {
            Some((who, rect)) => {
                self.open_the_menu(who, (rect.x + aside, rect.y + rect.height / 2.0), true);
            }

            None => {
                self.open_the_menu(list, (listed.rect.x + aside, listed.rect.y + aside), true);
            }
        }
    }

    pub(super) fn shows_where_it_stands(&mut self) -> bool {
        const MARGIN: f32 = 6.0;

        let mut has_scrolled = false;

        for (list, listed) in self.page.lists() {
            let stands_at = listed.picks.chosen.stands_at();
            let before = self.stood.insert(list, stands_at);
            let Some(at) = stands_at.filter(|_| before.is_none_or(|before| before != stands_at))
            else {
                continue;
            };

            if matches!(self.holding, Some(Holding::Band(_))) {
                continue;
            }

            let scrolled = self.page.scrolled_to(
                list,
                listed.rect_of(at),
                self.measure_for_the_page().of(MARGIN),
            );

            match self.page.region_of(list) {
                Some(region) if region.scrolled != scrolled => {
                    self.regions.insert(region.key.clone(), scrolled);
                    has_scrolled = true;
                }

                None if self.scrolled != scrolled => {
                    self.scrolled = scrolled;
                    has_scrolled = true;
                }

                _ => {}
            }
        }

        has_scrolled
    }
}

const fn adds(held: Modifiers) -> bool {
    held.has(Modifiers::CONTROL) || held.has(Modifiers::SHIFT)
}
