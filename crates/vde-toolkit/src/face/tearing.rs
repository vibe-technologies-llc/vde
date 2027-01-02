use std::{borrow::Cow, collections::HashMap, time::Instant};

use vde_core::{Chord, Key, KeyEvent, Modifiers};
use vde_widgets::{Chrome, Entry, Icon, Menu, Pane, Rect, Tab, TabId, Tabs};

use super::{Face, Meant, Over, all_by_the_app, titlebar::who_of_the_new_tab};
use crate::{
    app::{App, TabAsked},
    card::Card,
    desk::Wish,
    editor::Viewport,
    house::{InTheAir, Knock, RoomKey, Travelling},
    words,
};

const MOVES_IT_OUT: Chord = Chord::new(Modifiers::CONTROL.with(Modifiers::SHIFT), Key::Letter('m'));

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Loose {
    tab: TabId,
    place: usize,
    was_focused: bool,
    is_taken: bool,
    is_whole: bool,
    hangs_at: (i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gap {
    holder: RoomKey,
    tab: TabId,
    place: usize,
    left: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lifted {
    Card(Card),
    Window { at: (i32, i32) },
}

#[derive(Debug, Default)]
pub struct Views {
    left_at: HashMap<String, f32>,
    regions: HashMap<String, f32>,
    editors: HashMap<String, Viewport>,
}

#[derive(Debug)]
pub(crate) struct Departure {
    pub travelling: Box<Travelling>,
    pub hangs_at: Option<(i32, i32)>,
}

impl Gap {
    pub(super) const fn tab(&self) -> TabId {
        self.tab
    }
}

impl<A: App> Face<A> {
    pub(super) fn pulls_a_tab(
        &mut self,
        tab: TabId,
        (x, y): (f32, f32),
        aside: f32,
        now: Instant,
    ) -> bool {
        const SLACK: f32 = 8.0;

        if self.lodger.is_none()
            || self.dialog.is_some()
            || self.has_a_leaf()
            || !self.app.can_give_away(tab)
        {
            return false;
        }

        if let Some(rect) = self.rect_of_a_tab_at_the_side(tab) {
            let Rect { width, height, .. } = self.extent.window();

            let is_outside = x < 0.0 || y < 0.0 || x > width || y > height;
            let is_loose = is_outside || self.is_far_from_the_side(rect, x);

            if is_loose {
                self.come_loose(tab, rect, aside, now);
            }

            return is_loose;
        }

        let Some((whole, rect)) = self
            .chrome
            .as_ref()
            .and_then(|chrome| Some((chrome.whole, chrome.tab_rect(tab)?)))
        else {
            return false;
        };
        let slack = self.measure.of(SLACK);
        let window = self.extent.window();

        let is_outside =
            x < -slack || y < -slack || x > window.width + slack || y > window.height + slack;
        let away = (whole.y - y).max(y - whole.bottom());

        if !is_outside && away <= rect.height {
            return false;
        }

        self.come_loose(tab, rect, aside, now);
        true
    }

    fn come_loose(&mut self, tab: TabId, rect: Rect, aside: f32, now: Instant) {
        self.holding = None;
        self.is_stale = true;

        let factor = self.extent.factor();
        let logical = |x: f32, y: f32| ((x / factor).round() as i32, (y / factor).round() as i32);

        let Some(tabs) = self.app.tabs() else {
            return;
        };
        let (Some(place), Some(held)) = (
            tabs.open().iter().position(|open| open.id == tab),
            tabs.tab(tab),
        ) else {
            return;
        };
        let is_whole = tabs.open().len() == 1;
        let was_focused = tabs.focused().id == tab;

        let beside = tabs
            .open()
            .get(place + 1)
            .or_else(|| tabs.open().get(place.checked_sub(1)?))
            .map(|tab| tab.id);
        let first = tabs
            .open()
            .first()
            .and_then(|first| self.chrome.as_ref()?.tab_rect(first.id))
            .unwrap_or(rect);
        let card = Card {
            title: held.title().to_owned(),
            icon: self.app.icon(),
            sign: self.app.sign_of_tab(tab),
            lines: self.app.glimpse_of(tab),
            is_unsaved: held.is_unsaved,
            grab: aside / factor,
            wide: rect.width / factor,
        };
        let loose = Loose {
            tab,
            place,
            was_focused,
            is_taken: false,
            is_whole,
            hangs_at: logical(first.x + aside, rect.y + rect.height / 2.0),
        };

        if is_whole && !(self.carries_windows && self.extent.is_floating()) {
            self.wish(Wish::Move);
            return;
        }

        if let Some(lodger) = &self.lodger {
            lodger.lifts(tab, aside / factor);
        }

        self.loose = Some(loose);

        if is_whole {
            let at = logical(rect.x + aside, rect.y + rect.height / 2.0);

            self.wish(Wish::CarryATab(Lifted::Window { at }));
            return;
        }

        if let Some(beside) = beside.filter(|_| was_focused) {
            self.ask_for_a_tab(TabAsked::Focus(beside), now);
        }

        self.wish(Wish::CarryATab(Lifted::Card(card)));
    }

    pub(super) fn tabs_on_the_bar(&self) -> Option<Cow<'_, Tabs>> {
        self.strip_tabs()
            .filter(|_| !self.app.has_its_tabs_at_the_side())
    }

    pub(super) fn strip_tabs(&self) -> Option<Cow<'_, Tabs>> {
        let tabs = self.app.tabs()?;
        let lifted = self
            .loose
            .filter(|loose| !loose.is_whole)
            .map(|loose| loose.tab);

        if lifted.is_none() && self.gap.is_none() {
            return Some(Cow::Borrowed(tabs));
        }

        let mut shown = tabs.clone();

        if let Some(lifted) = lifted {
            shown.close(lifted);
        }

        if let Some(gap) = self.gap {
            shown.close(gap.tab);

            let mut awaited = Tab::of(Pane::new(String::new()));

            awaited.id = gap.tab;
            shown.insert(awaited, gap.place);
        }

        Some(Cow::Owned(shown))
    }

    pub(super) fn mark_the_gap(&self, chrome: &mut Chrome) {
        if let Some(gap) = self.gap {
            chrome.awaits(gap.tab);
        }

        if let Some((tab, left)) = self.lands {
            chrome.hold(tab, left);
        }
    }

    fn place_for_what_hangs(
        &self,
        InTheAir { tab, grab, .. }: InTheAir,
        (x, y): (f32, f32),
    ) -> Option<(usize, f32)> {
        const BELOW: f32 = 8.0;

        if self.dialog.is_some() || self.has_a_leaf() || self.app.tabs().is_none() {
            return None;
        }

        if self.app.has_its_tabs_at_the_side() {
            return self.place_along_the_side((x, y));
        }

        let chrome = self.chrome.as_ref()?;
        let strip = Rect {
            height: chrome.whole.height + self.measure.of(BELOW),
            ..chrome.whole
        };

        if !strip.holds(x, y) {
            return None;
        }

        let left = x - grab * self.extent.factor();

        Some((chrome.place_for(tab, left), left))
    }

    pub fn tab_hangs(&mut self, at: Option<(f64, f64)>, now: Instant) -> bool {
        self.settle(now);

        let in_the_air = self.lodger.as_ref().and_then(|lodger| lodger.in_the_air());
        let pointed = at.map(|(x, y)| self.within_surface(x, y));
        let gap = in_the_air.zip(pointed).and_then(|(in_the_air, pointed)| {
            let (place, left) = self.place_for_what_hangs(in_the_air, pointed)?;

            Some(Gap {
                holder: in_the_air.holder,
                tab: in_the_air.tab,
                place,
                left,
            })
        });

        if gap != self.gap {
            self.gap = gap;
            self.is_stale = true;
        }

        gap.is_some()
    }

    pub fn tab_dropped(&mut self, now: Instant) {
        let (Some(gap), Some(lodger)) = (self.gap, &self.lodger) else {
            return;
        };
        let me = lodger.key();

        if gap.holder == me {
            self.put_back(Some((gap.place, gap.left)), now);
            return;
        }

        let is_asked = lodger.house().knocks_on(
            gap.holder,
            Knock::AskedFor {
                tab: gap.tab,
                by: me,
                place: gap.place,
                left: gap.left,
            },
        );

        if is_asked.is_err() {
            self.gap = None;
            self.is_stale = true;
        }
    }

    pub fn tab_was_taken(&mut self) {
        if let Some(loose) = &mut self.loose {
            loose.is_taken = true;
        }
    }

    pub(super) fn gets_back_what_never_left(&mut self, now: Instant) {
        if self.loose.is_some_and(|loose| loose.is_taken) {
            self.put_back(None, now);
        }
    }

    pub fn tab_carried_over(&mut self, was_let_go: bool, now: Instant) {
        if let Some(lodger) = &self.lodger {
            lodger.lets_down();
        }

        let Some(loose) = self.loose.filter(|loose| !loose.is_taken) else {
            return;
        };

        if loose.is_whole {
            self.loose = None;
            return;
        }

        let travelling = was_let_go.then(|| self.leaves_with(loose.tab)).flatten();

        match travelling {
            Some(travelling) => {
                self.loose = None;
                self.departing.push(Departure {
                    travelling,
                    hangs_at: Some(loose.hangs_at),
                });
                self.is_stale = true;
            }

            None => self.put_back(None, now),
        }
    }

    pub(super) fn put_back(&mut self, at: Option<(usize, f32)>, now: Instant) {
        self.gap = None;
        self.is_stale = true;

        let Some(loose) = self.loose.take() else {
            return;
        };

        if !loose.is_whole {
            let place = at.map_or(loose.place, |(place, _)| place);

            self.ask_for_a_tab(TabAsked::Move(loose.tab, place), now);

            if loose.was_focused {
                self.ask_for_a_tab(TabAsked::Focus(loose.tab), now);
            }
        }

        self.lands = at.map(|(_, left)| (loose.tab, left));
    }

    fn views_of(&self, tab: TabId) -> Views {
        let marked = format!("{tab:?}");
        let is_of_the_tab = |key: &&String| key.contains(&marked);
        let kept = |map: &HashMap<String, f32>| {
            map.iter()
                .filter(|(key, _)| is_of_the_tab(key))
                .map(|(key, at)| (key.clone(), *at))
                .collect::<HashMap<_, _>>()
        };
        let mut left_at = kept(&self.left_at);

        if is_of_the_tab(&&self.shown) {
            left_at.insert(self.shown.clone(), self.scrolled);
        }

        Views {
            left_at,
            regions: kept(&self.regions),
            editors: self
                .editors
                .iter()
                .filter(|(key, _)| is_of_the_tab(key))
                .map(|(key, viewport)| (key.clone(), *viewport))
                .collect(),
        }
    }

    pub(crate) fn takes_the_views(&mut self, views: Views) {
        let Views {
            left_at,
            regions,
            editors,
        } = views;

        if let Some(scrolled) = left_at.get(&self.shown) {
            self.scrolled = *scrolled;
        }

        self.left_at.extend(left_at);
        self.regions.extend(regions);
        self.editors.extend(editors);
        self.is_stale = true;
    }

    fn leaves_with(&mut self, tab: TabId) -> Option<Box<Travelling>> {
        let views = self.views_of(tab);
        let parcel = self.app.tab_leaves(tab, &mut self.desk)?;

        self.take_back(Instant::now());
        Some(Box::new(Travelling { tab, parcel, views }))
    }

    fn arrives(
        &mut self,
        Travelling { tab, parcel, views }: Travelling,
        place: usize,
        left: Option<f32>,
        now: Instant,
    ) {
        let count = self.app.tabs().map_or(0, |tabs| tabs.open().len());

        self.gap = None;
        self.takes_the_views(views);
        self.app
            .tab_arrives(parcel, place.min(count), &mut self.desk);
        self.lands = left.map(|left| (tab, left));
        self.take_back(now);
    }

    pub fn hears_the_house(&mut self, now: Instant) {
        let knocks = self
            .lodger
            .as_ref()
            .map(|lodger| lodger.heard())
            .unwrap_or_default();

        for knock in knocks {
            match knock {
                Knock::AskedFor {
                    tab,
                    by,
                    place,
                    left,
                } => {
                    self.gives_to(tab, by, (place, Some(left)), now);
                }

                Knock::Arrives {
                    travelling,
                    place,
                    left,
                } => self.arrives(*travelling, place, left, now),

                Knock::IsNotGiven => {
                    self.gap = None;
                    self.is_stale = true;
                }

                Knock::ComeForward(token) => self.wish(Wish::ComeForward(token)),
            }
        }
    }

    fn gives_to(
        &mut self,
        tab: TabId,
        to: RoomKey,
        (place, left): (usize, Option<f32>),
        now: Instant,
    ) -> bool {
        let Some(house) = self.lodger.as_ref().map(|lodger| lodger.house().clone()) else {
            return false;
        };
        let is_loose = self.loose.is_some_and(|loose| loose.tab == tab);
        let is_the_last = self.app.tabs().is_some_and(|tabs| tabs.open().len() == 1);

        let Some(travelling) = self
            .app
            .can_give_away(tab)
            .then(|| self.leaves_with(tab))
            .flatten()
        else {
            let _ = house.knocks_on(to, Knock::IsNotGiven);

            if is_loose {
                self.put_back(None, now);
            }

            return false;
        };

        if is_loose {
            self.loose = None;
            self.is_stale = true;
        }

        let knock = Knock::Arrives {
            travelling,
            place,
            left,
        };

        if let Err(Knock::Arrives { travelling, .. }) = house.knocks_on(to, knock) {
            self.arrives(*travelling, place, None, now);
            return false;
        }

        if is_the_last {
            self.wish(Wish::Close);
        }

        true
    }

    pub(crate) fn departures(&mut self) -> Vec<Departure> {
        std::mem::take(&mut self.departing)
    }

    fn can_open_a_window_for(&self, tab: TabId) -> bool {
        self.lodger.is_some()
            && self.app.can_give_away(tab)
            && self
                .app
                .tabs()
                .is_some_and(|tabs| tabs.open().len() > 1 && tabs.tab(tab).is_some())
    }

    fn other_windows(&self, tab: TabId) -> Vec<(RoomKey, String)> {
        self.lodger
            .as_ref()
            .filter(|_| self.app.can_give_away(tab))
            .map(|lodger| lodger.others())
            .unwrap_or_default()
    }

    pub(super) fn moves_out(&mut self, tab: TabId) {
        if !self.can_open_a_window_for(tab) {
            return;
        }

        if let Some(travelling) = self.leaves_with(tab) {
            self.departing.push(Departure {
                travelling,
                hangs_at: None,
            });
        }
    }

    pub(super) fn moves_to(&mut self, tab: TabId, window: RoomKey, now: Instant) {
        if self.gives_to(tab, window, (usize::MAX, None), now) {
            self.wish(Wish::RaiseAnother(window));
        }
    }

    pub(super) fn moves_out_by_a_key(&mut self, event: &KeyEvent) -> bool {
        let Some(tab) = self
            .app
            .tabs()
            .map(|tabs| tabs.focused().id)
            .filter(|tab| MOVES_IT_OUT.is_struck_by(event) && self.can_open_a_window_for(*tab))
        else {
            return false;
        };

        self.moves_out(tab);
        true
    }

    pub(super) fn tab_entries(&self, tab: TabId) -> Vec<Entry<Meant<A::Message>>> {
        let entry = |icon, text: &str, chords: Vec<String>, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords,
            marked: None,
        };
        let mut entries = Vec::new();

        if self.can_open_a_window_for(tab) {
            entries.push(entry(
                Icon::Open,
                words::move_to_a_new_window(),
                vec![MOVES_IT_OUT.to_string()],
                Meant::MoveOut(tab),
            ));
        }

        if !self.other_windows(tab).is_empty() {
            entries.push(entry(
                Icon::Arrow,
                words::move_to_a_window(),
                vec![Entry::<A::Message>::LEADS_ON.to_owned()],
                Meant::ChooseAWindow(tab),
            ));
        }

        entries
    }

    pub(super) fn menu_about_a_tab(&self, tab: TabId) -> Vec<Vec<Entry<Meant<A::Message>>>> {
        let mut groups = all_by_the_app(self.app.menu_of_tab(tab));

        groups.push(self.tab_entries(tab));
        groups.retain(|group| !group.is_empty());
        groups
    }

    pub(super) fn offer_about_a_tab(&mut self, tab: TabId, at: (f32, f32), is_led_by_keys: bool) {
        let groups = self.menu_about_a_tab(tab);

        if !groups.is_empty() {
            self.open_at(groups, at, is_led_by_keys);
            self.menu_of_the_tab = Some(tab);
        }
    }

    pub(super) fn offer_about_a_new_tab(&mut self, at: (f32, f32), is_led_by_keys: bool) {
        let mut groups = all_by_the_app(self.app.menu_of_new_tab());

        groups.retain(|group| !group.is_empty());

        if !groups.is_empty() {
            self.open_at(groups, at, is_led_by_keys);
            self.menu_of = (!self.has_a_leaf()).then(who_of_the_new_tab);
        }
    }

    pub(super) fn windows_to_move_to(&self, tab: TabId) -> Vec<Entry<Meant<A::Message>>> {
        self.other_windows(tab)
            .into_iter()
            .map(|(window, title)| Entry {
                means: Meant::MoveTo(tab, window),
                icon: Icon::Window,
                text: title,
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect()
    }

    pub(super) fn open_at(
        &mut self,
        menu: Vec<Vec<Entry<Meant<A::Message>>>>,
        at: (f32, f32),
        is_led_by_keys: bool,
    ) {
        let menu = Menu::of(menu, at).map(|menu| {
            if is_led_by_keys {
                menu.led_by_keys()
            } else {
                menu
            }
        });

        if self.has_a_leaf() {
            if let Some(menu) = menu {
                self.lays_on_the_leaf(&menu);
            }

            return;
        }

        self.begin_to_rise();
        self.menu_of = None;
        self.menu_beside = None;
        self.menu_owner_at = None;
        self.menu_takes_the_keys = self.takes_the_keys_now();
        self.menu_at = Some(at);
        self.over = menu.map(Over::Menu);
    }
}

#[cfg(test)]
mod tests;
