use std::time::Instant;

use vde_wayland::PointerButton;
use vde_widgets::{Rect, TabId};

use super::{Face, Holding};
use crate::{
    app::{App, TabAsked},
    page::who_of_an_area,
};

pub fn key_of_a_tab_at_the_side(tab: TabId) -> String {
    format!("tab {} at the side", tab.number())
}

impl<A: App> Face<A> {
    fn tabs_at_the_side(&self) -> Vec<(TabId, Rect)> {
        let Some(tabs) = self
            .app
            .tabs()
            .filter(|_| self.app.has_its_tabs_at_the_side())
        else {
            return Vec::new();
        };

        tabs.open()
            .iter()
            .filter_map(|tab| {
                let who = who_of_an_area(&key_of_a_tab_at_the_side(tab.id));

                Some((tab.id, self.page.of(who)?.rect))
            })
            .collect()
    }

    pub(super) fn rect_of_a_tab_at_the_side(&self, tab: TabId) -> Option<Rect> {
        self.tabs_at_the_side()
            .into_iter()
            .find(|(known, _)| *known == tab)
            .map(|(_, rect)| rect)
    }

    pub(super) fn presses_a_tab_at_the_side(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        now: Instant,
    ) -> bool {
        if self.over.is_some() {
            return false;
        }

        let Some(under) = self.page.at(x, y).map(|target| target.who) else {
            return false;
        };
        let Some((tab, rect)) = self
            .tabs_at_the_side()
            .into_iter()
            .find(|(tab, _)| who_of_an_area(&key_of_a_tab_at_the_side(*tab)) == under)
        else {
            return false;
        };

        match button {
            PointerButton::Left => {
                self.holding = Some(Holding::Tab {
                    tab,
                    from: x,
                    aside: x - rect.x,
                    has_moved: false,
                });
                self.ask_for_a_tab(TabAsked::Focus(tab), now);
            }

            PointerButton::Right => self.offer_about_a_tab(tab, (x, y), false),
            PointerButton::Middle => self.ask_for_a_tab(TabAsked::Close(tab), now),
            PointerButton::Back | PointerButton::Forward => return false,
        }

        true
    }

    pub(super) fn carries_a_tab_along_the_side(&mut self, tab: TabId, y: f32, now: Instant) {
        let all = self.tabs_at_the_side();
        let stands = all.iter().position(|(known, _)| *known == tab);

        let over = all
            .iter()
            .position(|(_, rect)| y >= rect.y && y < rect.bottom());

        if let Some((stands, over)) = stands.zip(over)
            && stands != over
        {
            let middle = all[over].1.y + all[over].1.height / 2.0;
            let is_past = if over > stands {
                y > middle
            } else {
                y < middle
            };

            if is_past {
                self.ask_for_a_tab(TabAsked::Move(tab, over), now);
            }
        }
    }

    pub(super) fn is_far_from_the_side(&self, rect: Rect, x: f32) -> bool {
        const AWAY: f32 = 48.0;

        x > rect.right() + self.measure.of(AWAY)
    }

    pub(super) fn place_along_the_side(&self, (x, y): (f32, f32)) -> Option<(usize, f32)> {
        let all = self.tabs_at_the_side();
        let (_, first) = all.first()?;

        if x > first.right() || y < first.y {
            return None;
        }

        let place = all
            .iter()
            .position(|(_, rect)| y < rect.y + rect.height / 2.0)
            .unwrap_or(all.len());

        Some((place, first.x))
    }
}
