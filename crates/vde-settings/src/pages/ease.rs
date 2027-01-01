use vde_config::{Colours, Does, Ease};
use vde_toolkit::{Element, Tone};

use super::shortcuts;
use crate::{
    sheet::{Lens, Reach, Row, Sheet},
    words,
};

pub fn fill(sheet: &mut Sheet) {
    let keys = sheet.now(|settings| &mut settings.keys);
    let seeing = vec![
        sheet.switch(
            words::ease_screen_reader(),
            words::ease_screen_reader_about(),
            |settings| &mut settings.ease.reads_the_screen,
        ),
        shortcuts::row_of(sheet, &keys, Does::ScreenReader),
        sheet.switch(
            words::ease_high_contrast(),
            words::ease_high_contrast_about(),
            |settings| &mut settings.ease.is_in_high_contrast,
        ),
        sheet.drops(
            words::ease_colours(),
            words::ease_colours_about(),
            [
                (words::ease_colours_as_they_are(), Colours::AsTheyAre),
                (words::ease_colours_grey(), Colours::Grey),
                (words::ease_colours_weak_red(), Colours::ForWeakRed),
                (words::ease_colours_weak_green(), Colours::ForWeakGreen),
                (words::ease_colours_weak_blue(), Colours::ForWeakBlue),
            ]
            .map(|(name, colours)| (name.to_owned(), colours))
            .into(),
            |settings| &mut settings.ease.colours,
        ),
        sheet.switch(
            words::animations(),
            words::ease_animations_about(),
            |settings| &mut settings.motion.is_on,
        ),
        sheet.switch(
            words::ease_shaken_pointer(),
            words::ease_shaken_pointer_about(),
            |settings| &mut settings.ease.enlarges_a_shaken_pointer,
        ),
    ];
    let magnifier = [Does::Enlarge, Does::Reduce, Does::UsualSize]
        .into_iter()
        .map(|does| shortcuts::row_of(sheet, &keys, does))
        .chain([told(
            words::ease_by_the_wheel(),
            words::ease_by_the_wheel_keys(),
        )])
        .collect();
    let typing = vec![
        sheet.switch(
            words::ease_keys_stick(),
            words::ease_keys_stick_about(),
            |settings| &mut settings.ease.do_keys_stick,
        ),
        waits(
            sheet,
            (
                words::ease_keys_held_for(),
                words::ease_keys_held_for_about(),
            ),
            |settings| &mut settings.ease.are_keys_held_for,
        ),
        waits(
            sheet,
            (
                words::ease_keys_rest_for(),
                words::ease_keys_rest_for_about(),
            ),
            |settings| &mut settings.ease.do_keys_rest_for,
        ),
    ];

    sheet.group(words::ease_group_seeing(), seeing);
    sheet.group(words::ease_group_magnifier(), magnifier);
    sheet.group(words::ease_group_typing(), typing);
}

fn told(name: &str, how: &str) -> Row {
    Row::of(
        name,
        how,
        Element::row(vec![
            Element::text(name),
            Element::Spread,
            Element::toned(how, Tone::Faint),
        ]),
    )
}

fn waits(sheet: &mut Sheet, (name, about): (&str, &str), lens: impl Lens<u32>) -> Row {
    sheet.number(
        name,
        about,
        Reach {
            least: 0,
            most: Ease::LONGEST,
            step: 10.0,
            unit: "ms",
        },
        lens,
    )
}
