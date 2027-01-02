use std::rc::Rc;

use vde_config::{
    Colours, Does, Ease, Flash, FocusRing, Hearing, LetterSpacing, LineSpacing, MagnifierShape,
};
use vde_toolkit::{Element, Setting, Tone, widgets::Number};

use super::shortcuts;
use crate::{
    sheet::{Change, Lens, Reach, Row, Sheet},
    words,
};

pub fn fill(sheet: &mut Sheet) {
    let keys = sheet.now(|settings| &mut settings.keys);
    let letter_spacing = [
        (words::speed_normal(), LetterSpacing::Usual),
        (words::spacing_wider(), LetterSpacing::Wider),
        (words::spacing_widest(), LetterSpacing::Widest),
    ];
    let line_spacing = [
        (words::speed_normal(), LineSpacing::Usual),
        (words::spacing_wider(), LineSpacing::Wider),
        (words::spacing_widest(), LineSpacing::Widest),
    ];
    let focus_ring = [
        (words::speed_normal(), FocusRing::Usual),
        (words::focus_ring_heavier(), FocusRing::Heavier),
    ];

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
        sheet.choice(
            words::ease_focus_ring(),
            words::ease_focus_ring_about(),
            &focus_ring,
            |settings| &mut settings.ease.focus_ring,
        ),
        sheet.choice(
            words::appearance_letter_spacing(),
            words::appearance_letter_spacing_about(),
            &letter_spacing,
            |settings| &mut settings.text.letter_spacing,
        ),
        sheet.choice(
            words::appearance_line_spacing(),
            words::appearance_line_spacing_about(),
            &line_spacing,
            |settings| &mut settings.text.line_spacing,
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
    let shape = vec![
        sheet.drops(
            words::ease_magnifier_view(),
            words::ease_magnifier_view_about(),
            [
                (
                    words::ease_magnifier_view_whole_screen(),
                    MagnifierShape::WholeScreen,
                ),
                (words::ease_magnifier_view_lens(), MagnifierShape::Lens),
                (
                    words::ease_magnifier_view_part(),
                    MagnifierShape::PartOfTheScreen,
                ),
            ]
            .map(|(name, shape)| (name.to_owned(), shape))
            .into(),
            |settings| &mut settings.ease.magnifier.shape,
        ),
        sheet.switch(
            words::ease_magnifier_dark(),
            words::ease_magnifier_dark_about(),
            |settings| &mut settings.ease.magnifier.turns_light_to_dark,
        ),
        sheet.switch(
            words::ease_magnifier_focus(),
            words::ease_magnifier_focus_about(),
            |settings| &mut settings.ease.magnifier.follows_the_focus,
        ),
    ];

    let magnifier = shape
        .into_iter()
        .chain(
            [Does::Enlarge, Does::Reduce, Does::UsualSize]
                .into_iter()
                .map(|does| shortcuts::row_of(sheet, &keys, does)),
        )
        .chain([told(
            words::ease_by_the_wheel(),
            words::ease_by_the_wheel_keys(),
        )])
        .collect();
    let flash = [
        (words::ease_flash_off(), Flash::Off),
        (words::ease_flash_window(), Flash::Window),
        (words::ease_flash_screen(), Flash::Screen),
    ];
    let hearing = vec![
        sheet.switch(words::ease_mono(), words::ease_mono_about(), |settings| {
            &mut settings.ease.hearing.is_mono
        }),
        balance(sheet),
        sheet.choice(
            words::ease_flash(),
            words::ease_flash_about(),
            &flash,
            |settings| &mut settings.ease.hearing.flash,
        ),
        sheet.switch(
            words::ease_notices_stay(),
            words::ease_notices_stay_about(),
            |settings| &mut settings.ease.hearing.notices_stay,
        ),
    ];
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
    sheet.group(words::ease_group_hearing(), hearing);
    sheet.group(words::ease_group_typing(), typing);
}

fn balance(sheet: &mut Sheet) -> Row {
    let value = sheet.now(|settings| &mut settings.ease.hearing.balance);
    let undo = (value != 0).then(|| Change::to(|settings| &mut settings.ease.hearing.balance, 0));
    let control = Setting::Slider {
        of: String::new(),
        number: Number {
            value: f64::from(value.clamp(-Hearing::MOST_BALANCE, Hearing::MOST_BALANCE)),
            least: -f64::from(Hearing::MOST_BALANCE),
            most: f64::from(Hearing::MOST_BALANCE),
            step: 5.0,
            unit: "",
            is_whole: true,
            is_slid: true,
            is_said_at_the_end: false,
        },
        slid: Rc::new(|value| {
            Change::to(
                |settings| &mut settings.ease.hearing.balance,
                (value.round() as i8).clamp(-Hearing::MOST_BALANCE, Hearing::MOST_BALANCE),
            )
            .into()
        }),
    };

    Row::of(
        words::ease_balance(),
        words::ease_balance_about(),
        Element::setting(
            words::ease_balance(),
            words::ease_balance_about(),
            control,
            undo.map(Into::into),
        ),
    )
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

#[cfg(test)]
mod tests {
    use vde_config::Settings;

    use super::fill;
    use crate::{
        sheet::{Body, Sheet},
        words,
    };

    #[test]
    fn follow_the_keyboard_focus_is_in_the_magnifier_group_and_found_by_search() {
        let settings = Settings::default();
        let mut sheet = Sheet::of(&settings);

        fill(&mut sheet);

        let magnifier = sheet
            .groups
            .iter()
            .find(|group| group.name == words::ease_group_magnifier())
            .unwrap();
        let sought = ["keyboard".to_owned(), "focus".to_owned()];
        let Body::Rows(rows) = &magnifier.body else {
            panic!("expected rows");
        };
        let row = rows
            .iter()
            .find(|row| row.name == words::ease_magnifier_focus())
            .unwrap();

        assert!(row.is_about(&sought));
    }
}
