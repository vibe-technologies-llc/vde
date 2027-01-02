use std::rc::Rc;

use vde_config::{
    Bindings, Colours, Does, Ease, Flash, FocusRing, Hearing, KeyboardSize, LetterSpacing,
    LineSpacing, MagnifierShape, Settings,
};
use vde_core::Rgb;
use vde_toolkit::{
    Element, Setting, Tone,
    widgets::{Number, Rect, Sketch},
};

use super::{appearance, shortcuts};
use crate::{
    Message, SettingsApp, scenes,
    sheet::{Change, Lens, Reach, Row, Sheet},
    words,
};

type Said = fn() -> &'static str;

const FILTERS: [(Said, Said, Colours); 5] = [
    (
        words::ease_colours_as_they_are,
        words::ease_colours_as_they_are,
        Colours::AsTheyAre,
    ),
    (
        words::ease_colours_grey,
        words::ease_colours_grey,
        Colours::Grey,
    ),
    (
        words::ease_colours_weak_red,
        words::ease_filter_weak_red,
        Colours::ForWeakRed,
    ),
    (
        words::ease_colours_weak_green,
        words::ease_filter_weak_green,
        Colours::ForWeakGreen,
    ),
    (
        words::ease_colours_weak_blue,
        words::ease_filter_weak_blue,
        Colours::ForWeakBlue,
    ),
];

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 8.0;

    let keys = sheet.now(|settings| &mut settings.keys);
    let seeing = of_seeing(sheet);
    let filter = filter_row(sheet);
    let shape = vec![
        sheet
            .drops(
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
            )
            .briefly(),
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

    let by_key = [Does::Enlarge, Does::Reduce, Does::UsualSize]
        .into_iter()
        .map(|does| shortcuts::row_of(sheet, &keys, does));
    let magnifier = [told(
        words::ease_by_the_wheel(),
        words::ease_by_the_wheel_keys(),
    )]
    .into_iter()
    .chain(by_key)
    .chain(shape)
    .collect();
    let hearing = of_hearing(sheet);
    let typing = of_typing(sheet, &keys);
    let on_the_screen = on_the_screen(sheet, &keys);
    let without_a_mouse = pointer(sheet, &keys);
    let reader = vec![
        sheet.switch(
            words::ease_screen_reader(),
            words::ease_screen_reader_about(),
            |settings| &mut settings.ease.reads_the_screen,
        ),
        shortcuts::row_of(sheet, &keys, Does::ScreenReader),
    ];

    sheet.group(
        words::ease_group_seeing(),
        seeing.into_iter().chain(reader).collect(),
    );
    sheet.picture(
        words::ease_colours(),
        BELOW,
        filters(app.settings.ease.colours),
    );
    sheet.found(words::ease_colours(), vec![filter]);
    sheet.group(words::ease_group_magnifier(), magnifier);
    sheet.group(words::ease_group_hearing(), hearing);
    sheet.group(words::ease_group_typing_and_pointer(), typing);
    sheet.group(words::ease_group_screen_keyboard(), on_the_screen);
    sheet.group(words::ease_group_without_a_mouse(), without_a_mouse);
}

fn of_seeing(sheet: &mut Sheet) -> Vec<Row> {
    let wider = || {
        vec![
            (words::speed_normal().to_owned(), LetterSpacing::Usual),
            (words::spacing_wider().to_owned(), LetterSpacing::Wider),
            (words::spacing_widest().to_owned(), LetterSpacing::Widest),
        ]
    };
    let higher = || {
        vec![
            (words::speed_normal().to_owned(), LineSpacing::Usual),
            (words::spacing_wider().to_owned(), LineSpacing::Wider),
            (words::spacing_widest().to_owned(), LineSpacing::Widest),
        ]
    };
    let rings = vec![
        (words::speed_normal().to_owned(), FocusRing::Usual),
        (words::focus_ring_heavier().to_owned(), FocusRing::Heavier),
    ];

    vec![
        appearance::size_row(sheet),
        sheet.switch(
            words::ease_high_contrast(),
            words::ease_high_contrast_about(),
            |settings| &mut settings.ease.is_in_high_contrast,
        ),
        sheet
            .drops(
                words::ease_focus_ring(),
                words::ease_focus_ring_about(),
                rings,
                |settings| &mut settings.ease.focus_ring,
            )
            .briefly(),
        sheet
            .drops(
                words::appearance_letter_spacing(),
                words::appearance_letter_spacing_about(),
                wider(),
                |settings| &mut settings.text.letter_spacing,
            )
            .briefly(),
        sheet
            .drops(
                words::appearance_line_spacing(),
                words::appearance_line_spacing_about(),
                higher(),
                |settings| &mut settings.text.line_spacing,
            )
            .briefly(),
        sheet
            .switch(
                words::animations(),
                words::ease_animations_about(),
                |settings| &mut settings.motion.is_on,
            )
            .briefly(),
    ]
}

fn of_hearing(sheet: &mut Sheet) -> Vec<Row> {
    let flash = vec![
        (words::ease_flash_off().to_owned(), Flash::Off),
        (words::ease_flash_window().to_owned(), Flash::Window),
        (words::ease_flash_screen().to_owned(), Flash::Screen),
    ];

    vec![
        sheet.switch(words::ease_mono(), words::ease_mono_about(), |settings| {
            &mut settings.ease.hearing.is_mono
        }),
        balance(sheet).briefly(),
        sheet.drops(
            words::ease_flash(),
            words::ease_flash_about(),
            flash,
            |settings| &mut settings.ease.hearing.flash,
        ),
        sheet.switch(
            words::ease_notices_stay(),
            words::ease_notices_stay_about(),
            |settings| &mut settings.ease.hearing.notices_stay,
        ),
    ]
}

fn of_typing(sheet: &mut Sheet, keys: &Bindings) -> Vec<Row> {
    vec![
        sheet.switch(
            words::ease_press_by_letters(),
            words::ease_press_by_letters_about(),
            |settings| &mut settings.ease.presses_by_letters,
        ),
        shortcuts::row_of(sheet, keys, Does::PressByLetters),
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
        sheet
            .switch(
                words::ease_shaken_pointer(),
                words::ease_shaken_pointer_about(),
                |settings| &mut settings.ease.enlarges_a_shaken_pointer,
            )
            .briefly(),
    ]
}

fn filter_row(sheet: &mut Sheet) -> Row {
    sheet.drops(
        words::ease_colours(),
        words::ease_colours_about(),
        FILTERS
            .map(|(name, _, colours)| (name().to_owned(), colours))
            .into(),
        |settings| &mut settings.ease.colours,
    )
}

fn filters(now: Colours) -> Element<Message> {
    const LEAST_WIDE: f32 = 104.0;
    const TALL: f32 = 44.0;

    let all: Vec<Element<Message>> = FILTERS
        .into_iter()
        .map(|(name, short, colours)| {
            let change = Change::to(
                |settings: &mut Settings| &mut settings.ease.colours,
                colours,
            );

            scenes::pick(
                short(),
                TALL,
                colours == now,
                change.into(),
                move |within, on| draw_a_filter(colours, within, on),
            )
            .told(name())
        })
        .collect();

    Element::Wrapped(all.len(), LEAST_WIDE, all)
}

fn draw_a_filter(colours: Colours, within: Rect, on: &mut Sketch<'_>) {
    let all: [u32; 4] = match colours {
        Colours::AsTheyAre => [0xe5_737f, 0x8f_c98b, 0x8f_b5f0, 0xe0_b872],
        Colours::Grey => [0xb9_b9bd, 0xa4_a4a8, 0x9a_9aa0, 0xc6_c6ca],
        Colours::ForWeakRed => [0xc9_a86a, 0xb9_b06d, 0x7f_a7ef, 0xe0_c070],
        Colours::ForWeakGreen => [0xd9_a05c, 0xc7_b57e, 0x8a_a9ee, 0xe6_c46a],
        Colours::ForWeakBlue => [0xe8_707a, 0x79_c6c0, 0x66_bcc4, 0xea_a5a5],
    };
    let wide = within.width / all.len() as f32;

    for (place, colour) in all.into_iter().enumerate() {
        let left = (within.x + place as f32 * wide).round();
        let right = (within.x + (place + 1) as f32 * wide).round();
        let [_, red, green, blue] = colour.to_be_bytes();

        on.fill(
            Rect::new(left, within.y, right - left, within.height),
            Rgb::new(red, green, blue),
            0.0,
        );
    }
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

fn on_the_screen(sheet: &mut Sheet, keys: &Bindings) -> Vec<Row> {
    let mut rows = vec![
        sheet.switch(
            words::ease_screen_keyboard(),
            words::ease_screen_keyboard_about(),
            |settings| &mut settings.ease.types_on_the_screen,
        ),
        shortcuts::row_of(sheet, keys, Does::ScreenKeyboard),
    ];

    if sheet.now(|settings| &mut settings.ease.types_on_the_screen) {
        rows.extend([
            sheet.choice(
                words::ease_screen_keyboard_size(),
                "",
                &[
                    (words::ease_screen_keyboard_small(), KeyboardSize::Small),
                    (words::ease_screen_keyboard_usual(), KeyboardSize::Usual),
                    (words::ease_screen_keyboard_large(), KeyboardSize::Large),
                ],
                |settings| &mut settings.ease.keyboard_size,
            ),
            sheet.choice(
                words::ease_screen_keyboard_place(),
                words::ease_screen_keyboard_place_about(),
                &[
                    (words::ease_screen_keyboard_docked(), false),
                    (words::ease_screen_keyboard_floating(), true),
                ],
                |settings| &mut settings.ease.does_the_keyboard_float,
            ),
            sheet.switch(
                words::ease_screen_keyboard_words(),
                words::ease_screen_keyboard_words_about(),
                |settings| &mut settings.ease.proposes_words,
            ),
        ]);
    }

    rows
}

fn pointer(sheet: &mut Sheet, keys: &Bindings) -> Vec<Row> {
    let [slowest, fastest] = Ease::SPEEDS;
    let [shortest, longest] = Ease::RESTS;

    let mut rows = vec![sheet.switch(
        words::ease_number_pad(),
        words::ease_number_pad_about(),
        |settings| &mut settings.ease.steers_by_the_number_pad,
    )];

    rows.extend(
        [
            Does::PointerLeft,
            Does::PointerRight,
            Does::PointerUp,
            Does::PointerDown,
            Does::PointerClick,
            Does::PointerRightClick,
        ]
        .map(|does| shortcuts::row_of(sheet, keys, does)),
    );
    rows.extend([
        sheet.number(
            words::ease_pointer_speed(),
            words::ease_pointer_speed_about(),
            Reach {
                least: slowest,
                most: fastest,
                step: 100.0,
                unit: "px/s",
            },
            |settings| &mut settings.ease.steers_at,
        ),
        sheet.switch(
            words::ease_resting_clicks(),
            words::ease_resting_clicks_about(),
            |settings| &mut settings.ease.clicks_by_resting,
        ),
    ]);

    if sheet.now(|settings| &mut settings.ease.clicks_by_resting) {
        rows.push(sheet.number(
            words::ease_resting_time(),
            words::ease_resting_time_about(),
            Reach {
                least: shortest,
                most: longest,
                step: 50.0,
                unit: "ms",
            },
            |settings| &mut settings.ease.clicks_after,
        ));
    }

    rows
}

fn told(name: &str, how: &str) -> Row {
    Row::of(
        name,
        how,
        vde_toolkit::Area {
            told: Some(format!("{name}: {how}")),
            ..vde_toolkit::Area::of(
                format!("ease:{name}"),
                Element::row(vec![
                    Element::text(name),
                    Element::Spread,
                    Element::toned(how, Tone::Faint),
                ]),
            )
        }
        .into(),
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
    use super::fill;
    use crate::{
        SettingsApp,
        sheet::{Body, Sheet},
        words,
    };

    #[test]
    fn follow_the_keyboard_focus_is_in_the_magnifier_group_and_found_by_search() {
        let app = SettingsApp::default();
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, &app);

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

    #[test]
    fn press_by_letters_switch_and_shortcut_are_in_typing_and_pointer_group() {
        let app = SettingsApp::default();
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, &app);

        let typing = sheet
            .groups
            .iter()
            .find(|group| group.name == words::ease_group_typing_and_pointer())
            .unwrap();
        let Body::Rows(rows) = &typing.body else {
            panic!("expected rows");
        };

        assert!(
            rows.iter()
                .any(|row| row.name == words::ease_press_by_letters())
        );
        assert!(
            rows.iter()
                .any(|row| row.name == words::does_press_by_letters())
        );
    }
}
