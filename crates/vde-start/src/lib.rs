mod chosen;
mod names;
mod pages;
mod side;
mod words;

use std::rc::Rc;

use vde_config::{Start, StartPage, StartPart};
use vde_core::Picture;
use vde_toolkit::{
    Element, Menus, Shuffle, Turned,
    launched::{Launched, Leafed, Placed},
};

pub use self::{
    chosen::Chosen,
    names::{
        icon_of, icon_of_a_button, icon_of_a_page, icon_of_a_part, icon_of_a_place, name_of,
        name_of_a_button, name_of_a_page, name_of_a_part, name_of_a_place,
    },
    pages::{found, nothing_called_so},
    side::{Kind, kinds},
};

pub const WITHOUT_A_SIDEBAR: u32 = 196;
pub const PAGES: &str = "pages of the start menu";
pub const PARTS: &str = "parts of the start menu";
pub const PLACES: &str = "folders of the start menu";
pub const BUTTONS: &str = "buttons of the start menu";
pub const PINNED: &str = "pinned apps of the start menu";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub day: String,
    pub about: String,
    pub told: String,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Of(Chosen),
    Found(String),
    File(usize),
    ClearsTheFiles,
    Anywhere,
}

#[derive(Clone)]
pub struct Hand<M> {
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
    pub carried: Option<Turned<M, Shuffle>>,
    pub is_chosen: bool,
}

pub type Hands<M> = Rc<dyn Fn(&Item) -> Hand<M>>;

pub struct Menu<'a, M> {
    pub start: &'a Start,
    pub page: StartPage,
    pub pinned: Vec<App>,
    pub most_used: Vec<App>,
    pub all: Rc<[App]>,
    pub files: &'a [File],
    pub share: f32,
    pub can_leave: bool,
    pub search: Element<M>,
    pub power: Element<M>,
    pub hands: Hands<M>,
}

impl<M> Default for Hand<M> {
    fn default() -> Self {
        Self {
            means: None,
            menu: None,
            carried: None,
            is_chosen: false,
        }
    }
}

impl<M: Clone + 'static> Menu<'_, M> {
    pub fn view(&self) -> Element<M> {
        let (side, page) = (self.pages_and_folders(), self.page_shown());

        self.with(side, page)
    }

    pub fn with(&self, side: Element<M>, page: Element<M>) -> Element<M> {
        if self.start.has_a_sidebar {
            Launched::Leafed(Leafed {
                side: self.side(side),
                page,
                menu: self.hand(&Item::Anywhere).menu,
            })
            .into()
        } else {
            self.without_a_sidebar(page)
        }
    }

    fn hand(&self, item: &Item) -> Hand<M> {
        (self.hands)(item)
    }

    fn placed(
        &self,
        chosen: &Chosen,
        group: &'static str,
        is_in_a_grid: bool,
        inner: impl FnOnce(Hand<M>) -> Element<M>,
    ) -> Element<M> {
        let hand = self.hand(&Item::Of(chosen.clone()));

        Placed {
            key: chosen.to_string(),
            name: name_of(chosen),
            group,
            is_in_a_grid,
            can_leave: self.can_leave,
            is_chosen: hand.is_chosen,
            carried: hand.carried.clone(),
            menu: None,
            inner: inner(hand),
        }
        .into()
    }

    fn placed_part(&self, part: StartPart, name: Element<M>) -> Element<M> {
        let chosen = Chosen::Part(part);
        let hand = self.hand(&Item::Of(chosen.clone()));

        let (inner, menu) = match hand.means {
            Some(means) => (pages::pressed_name(part, name, means), None),
            None => (name, hand.menu),
        };

        Placed {
            key: chosen.to_string(),
            name: name_of_a_part(part).to_owned(),
            group: PARTS,
            is_in_a_grid: false,
            can_leave: self.can_leave,
            is_chosen: hand.is_chosen,
            carried: hand.carried,
            menu,
            inner,
        }
        .into()
    }
}

pub fn width_of(start: &Start) -> f32 {
    let wide = start.size().0;

    if start.has_a_sidebar {
        wide as f32
    } else {
        wide.saturating_sub(WITHOUT_A_SIDEBAR)
            .max(Start::SMALLEST - WITHOUT_A_SIDEBAR) as f32
    }
}

pub fn put<T: PartialEq + Clone>(all: &mut Vec<T>, what: &T, shuffle: Shuffle) {
    match shuffle {
        Shuffle::LetGo => {}
        Shuffle::Away => all.retain(|known| known != what),

        Shuffle::To(place) => {
            all.retain(|known| known != what);
            all.insert(place.min(all.len()), what.clone());
        }
    }
}

pub fn is_there(start: &Start, chosen: &Chosen) -> bool {
    match chosen {
        Chosen::Page(page) => start.pages.contains(page),
        Chosen::Part(part) => start.parts.contains(part),
        Chosen::Place(place) => start.places.contains(place),

        Chosen::Button(button) => {
            *button == vde_config::StartButton::Power || start.buttons.contains(button)
        }

        Chosen::App(app) => start.pinned.contains(app),
    }
}

pub fn carry(start: &mut Start, chosen: &Chosen, shuffle: Shuffle) {
    match chosen {
        Chosen::Page(page) => put(&mut start.pages, page, shuffle),
        Chosen::Part(part) => put(&mut start.parts, part, shuffle),
        Chosen::Place(place) => put(&mut start.places, place, shuffle),
        Chosen::App(app) => put(&mut start.pinned, app, shuffle),
        Chosen::Button(vde_config::StartButton::Power) => {}

        Chosen::Button(button) => {
            let mut others: Vec<_> = start.shown_buttons().collect();

            put(&mut others, button, shuffle);
            start.buttons = std::iter::once(vde_config::StartButton::Power)
                .chain(others)
                .collect();
        }
    }
}

pub fn place_of(start: &Start, chosen: &Chosen) -> Option<(usize, usize)> {
    fn at<T: PartialEq>(all: &[T], one: &T) -> Option<(usize, usize)> {
        Some((all.iter().position(|known| known == one)?, all.len()))
    }

    match chosen {
        Chosen::Page(page) => at(&start.pages, page),
        Chosen::Part(part) => at(&start.parts, part),
        Chosen::Place(place) => at(&start.places, place),
        Chosen::Button(button) => at(&start.shown_buttons().collect::<Vec<_>>(), button),
        Chosen::App(app) => at(&start.pinned, app),
    }
}

pub fn bring(start: &mut Start, chosen: &Chosen) {
    fn usual<T: PartialEq>(all: &[T], there: &[T], what: &T) -> usize {
        all.iter()
            .take_while(|one| *one != what)
            .filter(|one| there.contains(one))
            .count()
    }

    let place = match chosen {
        Chosen::Page(page) => usual(&StartPage::ALL, &start.pages, page),
        Chosen::Part(part) => usual(&StartPart::ALL, &start.parts, part),
        Chosen::Place(_) | Chosen::Button(_) | Chosen::App(_) => usize::MAX,
    };

    carry(start, chosen, Shuffle::To(place));
}

pub fn leads_with(start: &Start) -> StartPart {
    start
        .shown_parts()
        .first()
        .copied()
        .unwrap_or(StartPart::Pinned)
}

#[cfg(test)]
mod tests {
    use vde_config::{Start, StartButton, StartPage, StartPlace};
    use vde_toolkit::Shuffle;

    use super::{Chosen, carry, is_there, place_of};

    #[test]
    fn what_is_carried_lands_where_it_is_let_go_and_what_is_taken_off_is_gone() {
        let mut start = Start::default();
        let documents = Chosen::Place(StartPlace::Documents);

        carry(&mut start, &documents, Shuffle::To(0));

        assert_eq!(place_of(&start, &documents), Some((0, 3)));

        carry(&mut start, &documents, Shuffle::Away);

        assert!(!is_there(&start, &documents));

        carry(&mut start, &Chosen::Page(StartPage::Pinned), Shuffle::To(9));

        assert_eq!(start.pages.last(), Some(&StartPage::Pinned));
    }

    #[test]
    fn power_is_never_moved_nor_taken_off_and_the_others_follow_it() {
        let mut start = Start::default();
        let power = Chosen::Button(StartButton::Power);

        carry(&mut start, &power, Shuffle::Away);
        carry(
            &mut start,
            &Chosen::Button(StartButton::Settings),
            Shuffle::To(0),
        );

        assert!(is_there(&start, &power));
        assert_eq!(
            start.buttons,
            [
                StartButton::Power,
                StartButton::Settings,
                StartButton::Lock,
                StartButton::LogOut
            ]
        );

        start.buttons.clear();

        assert!(is_there(&start, &power));
    }
}
