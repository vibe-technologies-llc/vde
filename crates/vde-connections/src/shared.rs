use std::rc::Rc;

use vde_toolkit::{
    Blank, Drawn, Element, Quick, Room, Row, Text, Title, Tone,
    widgets::{Icon, Size},
};

pub const BEGINS_WITH_A_HEADING: &str = "sound";

const AROUND_THE_ROWS: f32 = 10.0;
const ABOVE_THE_ROWS: f32 = 4.0;
const BETWEEN_THE_FOOT_AND_THE_ROWS: f32 = 8.0;

pub fn heading<M>(name: &str) -> Element<M> {
    const ABOVE: f32 = 2.0;

    Element::around(0.0, ABOVE, Element::label(name))
}

pub fn framed<M: Clone>(
    title: Title<M>,
    parts: Vec<Element<M>>,
    link: impl Into<String>,
    settings: M,
) -> Element<M> {
    const AROUND_THE_TITLE: Room = Room {
        before: 8.0,
        after: 8.0,
        above: 4.0,
        below: 0.0,
    };

    let above = match parts.first() {
        Some(Element::Low(_, key, _)) if key == BEGINS_WITH_A_HEADING => 0.0,
        _ => ABOVE_THE_ROWS,
    };
    let below = match parts.last() {
        Some(Element::Low(..)) => 0.0,
        _ => BETWEEN_THE_FOOT_AND_THE_ROWS,
    };

    let room = Room {
        above,
        below,
        ..Room::default()
    };
    let parts = parts
        .into_iter()
        .map(|part| match part {
            Element::Low(..) => part,
            other => Element::around(AROUND_THE_ROWS, 0.0, other),
        })
        .collect();
    let settings = Row {
        means: Some(settings),
        ..Row::of(Icon::Settings, link)
    };

    Element::stacked(vec![
        Element::with_room(AROUND_THE_TITLE, Quick::Title(title).into()),
        Element::with_room(room, Element::stacked(parts)),
        in_the_foot(Quick::Row(settings).into()),
    ])
}

pub fn scrolled<M>(tallest: f32, key: &str, rows: Vec<Element<M>>) -> Element<M> {
    Element::no_taller_than(
        tallest,
        key,
        Element::with_room(
            Room {
                before: AROUND_THE_ROWS,
                after: AROUND_THE_ROWS,
                above: 0.0,
                below: BETWEEN_THE_FOOT_AND_THE_ROWS,
            },
            Element::stacked(rows),
        ),
    )
}

fn in_the_foot<M>(row: Element<M>) -> Element<M> {
    const IN_LINE_WITH_THE_ROWS: f32 = 2.0;

    Quick::Footed(Element::around(IN_LINE_WITH_THE_ROWS, 0.0, row)).into()
}

pub fn opened<M>(row: Row<M>, inside: Element<M>) -> Element<M> {
    const ASIDE: f32 = 10.0;
    const AROUND_IT: f32 = 2.0;
    const BELOW: f32 = 10.0;

    let room = Room {
        before: ASIDE,
        after: ASIDE,
        above: 0.0,
        below: BELOW,
    };

    let opened = Quick::Opened(Element::stacked(vec![
        Quick::Row(row).into(),
        Element::Around(room, Box::new(inside)),
    ]));

    Element::around(0.0, AROUND_IT, opened.into())
}

pub fn under_the_name<M>(trouble: Option<&str>, parts: Vec<Element<M>>) -> Element<M> {
    let wrong = trouble.map(|why| {
        Element::beside(vec![
            where_the_sign_is(Some(Icon::Trouble)),
            small(why, Tone::Danger),
        ])
    });
    let hung = Element::beside(vec![where_the_sign_is(None), Element::column(parts)]);

    Element::column(wrong.into_iter().chain([hung]).collect())
}

fn where_the_sign_is<M>(sign: Option<Icon>) -> Element<M> {
    const WIDE: f32 = 20.0;
    const TALL: f32 = 19.0;
    const SIDE: f32 = 15.0;

    Element::Drawn(Drawn {
        wide: Some(WIDE),
        tall: TALL,
        draw: Rc::new(move |within, on| {
            let (ink, ground) = (on.wear.danger, on.wear.raised);

            if let Some(sign) = sign {
                on.icon_within(within, SIDE, sign, ink, ground);
            }
        }),
    })
}

pub fn small<M>(text: impl Into<String>, tone: Tone) -> Element<M> {
    Element::Prose(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

pub fn said<M>(text: impl Into<String>, tone: Tone) -> Element<M> {
    let prose = small(text, tone);
    let said = if tone == Tone::Danger {
        Element::beside(vec![trouble(), prose])
    } else {
        prose
    };

    Element::around(10.0, 6.0, said)
}

fn trouble<M>() -> Element<M> {
    const SIDE: f32 = 15.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(|within, on| {
            let (ink, ground) = (on.wear.danger, on.wear.ground);

            on.icon_within(within, SIDE, Icon::Trouble, ink, ground);
        }),
    })
}

pub fn blank<M>(icon: Icon, title: impl Into<String>, text: impl Into<String>) -> Element<M> {
    Quick::Blank(Blank {
        icon,
        title: title.into(),
        text: text.into(),
    })
    .into()
}

pub fn icon_of_an_input(name: &str) -> Icon {
    const KNOWN: [(&[&str], Icon); 4] = [
        (&["webcam", "camera"], Icon::Camera),
        (&["head", "ear", "buds", "hands-free"], Icon::Headphones),
        (&["microphone"], Icon::Microphone),
        (&["phone"], Icon::Phone),
    ];

    known_by_its_name(name, &KNOWN).unwrap_or(Icon::Microphone)
}

pub fn icon_of_a_device(name: &str) -> Icon {
    const KNOWN: [(&[&str], Icon); 3] = [
        (&["head", "ear", "buds", "hands-free"], Icon::Headphones),
        (
            &["hdmi", "displayport", "display", "monitor", "screen", "tv"],
            Icon::Screen,
        ),
        (&["phone"], Icon::Phone),
    ];

    known_by_its_name(name, &KNOWN).unwrap_or(Icon::Speaker)
}

fn known_by_its_name(name: &str, known: &[(&[&str], Icon)]) -> Option<Icon> {
    let name = name.to_lowercase();

    known
        .iter()
        .find(|(words, _)| words.iter().any(|word| name.contains(word)))
        .map(|(_, icon)| *icon)
}

pub fn stays_in_order<T, K: PartialEq>(now: &mut [T], before: &[T], key: impl Fn(&T) -> K) {
    let known: Vec<K> = before.iter().map(&key).collect();

    now.sort_by_cached_key(|one| {
        let sought = key(one);

        known
            .iter()
            .position(|known| *known == sought)
            .unwrap_or(known.len())
    });
}

#[cfg(test)]
mod tests {
    use vde_toolkit::widgets::Icon;

    use super::{icon_of_a_device, icon_of_an_input, stays_in_order};

    #[test]
    fn what_was_listed_keeps_its_place_and_what_is_new_comes_last() {
        let mut now = vec![("c", 1), ("a", 2), ("d", 3), ("b", 4)];

        stays_in_order(&mut now, &[("a", 0), ("b", 0), ("c", 0)], |(name, _)| *name);

        assert_eq!(now, [("a", 2), ("b", 4), ("c", 1), ("d", 3)]);
    }

    #[test]
    fn a_device_has_the_sign_of_what_it_is_called() {
        for (name, icon) in [
            ("Wireless Headset Analog Stereo", Icon::Headphones),
            ("Navi 31 HDMI/DP Audio Digital Stereo (HDMI)", Icon::Screen),
            ("Built-in Audio Analog Stereo", Icon::Speaker),
        ] {
            assert_eq!(icon_of_a_device(name), icon, "{name}");
        }

        for (name, icon) in [
            ("Conference microphone", Icon::Microphone),
            ("HD Webcam", Icon::Camera),
            ("Aurora headset", Icon::Headphones),
            ("Microphone", Icon::Microphone),
        ] {
            assert_eq!(icon_of_an_input(name), icon, "{name}");
        }
    }
}
