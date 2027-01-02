use std::rc::Rc;

use vde_widgets::{Icon, Ink, Rect, Size, mixed};

use crate::{
    element::{Area, Drawn, Element, Ground, Room, Text, Tone, Way},
    prompt::{Answer, Answered, Emblem, OnTheFoot, Prompt},
};

const PICTURE: f32 = 32.0;
const EMBLEM: f32 = 34.0;

#[derive(Clone)]
pub struct Plea<M> {
    pub emblem: Emblem,
    pub title: String,
    pub about: Vec<String>,
    pub within: Vec<Element<M>>,
    pub aside: Option<OnTheFoot<M>>,
    pub answers: Vec<Answer<M>>,
}

impl<M> From<Plea<M>> for Prompt<M> {
    fn from(plea: Plea<M>) -> Self {
        let head = Element::asked(plea.emblem, plea.title, plea.about);
        let body = spaced([head].into_iter().chain(plea.within).collect());

        let view = Answered::asking(body, plea.answers).with_aside(plea.aside);

        Self::of(view.into())
    }
}

impl<M> From<Plea<M>> for Element<M> {
    fn from(plea: Plea<M>) -> Self {
        Prompt::from(plea).into()
    }
}

impl<M> Element<M> {
    pub fn asked(emblem: Emblem, title: String, about: Vec<String>) -> Self {
        const BESIDE_THE_EMBLEM: f32 = 4.0;

        let title = Self::Prose(Text {
            text: title,
            is_bold: true,
            ..Text::default()
        });
        let about: Vec<Self> = about
            .into_iter()
            .filter(|about| !about.is_empty())
            .map(|about| Self::prose(about, Tone::Faint))
            .collect();
        let is_alone = about.is_empty();

        let told = Self::Around(
            Room {
                before: BESIDE_THE_EMBLEM,
                ..Room::default()
            },
            Box::new(Self::Several(
                Way::Flush,
                std::iter::once(title).chain(about).collect(),
            )),
        );
        let side = if matches!(emblem, Emblem::Picture(_)) {
            PICTURE
        } else {
            EMBLEM
        };

        let parts = vec![Self::emblem(emblem, side), told];

        if is_alone {
            Self::row(parts)
        } else {
            Self::beside(parts)
        }
    }

    pub fn emblem(emblem: Emblem, side: f32) -> Self {
        if let Emblem::Picture(picture) = emblem {
            return Self::Picture(picture, side);
        }

        Self::Drawn(Drawn {
            wide: Some(side),
            tall: side,
            draw: Rc::new(move |whole, on| {
                const OF_THE_SIDE: f32 = 0.56;
                const TINTED: f32 = 0.15;
                const ROUND: f32 = 0.27;

                let wear = *on.wear;
                let across = on.of(side);
                let round = Rect {
                    height: across,
                    width: across,
                    ..whole
                };

                let (ground, ink) = if matches!(emblem, Emblem::Danger(_)) {
                    (mixed(wear.ground, wear.danger, TINTED), wear.danger)
                } else {
                    (mixed(wear.ground, wear.accent, TINTED), wear.accent_ink)
                };

                let radius = if matches!(emblem, Emblem::Letters(_)) {
                    across / 2.0
                } else {
                    (across * ROUND).round()
                };

                on.fill(round, ground, radius);

                match &emblem {
                    Emblem::Sign(icon) | Emblem::Danger(icon) => {
                        on.icon_within(round, (side * OF_THE_SIDE).round(), *icon, ink, ground);
                    }

                    Emblem::Letters(letters) => {
                        on.middle(round, letters, Ink::of(ink, ground).bold().small());
                    }

                    Emblem::Picture(_) => {}
                }
            }),
        })
    }

    pub fn named_in_the_question(items: Vec<Self>) -> Self {
        const WITHIN_AN_ITEM: f32 = 11.0;
        const BELOW_THE_TITLE: f32 = EMBLEM + 14.0;

        Self::with_room(
            Room {
                before: BELOW_THE_TITLE - WITHIN_AN_ITEM,
                after: -WITHIN_AN_ITEM,
                ..Room::default()
            },
            Self::close(items),
        )
    }

    pub(crate) fn quoted(lines: &[String]) -> Self {
        let lines = lines
            .iter()
            .map(|line| {
                Self::Text(Text {
                    text: line.clone(),
                    size: Size::Code,
                    ..Text::default()
                })
            })
            .collect();

        Area {
            ground: Ground::Card,
            around: (9.0, 6.0),
            ..Area::of("lines", Self::close(lines))
        }
        .into()
    }

    pub fn went_wrong(said: impl Into<String>) -> Self {
        Self::told_with_a_sign("went wrong", Icon::Trouble, said, Tone::Danger)
    }

    pub fn warned(said: impl Into<String>) -> Self {
        Self::told_with_a_sign("warned", Icon::Warning, said, Tone::Warning)
    }

    fn told_with_a_sign(key: &str, icon: Icon, said: impl Into<String>, tone: Tone) -> Self {
        const SIGN: f32 = 15.0;
        const CLOSER: f32 = -3.0;

        let sign = Self::Drawn(Drawn {
            wide: Some(SIGN),
            tall: SIGN,
            draw: Rc::new(move |whole, on| {
                let ink = if tone == Tone::Danger {
                    on.wear.danger
                } else {
                    on.wear.warning
                };

                on.icon_within(whole, SIGN, icon, ink, on.wear.ground);
            }),
        });
        let words = Self::Around(
            Room {
                before: CLOSER,
                ..Room::default()
            },
            Box::new(Self::prose(said, tone)),
        );

        Self::gliding(key, Self::row(vec![sign, words]))
    }
}

pub fn spaced<M>(all: Vec<Element<M>>) -> Element<M> {
    const BELOW_THE_HEAD: f32 = 6.0;
    const MORE: f32 = 2.0;

    Element::column(
        all.into_iter()
            .enumerate()
            .map(|(place, element)| {
                let above = match place {
                    0 => return element,
                    1 => BELOW_THE_HEAD,
                    _ => MORE,
                };

                Element::Around(
                    Room {
                        above,
                        ..Room::default()
                    },
                    Box::new(element),
                )
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use vde_widgets::Icon;

    use super::Plea;
    use crate::{
        element::Element,
        prompt::{Answer, Emblem, OnTheFoot},
    };

    #[test]
    fn a_plea_says_what_it_is_who_asks_and_what_can_be_answered() {
        let plea = Plea {
            emblem: Emblem::Sign(Icon::Shield),
            title: "May it?".to_owned(),
            about: Vec::new(),
            within: Vec::new(),
            aside: Some(OnTheFoot::Said("Nora".to_owned())),
            answers: vec![
                Answer::quiet("No", 0),
                Answer::quiet("Always", 1),
                Answer::main("Once", Some(2)),
            ],
        };
        let shown = format!("{:?}", Element::from(plea));
        let places =
            ["May it?", "Nora", "\"No\"", "\"Always\"", "\"Once\""].map(|part| shown.find(part));

        assert!(places.iter().all(Option::is_some), "{shown}");
        assert!(places.is_sorted(), "{shown}");
    }
}
