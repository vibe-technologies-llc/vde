use std::rc::Rc;

use vde_toolkit::{Area, Drawn, Element, Ground, Room, Tone, widgets::Icon};

use crate::{
    app::{Message, Sheet, Warning},
    words,
};

pub(super) fn strip(sheet: &Sheet, warning: &Warning) -> Element<Message> {
    const LEAST: f32 = 44.0;
    const SIGN: f32 = 16.0;

    let (told, other, main) = told_of(sheet, warning);
    let sign = Element::Drawn(Drawn {
        wide: Some(SIGN),
        tall: SIGN,
        draw: Rc::new(|rect, on| {
            let (colour, behind) = (on.wear.warning, on.wear.bar);

            on.icon_within(rect, SIGN, Icon::Warning, colour, behind);
        }),
    });
    let other = other.map(|(text, means)| Element::Quiet {
        text: text.to_owned(),
        means: Some(means),
        is_small: false,
    });

    let row = [sign, Element::toned(told, Tone::Warning), Element::Spread]
        .into_iter()
        .chain(other)
        .chain([Element::button(main.0, main.1)])
        .collect();

    Element::uncovered(
        "the warning",
        Area {
            ground: Ground::WarningBand,
            least: LEAST,
            ..Area::of(
                "warning",
                Element::with_room(
                    Room {
                        before: 14.0,
                        after: 8.0,
                        ..Room::default()
                    },
                    Element::apart(10, row),
                ),
            )
        }
        .into(),
    )
}

type Offered = (&'static str, Message);

fn told_of(sheet: &Sheet, warning: &Warning) -> (String, Option<Offered>, Offered) {
    match warning {
        Warning::Changed(_) => (
            if sheet.watched.beside().is_some() {
                words::changed_by_another_as_marked()
            } else {
                words::changed_by_another()
            }
            .to_owned(),
            Some((words::keep_what_is_here(), Message::KeepWhatIsHere)),
            (words::read_it_again(), Message::Reload),
        ),

        Warning::Gone => (
            words::file_gone().to_owned(),
            None,
            (words::understood(), Message::KeepWhatIsHere),
        ),

        Warning::NoSuchLetter {
            letter, encoding, ..
        } => (
            words::not_saved_no_letter(encoding.name(), letter),
            Some((words::show_it(), Message::ShowTheLetter)),
            (words::save_as_utf8(), Message::SaveAsUtf8),
        ),

        Warning::Overwrite => (
            words::not_saved_changed().to_owned(),
            Some((words::save_over_it(), Message::SaveOver)),
            (words::read_it_again(), Message::Reload),
        ),

        Warning::NotSaved(why) => (
            words::not_saved_because(why),
            Some((words::save_elsewhere(), Message::SaveAs)),
            (words::try_again(), Message::Save),
        ),
    }
}
