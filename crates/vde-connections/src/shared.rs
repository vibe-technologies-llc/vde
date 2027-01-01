use std::rc::Rc;

use vde_toolkit::{
    Blank, Chip, Drawn, Element, Quick, Room, Row, Text, Tone,
    widgets::{Icon, Size},
};

pub fn heading<M>(name: &str) -> Element<M> {
    const ABOVE: f32 = 2.0;
    const BESIDE: f32 = 2.0;

    Element::around(
        BESIDE,
        ABOVE,
        Element::Text(Text {
            text: name.to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: true,
        }),
    )
}

pub fn head<M>(name: &str, end: Option<Element<M>>) -> Element<M> {
    let title = Element::Text(Text {
        text: name.to_owned(),
        is_bold: true,
        ..Text::default()
    });

    Element::row([title, Element::Spread].into_iter().chain(end).collect())
}

pub fn framed<M: Clone>(
    parts: Vec<Element<M>>,
    link: impl Into<String>,
    settings: M,
) -> Element<M> {
    const AROUND: f32 = 8.0;

    let settings = Chip {
        icon: Some(Icon::Settings),
        is_flat: true,
        ..Chip::of(link, settings)
    };
    let foot = Element::row(vec![Quick::Chip(settings).into(), Element::Spread]);

    Element::stacked(vec![
        Element::around(AROUND, AROUND, Element::close(parts)),
        Quick::Footed(foot).into(),
    ])
}

pub fn opened<M>(row: Row<M>, inside: Element<M>) -> Element<M> {
    const ASIDE: f32 = 8.0;
    const BELOW: f32 = 10.0;

    let room = Room {
        before: ASIDE,
        after: ASIDE,
        above: 2.0,
        below: BELOW,
    };

    Quick::Opened(Element::stacked(vec![
        Quick::Row(row).into(),
        Element::Around(room, Box::new(inside)),
    ]))
    .into()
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
    const WIDE: f32 = 17.0;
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

    Element::around(8.0, 4.0, said)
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

#[cfg(test)]
mod tests {
    use vde_toolkit::widgets::Icon;

    use super::{icon_of_a_device, icon_of_an_input};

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
