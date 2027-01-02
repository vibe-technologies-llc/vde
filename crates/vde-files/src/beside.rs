use std::path::PathBuf;

use vde_toolkit::{Desk, widgets::TabId};
use vde_work::{Clash, Way, Work, is_a_bin};

use crate::{
    doing::Deed,
    files::{Files, Message},
    seen::{Seen, Step},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beside {
    pub side: TabId,
    pub is_in_use: bool,
}

#[derive(Clone, Debug)]
pub enum Siding {
    Turn,
    Open(PathBuf),
    TurnTo(TabId),
    TurnToTheOther,
    Close(TabId),
    Share(Option<f32>),
    Bring(Way),
}

impl Files {
    pub fn in_use(&self) -> TabId {
        let tab = self.tabs.focused().id;

        self.beside
            .get(&tab)
            .filter(|beside| beside.is_in_use)
            .map_or(tab, |beside| beside.side)
    }

    pub fn sides(&self) -> Vec<TabId> {
        let tab = self.tabs.focused().id;
        let beside = self.beside.get(&tab).map(|beside| beside.side);

        std::iter::once(tab).chain(beside).collect()
    }

    pub fn the_other(&self) -> Option<TabId> {
        let in_use = self.in_use();

        self.sides().into_iter().find(|side| *side != in_use)
    }

    fn tab_of(&self, side: TabId) -> Option<TabId> {
        self.tabs.tab(side).map(|tab| tab.id).or_else(|| {
            self.beside
                .iter()
                .find(|(_, beside)| beside.side == side)
                .map(|(tab, _)| *tab)
        })
    }

    pub fn name_the_tab_of(&mut self, side: TabId) {
        let Some(tab) = self.tab_of(side) else {
            return;
        };
        let is_named_by_it = self
            .beside
            .get(&tab)
            .is_none_or(|beside| beside.is_in_use == (beside.side == side));

        if let (true, Some(seen)) = (is_named_by_it, self.seen.get(&side)) {
            let title = self
                .shares
                .joined
                .iter()
                .find(|joined| joined.at() == seen.path())
                .map_or_else(
                    || seen.title(),
                    |joined| crate::sidebar::name_of_a_joined(self, joined),
                );

            if let Some(tab) = self.tabs.tab_mut(tab) {
                tab.rename(&title);
            }
        }
    }

    pub fn turn_to(&mut self, side: TabId) {
        let Some(tab) = self.tab_of(side).filter(|_| self.in_use() != side) else {
            return;
        };

        self.typed = None;
        self.tabs.focus(tab);

        if let Some(beside) = self.beside.get_mut(&tab) {
            beside.is_in_use = beside.side == side;
        }

        self.name_the_tab_of(side);
    }

    pub fn side(&mut self, siding: Siding, desk: &mut Desk<Message>) {
        if self.chooser.is_some() {
            return;
        }

        match siding {
            Siding::Turn => match self.the_other() {
                Some(other) => self.close_a_side(other, desk),
                None => self.open_beside(self.shown().path().to_path_buf(), desk),
            },

            Siding::Open(path) => self.open_beside(path, desk),
            Siding::TurnTo(side) => self.turn_to(side),

            Siding::TurnToTheOther => {
                if let Some(other) = self.the_other() {
                    self.turn_to(other);
                }
            }

            Siding::Close(side) => self.close_a_side(side, desk),
            Siding::Share(share) => self.share = share,
            Siding::Bring(way) => self.bring_to_the_other(way, desk),
        }
    }

    fn open_beside(&mut self, path: PathBuf, desk: &Desk<Message>) {
        self.own.step_back();

        if let Some(other) = self.the_other() {
            self.turn_to(other);
            self.go(path, desk);
            return;
        }

        self.typed = None;
        self.asked += 1;

        let side = TabId::another();
        let mut seen = Seen::at(path.clone());

        seen.ask(path, Step::Again, self.asked);
        self.seen.insert(side, seen);
        self.beside.insert(
            self.tabs.focused().id,
            Beside {
                side,
                is_in_use: true,
            },
        );
        self.name_the_tab_of(side);
        self.read(side, desk);
    }

    fn close_a_side(&mut self, side: TabId, desk: &Desk<Message>) {
        let Some(tab) = self.tab_of(side) else {
            return;
        };
        let Some(beside) = self.beside.remove(&tab) else {
            return;
        };

        self.typed = None;
        self.forget_where_it_stood(beside.side);

        if let Some(left) = self
            .seen
            .remove(&beside.side)
            .filter(|_| side != beside.side)
        {
            self.forget_where_it_stood(tab);

            let is_waiting =
                left.asked.is_some() || left.search.as_ref().is_some_and(|search| search.is_going);

            self.seen.insert(tab, left);

            if is_waiting {
                self.read_anew(tab, desk);
            } else {
                self.arrange_a_tab(tab, desk);
            }
        }

        self.name_the_tab_of(tab);
        self.watch_what_is_shown();
    }

    fn bring_to_the_other(&mut self, way: Way, desk: &mut Desk<Message>) {
        let paths = self.shown().listing.chosen_paths();
        let Some(into) = self
            .the_other()
            .and_then(|other| self.seen.get(&other))
            .map(|seen| seen.path().to_path_buf())
            .filter(|into| into != self.shown().path() && !paths.is_empty())
        else {
            return;
        };

        let work = match way {
            Way::Move if is_a_bin(&into) => Work::Bin(paths),
            _ if is_a_bin(&into) => return,
            _ => Work::Bring {
                paths,
                into,
                way,
                clash: Clash::KeepBoth,
            },
        };

        self.does(Deed::Start(work), desk);
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use vde_toolkit::{App, Pick, Stepping};
    use vde_work::Way;

    use super::Siding;
    use crate::{
        files::Message,
        moving::tests::{Scratch, Window},
        view::region_of_a_side,
    };

    #[test]
    fn a_folder_beside_goes_its_own_way_and_the_tab_is_named_by_the_one_in_use() {
        let scratch = Scratch::new("beside");
        let mut window = Window::at(scratch.0.clone());

        let first = window.files.in_use();

        window.goes(Message::Side(Siding::Turn));

        let second = window.files.in_use();

        assert_ne!(first, second);
        assert_eq!(window.files.shown().path(), scratch.0);

        window.goes(Message::Go(scratch.0.join("inner")));

        assert_eq!(window.names(), ["needle"]);
        assert_eq!(window.files.tabs.focused().title(), "inner");

        window.goes(Message::In(first, Box::new(Message::Picked(Pick::Only(1)))));

        assert_eq!(window.files.in_use(), first);
        assert_eq!(window.files.shown().listing.chosen.count(), 1);
        assert_eq!(window.files.title(), window.files.shown().title());
        assert_ne!(window.files.tabs.focused().title(), "inner");
    }

    #[test]
    fn a_side_button_goes_back_in_the_folder_it_is_pressed_over() {
        let scratch = Scratch::new("side-button");
        let mut window = Window::at(scratch.0.clone());

        let first = window.files.in_use();

        window.goes(Message::Go(scratch.0.join("inner")));
        window.goes(Message::Side(Siding::Open(scratch.0.clone())));

        assert_ne!(window.files.in_use(), first);

        let over_the_first = format!("{}and its path", region_of_a_side(first));
        let back = window
            .files
            .stepped(Stepping::Back, Some(&over_the_first))
            .unwrap();

        window.goes(back);

        assert_eq!(window.files.in_use(), first);
        assert_eq!(window.files.shown().path(), scratch.0);

        let forward = window
            .files
            .stepped(Stepping::Forward, Some("places"))
            .unwrap();

        window.goes(forward);

        assert_eq!(window.files.shown().path(), scratch.0.join("inner"));
    }

    #[test]
    fn whichever_side_is_closed_the_other_one_stays_as_it_was() {
        let scratch = Scratch::new("closed");

        for closes_the_first in [true, false] {
            let mut window = Window::at(scratch.0.clone());

            let first = window.files.in_use();

            window.goes(Message::Side(Siding::Open(scratch.0.join("inner"))));

            let closed = if closes_the_first {
                first
            } else {
                window.files.in_use()
            };

            window.goes(Message::Side(Siding::Close(closed)));

            let left = if closes_the_first {
                scratch.0.join("inner")
            } else {
                scratch.0.clone()
            };

            assert_eq!(window.files.seen.len(), 1);
            assert_eq!(window.files.in_use(), first);
            assert_eq!(window.files.shown().path(), left);
        }
    }

    #[test]
    fn a_side_closed_while_the_other_is_read_does_not_lose_what_was_read() {
        let scratch = Scratch::new("read");
        let mut window = Window::at(scratch.0.clone());

        let first = window.files.in_use();

        window.say(Message::Side(Siding::Open(scratch.0.join("inner"))));
        window.goes(Message::Side(Siding::Close(first)));

        assert_eq!(window.names(), ["needle"]);
    }

    #[test]
    fn what_is_chosen_is_brought_to_the_other_folder() {
        let scratch = Scratch::new("brought");
        let mut window = Window::at(scratch.0.clone());

        window.goes(Message::Side(Siding::Open(scratch.0.join("inner"))));
        window.say(Message::Side(Siding::TurnToTheOther));
        window.say(Message::Picked(Pick::Only(1)));

        for (way, stays) in [(Way::Copy, true), (Way::Move, false)] {
            window.say(Message::Side(Siding::Bring(way)));

            while window.files.doing.is_at_work() || !window.files.doing.looking.is_empty() {
                let message = window.desk.next_posted(Duration::from_secs(10)).unwrap();

                window.say(message);
            }

            assert!(scratch.0.join("inner/a").exists());
            assert_eq!(scratch.0.join("a").exists(), stays);

            fs::remove_file(scratch.0.join("inner/a")).unwrap();
        }
    }
}
