use std::rc::Rc;

use vde_core::Rgb;
use vde_toolkit::{
    Area, BarButton, Drawn, Element, Leads, Menus, Room, Slab, SlabGround, Tone, Wide,
    in_a_card::ink_of,
    widgets::{Entry, Icon, Rect},
};

pub const TOOL: (f32, f32) = (34.0, 32.0);
pub const AROUND_A_BAR: f32 = 5.0;
pub const BETWEEN_TOOLS: f32 = 2.0;

const TALL: f32 = 28.0;
const SIGN: f32 = 16.0;
const BEFORE_THE_CARET: u16 = 7;

pub struct Choice<M> {
    pub icon: Icon,
    pub text: String,
    pub chord: Option<String>,
    pub means: M,
}

pub struct Word<M> {
    pub icon: Icon,
    pub side: f32,
    pub text: String,
    pub told: String,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

impl<M> Choice<M> {
    pub fn checked(text: impl Into<String>, is_checked: bool, means: M) -> Self {
        Self {
            icon: if is_checked { Icon::Check } else { Icon::Blank },
            text: text.into(),
            chord: None,
            means,
        }
    }
}

impl<M: Clone + 'static> Word<M> {
    pub fn of(icon: Icon, text: impl Into<String>, means: Option<M>) -> Self {
        Self {
            icon,
            side: SIGN,
            text: text.into(),
            told: String::new(),
            is_chosen: false,
            means,
            menu: None,
        }
    }

    pub fn sign(icon: Icon, side: f32, told: impl Into<String>, means: Option<M>) -> Self {
        Self {
            side,
            told: told.into(),
            ..Self::of(icon, "", means)
        }
    }

    pub fn element(self) -> Element<M> {
        self.ended_with(None)
    }

    pub fn ended_with(self, end: Option<Element<M>>) -> Element<M> {
        const BESIDE_THE_WORDS: f32 = 10.0;
        const ALONE: f32 = 30.0;

        let is_off = self.means.is_none() && self.menu.is_none();
        let tone = if self.is_chosen {
            Tone::Accent
        } else {
            Tone::Plain
        };
        let name = self
            .told
            .split_once('\t')
            .map_or(self.told.as_str(), |(name, _)| name)
            .to_owned();
        let sign = sign(self.icon, self.side, tone);

        let (wide, beside, inner) = if self.text.is_empty() {
            (Wide::Fixed(ALONE), 0.0, Element::middle(sign))
        } else {
            let all = [sign, Element::toned(self.text.clone(), tone)]
                .into_iter()
                .chain(end)
                .collect();

            (Wide::Snug, BESIDE_THE_WORDS, Element::apart(8, all))
        };

        let element = Element::from(Area {
            wide,
            around: (beside, 0.0),
            least: TALL,
            is_chosen: self.is_chosen,
            means: self.means,
            menu: self.menu,
            told: (!self.told.is_empty()).then_some(self.told),
            ..Area::of(format!("{:?} {} {name}", self.icon, self.text), inner)
        });
        let element = if self.text.is_empty() {
            element.called(name)
        } else {
            element
        };

        if is_off { element.off() } else { element }
    }
}

pub fn list<M: Clone + 'static>(choices: Vec<Choice<M>>) -> Menus<M> {
    Rc::new(move || {
        vec![
            choices
                .iter()
                .map(|choice| Entry {
                    means: choice.means.clone(),
                    icon: choice.icon,
                    text: choice.text.clone(),
                    about: String::new(),
                    chords: choice.chord.iter().cloned().collect(),
                    marked: None,
                })
                .collect(),
        ]
    })
}

pub fn value<M: Clone + 'static>(
    named: (&str, &str),
    icon: Option<Icon>,
    text: impl Into<String>,
    menu: Menus<M>,
) -> Element<M> {
    let all = icon
        .map(|icon| sign(icon, SIGN, Tone::Plain))
        .into_iter()
        .chain([Element::text(text)])
        .collect();

    value_of(named, Element::apart(BEFORE_THE_CARET, all), menu)
}

pub fn value_of<M: Clone + 'static>(
    (key, told): (&str, &str),
    inner: Element<M>,
    menu: Menus<M>,
) -> Element<M> {
    const BESIDE: f32 = 8.0;
    const CARET: f32 = 10.0;

    Area {
        wide: Wide::Snug,
        around: (BESIDE, 0.0),
        least: TALL,
        menu: Some(menu),
        told: Some(told.to_owned()),
        ..Area::of(
            key,
            Element::apart(
                BEFORE_THE_CARET,
                vec![inner, sign(Icon::Down, CARET, Tone::Faint)],
            ),
        )
    }
    .into()
}

pub fn main<M>(icon: Option<Icon>, (text, keys): (&str, &str), means: Option<M>) -> Element<M> {
    Element::BarButton(BarButton {
        icon,
        swatch: None,
        text: text.to_owned(),
        is_chosen: false,
        is_main: true,
        is_small: true,
        leads: Leads::Nowhere,
        means,
        menu: None,
    })
    .told(format!("{text}\t{keys}"))
}

pub fn tool<M: Clone + 'static>(
    icon: Icon,
    (key, told): (&str, String),
    (is_chosen, leads_to_others): (bool, bool),
    means: Option<M>,
    menu: Option<Menus<M>>,
) -> Element<M> {
    const SIDE: f32 = 17.0;
    const MARK: f32 = 6.0;
    const FROM_THE_CORNER: f32 = 3.0;

    let (wide, tall) = TOOL;
    let is_off = means.is_none() && menu.is_none();
    let tone = if is_chosen { Tone::Accent } else { Tone::Plain };

    let drawn = Element::Drawn(Drawn {
        wide: Some(wide),
        tall,
        draw: Rc::new(move |rect, on| {
            let (ink, faint, behind) = (ink_of(tone, on.wear), on.wear.faint, on.wear.bar);

            on.icon_within(rect, SIDE, icon, ink, behind);

            if leads_to_others {
                let (side, away) = (on.of(MARK).round(), on.of(FROM_THE_CORNER).round());

                let mark = Rect::new(
                    rect.right() - away - side,
                    rect.bottom() - away - side,
                    side,
                    side,
                );

                on.icon(mark, Icon::CornerMark, faint, behind);
            }
        }),
    });
    let element = Element::from(Area {
        wide: Wide::Fixed(wide),
        least: tall,
        is_chosen,
        means,
        menu,
        told: Some(told),
        ..Area::of(format!("tool {key}"), drawn)
    })
    .called(key);

    if is_off { element.off() } else { element }
}

pub fn dot<M: Clone + 'static>(
    (colour, name): (Rgb, &str),
    side: f32,
    is_chosen: bool,
    means: M,
) -> Element<M> {
    const AROUND: f32 = 10.0;

    let wide = side + AROUND;

    Element::from(Area {
        wide: Wide::Fixed(wide),
        least: TALL,
        means: Some(means),
        told: Some(name.to_owned()),
        ..Area::of(
            format!("colour {name}"),
            Element::Drawn(Drawn {
                wide: Some(wide),
                tall: TALL,
                draw: Rc::new(move |rect, on| {
                    const RING: f32 = 2.0;
                    const SEEN: f32 = 0.35;
                    const GREY: Rgb = Rgb::new(128, 128, 128);

                    let side = on.of(side).round();
                    let circle = rect.centered(side, side);
                    let thin = on.thin();

                    on.fill(circle, colour, side / 2.0);
                    on.border(
                        circle,
                        vde_toolkit::widgets::mixed(colour, GREY, SEEN),
                        side / 2.0,
                        thin,
                    );

                    if is_chosen {
                        let (ring, accent) = (on.of(RING).round(), on.wear.accent_ink);
                        let around = circle.inset(-2.0 * ring);

                        on.border(around, accent, around.width / 2.0, ring);
                    }
                }),
            }),
        )
    })
    .called(name)
}

pub fn sign<M>(sign: Icon, side: f32, tone: Tone) -> Element<M> {
    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = (ink_of(tone, on.wear), on.wear.bar);

            on.icon_within(rect, side, sign, ink, behind);
        }),
    })
}

pub fn bar<M>(all: Vec<Element<M>>) -> Element<M> {
    slab_of(Element::apart(2, all))
}

pub fn rail<M>(all: Vec<Element<M>>) -> Element<M> {
    slab_of(Element::close(all))
}

fn slab_of<M>(inner: Element<M>) -> Element<M> {
    const CORNER: f32 = 11.0;

    Slab {
        ground: SlabGround::Bar,
        corner: CORNER,
        around: Room {
            before: AROUND_A_BAR,
            after: AROUND_A_BAR,
            above: AROUND_A_BAR,
            below: AROUND_A_BAR,
        },
        inner,
    }
    .into()
}

pub fn top_bar<M>(all: Vec<Element<M>>) -> Element<M> {
    const CORNER: f32 = 12.0;
    const LEAST: f32 = 46.0;

    Slab {
        ground: SlabGround::Bar,
        corner: CORNER,
        around: Room {
            before: 16.0,
            after: 8.0,
            ..Room::default()
        },
        inner: Area {
            wide: Wide::Snug,
            least: LEAST,
            ..Area::of("top bar", Element::apart(2, all))
        }
        .into(),
    }
    .into()
}

pub fn note<M>(text: &str) -> Element<M> {
    const LEAST: f32 = 30.0;
    const BESIDE: f32 = 12.0;

    tag_as_tall_as(LEAST, BESIDE, Element::text(text))
}

pub fn tag_as_tall_as<M>(least: f32, beside: f32, inner: Element<M>) -> Element<M> {
    const CORNER: f32 = 7.0;

    Slab {
        ground: SlabGround::Page,
        corner: CORNER,
        around: Room::default(),
        inner: Area {
            wide: Wide::Snug,
            around: (beside, 0.0),
            least,
            ..Area::of("tag", inner)
        }
        .into(),
    }
    .into()
}

pub fn line_across<M>() -> Element<M> {
    const TALL: f32 = 9.0;
    const LONG: f32 = 18.0;

    Element::Drawn(Drawn {
        wide: Some(TOOL.0),
        tall: TALL,
        draw: Rc::new(|rect, on| {
            let (line, thin) = (on.wear.line, on.thin());

            on.fill(rect.centered(on.of(LONG).round(), thin), line, 0.0);
        }),
    })
}
