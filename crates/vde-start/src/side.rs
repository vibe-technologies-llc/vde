use vde_config::StartPage;
use vde_toolkit::{BarButton, Element, Leads, Room, Spot, Tone, launched::Launched, widgets::Icon};

use crate::{
    BUTTONS, Chosen, Hand, Item, Menu, PAGES, PLACES, icon_of_a_button, icon_of_a_page,
    icon_of_a_place, name_of_a_button, name_of_a_page, name_of_a_place, words,
};

const ROW: f32 = 32.0;
const FIELD: f32 = 34.0;
const AROUND: f32 = 8.0;
const MARK: &str = "mark of the start menu";

pub struct Kind<M> {
    pub icon: Icon,
    pub name: String,
    pub count: usize,
    pub is_chosen: bool,
    pub means: M,
}

pub fn kinds<M: Clone + 'static>(all: Vec<Kind<M>>) -> Element<M> {
    let rows = all
        .into_iter()
        .map(|kind| {
            let spot = Spot {
                is_chosen: kind.is_chosen,
                told: if kind.count == 0 {
                    String::new()
                } else {
                    kind.count.to_string()
                },
                ..Spot::of(kind.icon, kind.name, kind.means)
            };

            Element::Spot(spot).as_tall(ROW)
        })
        .collect();

    Element::with_one_mark("mark of the kinds", Element::stacked(rows))
}

impl<M: Clone + 'static> Menu<'_, M> {
    pub(crate) fn side(&self, rows: Element<M>) -> Element<M> {
        const BELOW_THE_FIELD: f32 = 8.0;

        let field = Element::with_room(
            Room {
                before: AROUND,
                after: AROUND,
                above: 10.0,
                below: BELOW_THE_FIELD,
            },
            self.search.clone().as_tall(FIELD),
        );
        let list = Element::scrolled("side of the start menu", Element::around(AROUND, 0.0, rows));
        let foot = Element::with_room(
            Room {
                before: AROUND,
                after: AROUND,
                above: AROUND,
                below: AROUND,
            },
            self.foot(),
        );

        Element::stacked(vec![field, list, foot])
    }

    pub fn pages_and_folders(&self) -> Element<M> {
        let pages = self.start.shown_pages().into_iter().map(|page| {
            self.spot(
                &Chosen::Page(page),
                PAGES,
                icon_of_a_page(page),
                name_of_a_page(page).to_owned(),
                page == self.page,
            )
        });
        let places: Vec<Element<M>> = self
            .start
            .places
            .iter()
            .filter(|place| {
                let hand = self.hand(&Item::Of(Chosen::Place((*place).clone())));

                hand.means.is_some()
            })
            .map(|place| {
                self.spot(
                    &Chosen::Place(place.clone()),
                    PLACES,
                    icon_of_a_place(place),
                    name_of_a_place(place),
                    false,
                )
            })
            .collect();

        let heading = (!places.is_empty()).then(|| {
            Element::with_room(
                Room {
                    before: 11.0,
                    after: 11.0,
                    above: 12.0,
                    below: 2.0,
                },
                Element::label(words::folders()),
            )
        });
        let rows = pages.chain(heading).chain(places).collect();

        Element::with_one_mark(MARK, Element::stacked(rows))
    }

    fn spot(
        &self,
        chosen: &Chosen,
        group: &'static str,
        icon: Icon,
        name: String,
        is_open: bool,
    ) -> Element<M> {
        self.placed(chosen, group, false, |hand| {
            Element::Spot(Spot {
                icon,
                text: name,
                is_chosen: is_open,
                means: hand.means,
                menu: hand.menu,
                ..plain_spot()
            })
            .as_tall(ROW)
        })
    }

    fn foot(&self) -> Element<M> {
        let others = self.buttons();
        let spread = others
            .into_iter()
            .flat_map(|button| [Element::Spread, button]);

        Element::apart(
            0,
            std::iter::once(self.power.clone()).chain(spread).collect(),
        )
    }

    fn buttons(&self) -> Vec<Element<M>> {
        self.start
            .shown_buttons()
            .map(|button| {
                self.placed(&Chosen::Button(button), BUTTONS, false, |hand| {
                    sign(icon_of_a_button(button), hand, false).told(name_of_a_button(button))
                })
            })
            .collect()
    }

    pub(crate) fn without_a_sidebar(&self, page: Element<M>) -> Element<M> {
        let pages = self
            .start
            .shown_pages()
            .into_iter()
            .filter(|page| *page != StartPage::Pinned)
            .map(|page| {
                let is_open = page == self.page;
                let leads_to = if is_open { StartPage::Pinned } else { page };
                let hand = self.hand(&Item::Of(Chosen::Page(leads_to)));

                sign(icon_of_a_page(page), hand, is_open).told(name_of_a_page(page))
            });
        let row = std::iter::once(self.search.clone().as_tall(FIELD))
            .chain(pages)
            .chain(self.buttons())
            .chain([self.power.clone()])
            .collect();

        Launched::Single(Element::close(vec![
            Element::around(10.0, 10.0, Element::apart(4, row)),
            page,
        ]))
        .into()
    }
}

pub(crate) fn sign<M>(icon: Icon, hand: Hand<M>, is_chosen: bool) -> Element<M> {
    let has_a_menu_alone = hand.means.is_none();

    Element::BarButton(BarButton {
        icon: Some(icon),
        swatch: None,
        text: String::new(),
        is_chosen,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means: hand.means,
        menu: hand.menu.filter(|_| has_a_menu_alone || !is_chosen),
    })
}

fn plain_spot<M>() -> Spot<M> {
    Spot {
        icon: Icon::Blank,
        text: String::new(),
        tone: Tone::Plain,
        is_chosen: false,
        full: None,
        soon: None,
        told: String::new(),
        end: None,
        means: None,
        menu: None,
    }
}
