use std::rc::Rc;

use vde_widgets::{Icon, Rect, Size};

use crate::{
    element::{
        Area, BarButton, Drawn, Element, FieldEnd, Ground, Leads, Menus, Room, Text, Tone, Typing,
        Wide,
    },
    in_a_card::ink_of,
};

pub const TALL: f32 = 48.0;
pub const AROUND: f32 = 16.0;
pub const WITHIN_A_SIDE: f32 = 10.0;
pub const BESIDE_THE_WORDS: f32 = 10.0;
pub const SEARCH: f32 = 224.0;
const BESIDE_A_SIGN: f32 = 7.0;

#[derive(Clone)]
pub struct PageHead<M> {
    pub before: Vec<Element<M>>,
    pub name: Element<M>,
    pub about: String,
    pub commands: Vec<Element<M>>,
}

#[derive(Clone)]
pub struct Search<M> {
    pub field: Typing<M>,
    pub begins: M,
    pub is_begun: bool,
    pub has_room: bool,
}

#[derive(Clone)]
pub struct Quiet<M> {
    pub key: &'static str,
    pub icon: Icon,
    pub text: String,
    pub tone: Tone,
    pub has_words: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

impl<M: Clone + 'static> PageHead<M> {
    pub fn of(name: impl Into<String>, commands: Vec<Element<M>>) -> Self {
        Self {
            before: Vec::new(),
            name: Element::Text(Text {
                text: name.into(),
                size: Size::Large,
                is_bold: true,
                ..Text::default()
            }),
            about: String::new(),
            commands,
        }
    }

    pub fn searched(mut self, search: Search<M>) -> Self {
        if search.has_room {
            self.commands.push(field_at_the_end(search.field));
        } else if search.is_begun {
            self.name = as_tall_as_a_search(search.field);
            self.about = String::new();
        } else {
            let sign = Quiet {
                has_words: false,
                ..Quiet::of(
                    "search",
                    Icon::Search,
                    search.field.unless_typed,
                    Some(search.begins),
                )
            };

            self.commands.push(sign.element());
        }

        self
    }

    pub fn element(self) -> Element<M> {
        self.element_ending(AROUND)
    }

    pub fn element_ending(self, before_the_edge: f32) -> Element<M> {
        const ABOVE: f32 = 6.0;

        let about = (!self.about.is_empty()).then(|| {
            Element::Text(Text {
                text: self.about,
                size: Size::Plain,
                tone: Tone::Faint,
                is_bold: false,
            })
        });
        let named = match about {
            Some(about) => Element::apart(
                12,
                vec![self.name, Area::of("about-the-page", about).into()],
            ),
            None => self.name,
        };

        let beside_the_edge = if self.before.is_empty() {
            AROUND
        } else {
            AROUND - BESIDE_A_SIGN
        };
        let named = self
            .before
            .into_iter()
            .chain([Area::of("name-of-the-page", named).into()])
            .collect();
        let row = std::iter::once(Element::apart(10, named))
            .chain(self.commands)
            .collect();

        let head = Area {
            around: (0.0, 0.0),
            least: TALL - ABOVE,
            ..Area::of(
                "head-of-the-page",
                Element::with_room(
                    Room {
                        before: beside_the_edge,
                        after: before_the_edge - BESIDE_THE_WORDS,
                        ..Room::default()
                    },
                    Element::apart(2, row),
                ),
            )
        };

        Element::with_room(
            Room {
                above: ABOVE,
                ..Room::default()
            },
            head.into(),
        )
    }
}

impl<M: Clone + 'static> Quiet<M> {
    pub fn of(key: &'static str, icon: Icon, text: impl Into<String>, means: Option<M>) -> Self {
        Self {
            key,
            icon,
            text: text.into(),
            tone: Tone::Plain,
            has_words: true,
            means,
            menu: None,
        }
    }

    pub fn element(self) -> Element<M> {
        const LEAST: f32 = 28.0;

        if self.menu.is_some() {
            return Element::BarButton(BarButton {
                icon: Some(self.icon),
                swatch: None,
                text: if self.has_words {
                    self.text.clone()
                } else {
                    String::new()
                },
                is_chosen: false,
                is_main: false,
                is_small: false,
                leads: Leads::Nowhere,
                means: None,
                menu: self.menu,
            })
            .told(self.text);
        }

        let is_off = self.means.is_none();
        let mut inner = vec![sign(self.icon, self.tone)];

        if self.has_words {
            inner.push(Element::toned(self.text.clone(), self.tone));
        }

        let beside = if self.has_words {
            BESIDE_THE_WORDS
        } else {
            BESIDE_A_SIGN
        };

        let element = Element::from(Area {
            wide: Wide::Snug,
            around: (beside, 4.0),
            least: LEAST,
            means: self.means,
            told: (!self.has_words).then_some(self.text),
            ..Area::of(format!("quiet:{}", self.key), Element::apart(8, inner))
        });

        if is_off { element.off() } else { element }
    }
}

fn as_tall_as_a_search<M: Clone + 'static>(field: Typing<M>) -> Element<M> {
    const TALL: f32 = 34.0;

    let is_empty = field.text.is_empty();
    let clears = (field.typed)(String::new());
    let field = Element::Typing(field);

    Element::as_tall_as(
        TALL,
        if is_empty {
            field
        } else {
            field.ended(FieldEnd::Clears(clears))
        },
    )
}

fn field_at_the_end<M: Clone + 'static>(field: Typing<M>) -> Element<M> {
    const BEFORE: f32 = 8.0;

    Element::with_room(
        Room {
            before: BEFORE,
            after: BESIDE_THE_WORDS,
            ..Room::default()
        },
        Area {
            wide: Wide::Fixed(SEARCH - BEFORE - BESIDE_THE_WORDS),
            ..Area::of("search-of-the-page", as_tall_as_a_search(field))
        }
        .into(),
    )
}

pub fn parting<M>() -> Element<M> {
    const LONG: f32 = 18.0;
    const WIDE: f32 = 13.0;

    Element::Drawn(Drawn {
        wide: Some(WIDE),
        tall: LONG,
        draw: Rc::new(|rect, on| {
            let (line, thin) = (on.wear.line, on.thin());

            on.fill(
                Rect {
                    x: (rect.x + (rect.width - thin) / 2.0).round(),
                    width: thin,
                    ..rect
                },
                line,
                0.0,
            );
        }),
    })
}

pub fn side_search<M: Clone + 'static>(
    wide: f32,
    search: Typing<M>,
    inner: Element<M>,
) -> Element<M> {
    const BELOW_THE_SEARCH: f32 = 12.0;

    side(
        (wide, WITHIN_A_SIDE),
        Element::stacked(vec![
            Element::Typing(search),
            Element::gap(BELOW_THE_SEARCH),
            inner,
        ]),
    )
}

pub fn side<M: Clone + 'static>((wide, within): (f32, f32), inner: Element<M>) -> Element<M> {
    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(wide),
        around: (within, within),
        ..Area::of("side", inner)
    }
    .into()
}

fn sign<M>(sign: Icon, tone: Tone) -> Element<M> {
    const SIDE: f32 = 16.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = (ink_of(tone, on.wear), on.wear.raised);

            on.icon_within(rect, SIDE, sign, ink, behind);
        }),
    })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vde_config::Settings;
    use vde_core::Rgb;
    use vde_widgets::{Icon, Measure, Shape};

    use super::{PageHead, Quiet, parting, side_search};
    use crate::{
        App, Branch, Chosen, Desk, Element, Head, Many, Offscreen, Picks, Tone, Typing, Way,
    };

    struct Ledger {
        total: Option<&'static str>,
        chosen: Option<usize>,
    }

    impl App for Ledger {
        type Message = ();

        fn title(&self) -> String {
            "Ledger".to_owned()
        }

        fn view(&self) -> Element<()> {
            let commands = vec![
                Quiet::of("new", Icon::Plus, "New page", Some(())).element(),
                parting(),
                Quiet {
                    tone: Tone::Danger,
                    ..Quiet::of("end", Icon::Prohibited, "Tear out", None)
                }
                .element(),
            ];
            let head = |text: &str, wide, is_falling, total: Option<&str>| Head {
                text: text.to_owned(),
                wide,
                is_at_the_end: wide.is_some(),
                is_falling,
                total: total.map(str::to_owned),
                total_tone: Tone::Plain,
                inset: 0.0,
                means: (),
                resized: None,
                menu: None,
            };
            let heads = vec![
                head("Name", None, None, None),
                head("Sum", Some(90.0), Some(true), self.total),
            ];
            let rows = Many {
                count: 3,
                wide: None,
                tall: 32.0,
                is_a_table: true,
                made: Rc::new(|at| {
                    let branch = Branch {
                        name: at.to_string(),
                        depth: 0,
                        parent: None,
                        unfolds: None,
                        tick: None,
                    };

                    Element::branch(branch, vec![Element::text(format!("Row {at}"))])
                }),
                picks: Some(Picks {
                    chosen: Rc::new(self.chosen.map_or_else(Chosen::default, Chosen::only)),
                    has_the_keys: false,
                    said: Rc::new(|_| ()),
                    menu: None,
                    gives: None,
                }),
                naming: None,
                named: None,
            };
            let search = Typing {
                key: "search".to_owned(),
                text: String::new(),
                unless_typed: "Search".to_owned(),
                icon: Some(Icon::Search),
                takes_the_keys: false,
                is_wide: true,
                selects: None,
                typed: Rc::new(|_| ()),
                entered: None,
            };

            Element::Several(
                Way::Joined,
                vec![
                    side_search(200.0, search, Element::text("Places")),
                    Element::stacked(vec![
                        PageHead {
                            about: "3 rows".to_owned(),
                            ..PageHead::of("Ledger", commands)
                        }
                        .element(),
                        Element::Heads(heads),
                        Element::Many(rows),
                    ]),
                ],
            )
        }

        fn update(&mut self, (): (), _: &mut Desk<()>) {}
    }

    fn drawn(total: Option<&'static str>, chosen: Option<usize>) -> Vec<Shape> {
        Offscreen::of(
            Ledger { total, chosen },
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        )
        .shapes()
    }

    fn told_at(shapes: &[Shape], told: &str) -> Option<(f32, f32, Rgb)> {
        shapes.iter().find_map(|shape| match shape {
            Shape::Text {
                x, y, text, behind, ..
            } if text.as_str() == told => Some((*x, *y, *behind)),
            _ => None,
        })
    }

    #[test]
    fn a_total_lies_under_the_name_of_its_column_and_the_rows_make_room_for_it() {
        let (without, with) = (drawn(None, None), drawn(Some("1.3 GB"), None));
        let top_of = |shapes: &[Shape], told| told_at(shapes, told).unwrap().1;

        assert!(top_of(&with, "1.3 GB") > top_of(&with, "Sum"));
        assert!((top_of(&with, "1.3 GB") - top_of(&with, "Name")).abs() < 3.0);
        assert!(top_of(&with, "Row 0") > top_of(&without, "Row 0"));
        assert!(told_at(&without, "1.3 GB").is_none());
    }

    #[test]
    fn the_chosen_row_lies_on_a_ground_of_its_own_and_no_other_does() {
        let shapes = drawn(None, Some(1));
        let behind = |told| told_at(&shapes, told).unwrap().2;

        assert_eq!(behind("Row 0"), behind("Row 2"));
        assert_ne!(behind("Row 0"), behind("Row 1"));
    }

    #[test]
    fn the_page_is_headed_by_its_name_and_its_commands() {
        let shapes = drawn(None, None);

        for told in ["Ledger", "3 rows", "New page", "Tear out", "Search"] {
            assert!(told_at(&shapes, told).is_some(), "{told}");
        }
    }
}
