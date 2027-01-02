use std::rc::Rc;

use vde_core::{Picture, Rgb};
use vde_theme::Wear;
use vde_widgets::{Hop, Icon, Ink, Moving, Rect, Size, Tint};

use crate::{
    element::{Area, Drawn, Element, Ground, Menus, Pen, Room, Text, Tone, Wide, Words},
    page::ground_of_what_is_opened,
};

const SIGN: f32 = 18.0;
const SMALL_SIGN: f32 = 13.0;
const AROUND: f32 = 4.0;
const BEFORE: f32 = 12.0;
const AFTER: f32 = 10.0;

#[derive(Clone)]
pub struct CardRow<M> {
    pub key: String,
    pub least: f32,
    pub after: f32,
    pub parts: Vec<Element<M>>,
    pub named: Option<String>,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

impl<M> CardRow<M> {
    pub const ONE_LINE: f32 = 38.0;
    pub const TWO_LINES: f32 = 48.0;

    pub fn of(key: impl Into<String>, parts: Vec<Element<M>>) -> Self {
        Self {
            key: key.into(),
            least: Self::ONE_LINE,
            after: AFTER,
            parts,
            named: None,
            means: None,
            menu: None,
        }
    }

    pub fn view(self) -> Element<M> {
        const BETWEEN: u16 = 12;
        const AROUND_TWO_LINES: f32 = 5.0;

        let around = if self.least < Self::TWO_LINES {
            0.0
        } else {
            AROUND_TWO_LINES
        };
        let room = Room {
            before: BEFORE,
            after: self.after,
            above: around,
            below: around,
        };
        let row = Element::from(Area {
            least: self.least,
            means: self.means,
            menu: self.menu,
            ..Area::of(
                self.key,
                Element::with_room(room, Element::apart(BETWEEN, self.parts)),
            )
        });

        match self.named {
            Some(name) => row.called(name),
            None => row,
        }
    }
}

pub fn card<M>(key: impl Into<String>, rows: Vec<Element<M>>) -> Element<M> {
    Area {
        ground: Ground::Card,
        around: (AROUND, AROUND),
        ..Area::of(key, Element::stacked(rows))
    }
    .into()
}

pub fn opened<M>(key: impl Into<String>, parts: Vec<Element<M>>) -> Element<M> {
    Area {
        ground: Ground::Opened,
        ..Area::of(key, Element::stacked(parts))
    }
    .into()
}

pub fn setting<M>(element: Element<M>) -> Element<M> {
    let room = Room {
        before: BEFORE,
        after: AFTER,
        above: 0.0,
        below: 0.0,
    };

    Element::with_room(room, element)
}

pub fn words<M>(name: impl Into<String>, about: impl Into<String>) -> Element<M> {
    Element::Words(Words {
        name: name.into(),
        about: about.into(),
        ..Words::default()
    })
}

pub fn bold_words<M>(name: impl Into<String>, about: impl Into<String>) -> Element<M> {
    Element::Words(Words {
        name: name.into(),
        about: about.into(),
        is_bold: true,
        ..Words::default()
    })
}

pub fn small<M>(text: impl Into<String>, tone: Tone) -> Element<M> {
    Element::Text(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

pub fn sign<M>(icon: Icon, tone: Tone) -> Element<M> {
    sign_of(SIGN, icon, tone)
}

pub fn small_sign<M>(icon: Icon, tone: Tone) -> Element<M> {
    sign_of(SMALL_SIGN, icon, tone)
}

pub fn sign_of<M>(side: f32, icon: Icon, tone: Tone) -> Element<M> {
    drawn(side, move |rect, on| {
        let (ink, behind) = (ink_of(tone, on.wear), on.wear.raised);

        on.icon_within(rect, side, icon, ink, behind);
    })
}

pub fn pictured<M>(picture: Option<Picture>, instead: Icon, side: f32) -> Element<M> {
    match picture {
        Some(picture) => Element::Picture(picture, side),
        None => sign_of(side, instead, Tone::Faint),
    }
}

pub fn dot<M>(icon: Icon, is_on: bool) -> Element<M> {
    const SIDE: f32 = 36.0;
    const INSIDE: f32 = 20.0;

    drawn(SIDE, move |rect, on| {
        let wear = *on.wear;
        let (ground, ink) = if is_on {
            (wear.accent, wear.on_accent)
        } else {
            (wear.lifted, wear.faint)
        };

        on.fill(rect, ground, rect.width / 2.0);
        on.icon_within(rect, INSIDE, icon, ink, ground);
    })
}

pub fn radio<M>(is_chosen: bool) -> Element<M> {
    const SIDE: f32 = 16.0;
    const THICK: f32 = 5.0;
    const THIN: f32 = 1.5;

    drawn(SIDE, move |rect, on| {
        let wear = *on.wear;
        let round = rect.width / 2.0;

        if !is_chosen {
            on.border(rect, wear.faint, round, on.of(THIN));
            return;
        }

        let hole = rect.inset(on.of(THICK));

        on.fill(rect, wear.accent, round);
        on.fill(hole, ground_of_what_is_opened(&wear), hole.width / 2.0);
    })
}

pub fn working<M>(side: f32) -> Element<M> {
    drawn(side, |rect, on| {
        let tint = Tint::solid(on.wear.accent);

        on.moving(Moving::Orbit { rect, tint });
    })
}

pub fn running_bar<M>(tall: f32) -> Element<M> {
    const AS_LONG_AS: f32 = 0.3;
    const SPEED: f32 = 0.25;

    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let tall = on.of(tall).min(rect.height);
            let track = rect.centered(rect.width, tall);

            let inner = track.inset((tall / 2.0).round());

            let first = Rect {
                width: (inner.width * AS_LONG_AS).round(),
                y: track.y,
                height: track.height,
                ..inner
            };
            let last = first.moved(inner.width - first.width, 0.0);
            let (off, tint) = (on.wear.off, Tint::solid(on.wear.accent));

            on.fill(track, off, tall / 2.0);
            on.moving(Moving::Hop {
                stops: vec![first, last],
                tint,
                motion: Hop::Glide,
                speed: SPEED,
            });
        }),
    })
}

pub fn bars<M>(share: f32) -> Element<M> {
    const SIDE: f32 = 16.0;
    const COUNT: usize = 4;

    let level = (share * COUNT as f32).ceil().clamp(1.0, COUNT as f32) as usize;

    drawn(SIDE, move |rect, on| {
        let (ink, rest) = (on.wear.accent_ink, on.wear.off);

        for at in 0..COUNT {
            let place = at as f32;
            let tall = on.of(4.0 + 3.0 * place);

            let bar = Rect::new(
                rect.x + on.of(1.0 + 4.0 * place),
                rect.y + on.of(15.0) - tall,
                on.of(2.6),
                tall,
            );

            on.fill(bar, if at < level { ink } else { rest }, on.of(1.0));
        }
    })
}

pub fn fact<M>(name: &str, lead: Option<Element<M>>, value: impl Into<String>) -> Element<M> {
    const LINE: f32 = 21.0;
    const AFTER_THE_LEAD: u16 = 7;

    let value = bold_words(value, "");
    let line = lead.into_iter().chain([value]).collect();
    let value = Element::from(Area {
        least: LINE,
        ..Area::of(
            format!("value of {name}"),
            Element::apart(AFTER_THE_LEAD, line),
        )
    });

    Element::stacked(vec![small(name, Tone::Faint), value])
}

pub fn facts<M>(all: Vec<Element<M>>) -> Element<M> {
    const LEAST: f32 = 116.0;

    Element::Wrapped(all.len(), LEAST, all)
}

pub fn button<M>(
    key: impl Into<String>,
    text: &str,
    (tone, after): (Tone, Option<Icon>),
    means: Option<M>,
) -> Element<M> {
    const AROUND: f32 = 12.0;
    const LEAST: f32 = 28.0;
    const SIGN: f32 = 12.0;
    const BETWEEN: u16 = 7;

    let tone = if means.is_some() { tone } else { Tone::Faint };
    let words = [Element::toned(text, tone)]
        .into_iter()
        .chain(after.map(|icon| sign_of(SIGN, icon, Tone::Plain)))
        .collect();

    Element::from(Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (AROUND, 0.0),
        least: LEAST,
        means,
        ..Area::of(key, Element::apart(BETWEEN, words))
    })
    .called(text)
}

pub fn hollow<M>(
    key: impl Into<String>,
    (ground, tall): (Ground, f32),
    lead: Element<M>,
    (title, about): (&str, &str),
) -> Element<M> {
    const BELOW_THE_SIGN: f32 = 11.0;
    const BELOW_THE_TITLE: f32 = 3.0;
    const BESIDE: f32 = 16.0;

    let centred = |text: &str, tone, is_bold| {
        Element::Centred(Text {
            text: text.to_owned(),
            size: Size::Plain,
            tone,
            is_bold,
        })
    };

    Area {
        ground,
        least: tall,
        around: (BESIDE, BESIDE),
        ..Area::of(
            key,
            Element::stacked(vec![
                Element::middle(lead),
                Element::gap(BELOW_THE_SIGN),
                centred(title, Tone::Plain, true),
                Element::gap(BELOW_THE_TITLE),
                centred(about, Tone::Faint, false),
            ]),
        )
    }
    .into()
}

pub fn back_head<M>(
    back: M,
    told: &str,
    name: impl Into<String>,
    end: Option<Element<M>>,
) -> Element<M> {
    const BEYOND_THE_EDGE: f32 = -6.0;
    const BETWEEN: u16 = 8;

    let name = name.into();
    let title = Element::Drawn(Drawn {
        wide: None,
        tall: 28.0,
        draw: {
            let name = name.clone();

            Rc::new(move |rect, on| {
                let ink = Ink::of(on.wear.text, on.wear.ground)
                    .sized(Size::Large)
                    .bold();

                on.left(rect, &name, ink);
            })
        },
    })
    .hushed(name);
    let parts = [Element::icon(Icon::Back, Some(back)).told(told), title]
        .into_iter()
        .chain(end)
        .collect();

    Element::with_room(
        Room {
            before: BEYOND_THE_EDGE,
            ..Room::default()
        },
        Element::apart(BETWEEN, parts),
    )
}

fn drawn<M>(side: f32, draw: impl Fn(Rect, &mut vde_widgets::Sketch<'_>) + 'static) -> Element<M> {
    let draw: Pen = Rc::new(draw);

    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw,
    })
}

pub(crate) const fn ink_of(tone: Tone, wear: &Wear) -> Rgb {
    match tone {
        Tone::Plain => wear.text,
        Tone::Faint => wear.faint,
        Tone::Accent => wear.accent_ink,
        Tone::Danger => wear.danger,
        Tone::Warning => wear.warning,
        Tone::Success => wear.success,
    }
}
