use std::rc::Rc;

use vde_config::{Clipboard, Keyboard, Layout, Settings};
use vde_toolkit::{
    Element, Tone, in_a_card,
    sheet::Carried,
    widgets::{Entry, Icon, Ink, Rect, Size, mixed},
};
use vde_words::common;

use crate::{
    Message, SettingsApp, scenes,
    sheet::{Change, Reach, Row, Sheet, field, value_of},
    words,
};

pub const LAYOUT: &str = "layout";

type Said = fn() -> &'static str;

const SWITCHING: &str = "grp:";
const COMPOSING: &str = "compose:";
const CAPS: [&str; 2] = ["caps:", "ctrl:"];
const SWITCHES: [(Said, &str); 5] = [
    (words::keyboard_not_by_keys, ""),
    (words::keyboard_alt_and_shift, "grp:alt_shift_toggle"),
    (words::keyboard_super_and_space, "grp:win_space_toggle"),
    (words::keyboard_both_shifts, "grp:shifts_toggle"),
    (words::keyboard_caps_lock, "grp:caps_toggle"),
];
const COMPOSES: [(Said, &str); 5] = [
    (common::none, ""),
    (words::keyboard_right_alt, "compose:ralt"),
    (words::keyboard_right_ctrl, "compose:rctrl"),
    (words::keyboard_menu_key, "compose:menu"),
    (words::keyboard_caps_lock, "compose:caps"),
];
const CAPITALS: [(Said, &str); 4] = [
    (words::keyboard_capitals, ""),
    (words::keyboard_ctrl, "ctrl:nocaps"),
    (words::keyboard_escape, "caps:escape"),
    (words::nothing, "caps:none"),
];
const OF_THE_RIGHT: char = '>';
const KEYS: [&[(&str, f32)]; 5] = [
    &[
        ("`", 1.0),
        ("1", 1.0),
        ("2", 1.0),
        ("3", 1.0),
        ("4", 1.0),
        ("5", 1.0),
        ("6", 1.0),
        ("7", 1.0),
        ("8", 1.0),
        ("9", 1.0),
        ("0", 1.0),
        ("-", 1.0),
        ("=", 1.0),
        ("Backspace", 2.0),
    ],
    &[
        ("Tab", 1.5),
        ("Q", 1.0),
        ("W", 1.0),
        ("E", 1.0),
        ("R", 1.0),
        ("T", 1.0),
        ("Y", 1.0),
        ("U", 1.0),
        ("I", 1.0),
        ("O", 1.0),
        ("P", 1.0),
        ("[", 1.0),
        ("]", 1.0),
        ("\\", 1.5),
    ],
    &[
        ("Caps", 1.75),
        ("A", 1.0),
        ("S", 1.0),
        ("D", 1.0),
        ("F", 1.0),
        ("G", 1.0),
        ("H", 1.0),
        ("J", 1.0),
        ("K", 1.0),
        ("L", 1.0),
        (";", 1.0),
        ("'", 1.0),
        ("Enter", 2.25),
    ],
    &[
        ("Shift", 2.25),
        ("Z", 1.0),
        ("X", 1.0),
        ("C", 1.0),
        ("V", 1.0),
        ("B", 1.0),
        ("N", 1.0),
        ("M", 1.0),
        (",", 1.0),
        (".", 1.0),
        ("/", 1.0),
        ("Shift>", 2.75),
    ],
    &[
        ("Ctrl", 1.25),
        ("Super", 1.25),
        ("Alt", 1.25),
        ("", 5.5),
        ("Alt>", 1.25),
        ("Menu", 1.25),
        ("Fn", 1.25),
        ("Ctrl>", 2.0),
    ],
];

fn use_these(keyboard: &mut Keyboard, used: &[(String, String)]) {
    let joined = |part: fn(&(String, String)) -> &str| {
        used.iter().map(part).collect::<Vec<&str>>().join(",")
    };
    let variants = joined(|(_, variant)| variant);

    keyboard.layout = (!used.is_empty()).then(|| joined(|(layout, _)| layout));
    keyboard.variant = if variants.trim_matches(',').is_empty() {
        String::new()
    } else {
        variants
    };
}

pub fn added(layout: &Layout) -> Change {
    let added = (layout.layout.clone(), layout.variant.clone());

    Change::by(move |settings| {
        let mut used = settings.keyboard.layouts();

        if !used.contains(&added) {
            used.push(added.clone());
        }

        use_these(&mut settings.keyboard, &used);
    })
}

pub fn first(layout: (String, String), mut used: Vec<(String, String)>) -> Change {
    match used.iter().position(|known| *known == layout) {
        Some(place) => used.swap(0, place),
        None if used.is_empty() => used.push(layout),
        None => used[0] = layout,
    }

    Change::by(move |settings| use_these(&mut settings.keyboard, &used))
}

pub fn name_of((layout, variant): &(String, String), known: &[Layout]) -> String {
    known
        .iter()
        .find(|known| known.layout == *layout && known.variant == *variant)
        .map_or_else(
            || format!("{layout} {variant}").trim().to_owned(),
            |known| known.name.clone(),
        )
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let used = app.settings.keyboard.layouts();
    let layouts = of_the_layouts(sheet, app, &used);

    let special = vec![
        option(sheet, words::keyboard_caps_writes(), "", &CAPITALS, &CAPS),
        option(
            sheet,
            words::keyboard_compose_key(),
            words::keyboard_compose_key_about(),
            &COMPOSES,
            &[COMPOSING],
        ),
        sheet.switch(words::keyboard_num_lock(), "", |settings| {
            &mut settings.keyboard.locks_numbers
        }),
    ];
    let repeats = vec![
        sheet
            .number(
                words::keyboard_repeat_after(),
                words::keyboard_repeat_after_about(),
                Reach {
                    least: Keyboard::SHORTEST_WAIT,
                    most: Keyboard::LONGEST_WAIT,
                    step: 10.0,
                    unit: "ms",
                },
                |settings| &mut settings.keyboard.repeats_after,
            )
            .briefly(),
        sheet.number(
            words::keyboard_repeat_speed(),
            "",
            Reach {
                least: 0,
                most: Keyboard::FASTEST,
                step: 1.0,
                unit: "/s",
            },
            |settings| &mut settings.keyboard.repeats_a_second,
        ),
        trying(&app.tried_keys),
    ];
    let clipboard = vec![
        sheet.number(
            words::keyboard_remember_copied(),
            words::keyboard_remember_copied_about(),
            Reach {
                least: 0,
                most: Clipboard::MOST,
                step: 1.0,
                unit: "",
            },
            |settings| &mut settings.clipboard.keeps,
        ),
        sheet.switch(
            words::keyboard_paste_at_once(),
            words::keyboard_paste_at_once_about(),
            |settings| &mut settings.clipboard.pastes,
        ),
    ];

    sheet.picture("", 8.0, board(&app.settings.keyboard.options));
    sheet.group(words::keyboard_group_layouts(), layouts);
    sheet.group(words::keyboard_group_special(), special);
    sheet.group(words::keyboard_group_held(), repeats);
    sheet.group(words::clipboard(), clipboard);
}

fn of_the_layouts(sheet: &mut Sheet, app: &SettingsApp, used: &[(String, String)]) -> Vec<Row> {
    let known = &app.choices.layouts;
    let mut layouts: Vec<Row> = used
        .iter()
        .enumerate()
        .map(|(place, one)| row_of(place, one, used.len(), known))
        .collect();

    if used.is_empty() {
        layouts.push(Row::of(
            words::keyboard_of_machine(),
            words::keyboard_layout_search(),
            Element::apart(
                12,
                vec![
                    in_a_card::words(words::keyboard_of_machine(), ""),
                    in_a_card::small(words::keyboard_default(), Tone::Faint),
                ],
            ),
        ));
    }

    layouts.push(Row::of(
        words::keyboard_add_layout(),
        words::keyboard_layout_search(),
        in_a_card::adding("add a layout", words::keyboard_add_layout(), LAYOUT),
    ));

    if used.len() > 1 {
        layouts.push(option(
            sheet,
            words::keyboard_switch_layouts(),
            "",
            &SWITCHES,
            &[SWITCHING],
        ));
    }

    layouts
}

fn trying(tried: &str) -> Row {
    const WIDE: f32 = 232.0;

    let name = words::keyboard_try();
    let typed = field(
        "keys that are tried",
        tried,
        words::keyboard_hold_a_key(),
        Message::KeysTried,
    );

    Row::of(
        name,
        "",
        Element::apart(
            12,
            vec![
                in_a_card::words(name, ""),
                Element::at_most(WIDE, Element::Typing(typed)),
            ],
        ),
    )
}

fn board(options: &[String]) -> Element<Message> {
    const KEY: f32 = 31.0;
    const BETWEEN: f32 = 4.0;
    const ABOVE: f32 = 14.0;
    const WHOLE: f32 = 37.0;
    const ROUND: f32 = 5.0;
    const UNITS: f32 = 15.0;

    let lit = lit_keys(options);
    let tall = 2.0 * ABOVE + KEYS.len() as f32 * KEY + (KEYS.len() - 1) as f32 * BETWEEN;

    scenes::plain(tall, move |within, on| {
        let gap = on.of(BETWEEN);
        let unit = on.of(WHOLE).min((within.width - on.of(ABOVE)) / UNITS);

        let wide = UNITS * unit - gap;
        let wear = *on.wear;
        let left = (within.x + (within.width - wide) / 2.0).round();

        for (line, keys) in KEYS.iter().enumerate() {
            let top = within.y + on.of(ABOVE) + line as f32 * (on.of(KEY) + gap);
            let mut along = 0.0;

            for (name, units) in *keys {
                let from = (left + along * unit).round();

                along += units;

                let to = (left + along * unit - gap).round();
                let key = Rect::new(from, top, to - from, on.of(KEY));
                let does = lit.iter().find(|(lit, _)| lit == name);
                let said = match does {
                    Some((_, said)) => said,
                    None => name.trim_end_matches(OF_THE_RIGHT),
                };
                let (ground, ink) = if does.is_some() {
                    (mixed(wear.ground, wear.accent, 0.24), wear.accent_ink)
                } else {
                    (wear.raised, wear.faint)
                };

                let wanted = on.measure.width_in(Size::OfAPicture, said) + on.of(4.0);
                let size = if wanted > key.width {
                    Size::OfASmallPicture
                } else {
                    Size::OfAPicture
                };
                let letters = Ink::of(ink, ground).sized(size);
                let letters = if does.is_some() {
                    letters.bold()
                } else {
                    letters
                };

                on.fill(key, ground, on.of(ROUND));
                on.middle(key, said, letters);
            }
        }
    })
}

fn lit_keys(options: &[String]) -> Vec<(&'static str, &'static str)> {
    let mut lit: Vec<(&'static str, &'static str)> = Vec::new();

    for option in options {
        let keys: &[(&'static str, &'static str)] = match option.as_str() {
            "ctrl:nocaps" => &[("Caps", "Ctrl")],
            "caps:escape" => &[("Caps", "Esc")],
            "caps:none" => &[("Caps", "–")],
            "grp:alt_shift_toggle" => &[("Alt", "Alt"), ("Shift", "Shift")],
            "grp:win_space_toggle" => &[("Super", "Super"), ("", "")],
            "grp:shifts_toggle" => &[("Shift", "Shift"), ("Shift>", "Shift")],
            "grp:caps_toggle" => &[("Caps", "Caps")],
            "compose:ralt" => &[("Alt>", "Compose")],
            "compose:rctrl" => &[("Ctrl>", "Compose")],
            "compose:menu" => &[("Menu", "Compose")],
            "compose:caps" => &[("Caps", "Compose")],
            _ => &[],
        };

        lit.extend(keys);
    }

    lit
}

fn without(place: usize) -> Change {
    Change::by(move |settings| {
        let mut used = settings.keyboard.layouts();

        if used.len() > 1 && place < used.len() {
            used.remove(place);
            use_these(&mut settings.keyboard, &used);
        }
    })
}

fn moved(place: usize, to: usize) -> Change {
    Change::by(move |settings| {
        let mut used = settings.keyboard.layouts();

        if place < used.len() && to < used.len() {
            let one = used.remove(place);

            used.insert(to, one);
            use_these(&mut settings.keyboard, &used);
        }
    })
}

fn row_of(place: usize, used: &(String, String), count: usize, known: &[Layout]) -> Row {
    let name = name_of(used, known);
    let entry = |icon, text: &str, change: Change| Entry {
        means: change.into(),
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };
    let first = (place > 0).then(|| {
        entry(
            Icon::Check,
            words::keyboard_start_with_it(),
            moved(place, 0),
        )
    });
    let remove = (count > 1).then(|| entry(Icon::Trash, words::take_it_away(), without(place)));

    let others: Vec<Entry<Message>> = first.into_iter().chain(remove).collect();
    let told = (place == 0).then(|| in_a_card::small(words::keyboard_default(), Tone::Faint));
    let more = if others.is_empty() {
        in_a_card::taking_away(words::keyboard_last_layout(), None)
    } else {
        in_a_card::more(words::keyboard_more_of_a_layout(), vec![others.clone()])
    };

    let row = Carried {
        key: format!("layout {} {}", used.0, used.1),
        name: name.clone(),
        lead: None,
        end: told.into_iter().chain([more]).collect(),
        means: None,
        place,
        last: count.saturating_sub(1),
        others,
    };
    let element = row.element(Rc::new(move |to| moved(place, to).into()));

    Row::of(&name, words::keyboard_layout_search(), element)
}

fn option(
    sheet: &mut Sheet,
    name: &str,
    about: &str,
    options: &'static [(Said, &'static str)],
    kinds: &'static [&'static str],
) -> Row {
    let is_of_it = |option: &str| kinds.iter().any(|kind| option.starts_with(kind));
    let now = sheet
        .now(|settings: &mut Settings| &mut settings.keyboard.options)
        .into_iter()
        .find(|option| is_of_it(option))
        .unwrap_or_default();
    let changed = |value: &'static str| {
        Change::by(move |settings| {
            let kept = &mut settings.keyboard.options;

            kept.retain(|option| !kinds.iter().any(|kind| option.starts_with(kind)));

            if !value.is_empty() {
                kept.push(value.to_owned());
            }
        })
    };

    let chosen = options.iter().position(|(_, value)| *value == now);
    let named = options
        .iter()
        .map(|(name, value)| (name().to_owned(), changed(value).into()))
        .collect();

    let control = value_of(named, chosen);
    let undo = (!now.is_empty()).then(|| changed("").into());

    Row::of(name, about, Element::setting(name, about, control, undo))
}

#[cfg(test)]
mod tests {
    use vde_config::{Layout, Settings};

    use super::{added, first, row_of, without};
    use crate::words;

    #[test]
    fn the_last_layout_stays_and_its_button_says_why() {
        let mut settings = Settings::default();

        settings.keyboard.layout = Some("us,pl".to_owned());
        without(1).make(&mut settings);

        assert_eq!(settings.keyboard.layout.as_deref(), Some("us"));

        without(0).make(&mut settings);

        assert_eq!(settings.keyboard.layout.as_deref(), Some("us"));

        let layout = ("us".to_owned(), String::new());
        let last = format!("{:?}", row_of(0, &layout, 1, &[]).element);
        let one_of_two = format!("{:?}", row_of(0, &layout, 2, &[]).element);

        assert!(last.contains(words::keyboard_last_layout()));
        assert!(!one_of_two.contains(words::keyboard_last_layout()));
        assert!(one_of_two.contains(words::keyboard_more_of_a_layout()));
    }

    #[test]
    fn layouts_are_listed_by_name_and_added_with_their_variant() {
        let layouts = Layout::listed_in(
            "! model\n  pc105  Generic\n\n! layout\n  us  English (US)\n  it  Italian\n\n\
             ! variant\n  intl  us: English (US, intl.)\n\n! option\n  grp  Switching\n",
        );
        let named = |name: &str| -> Layout {
            layouts
                .iter()
                .find(|layout| layout.name == name)
                .cloned()
                .unwrap()
        };
        let mut settings = Settings::default();

        assert_eq!(layouts.len(), 3);

        added(&named("Italian")).make(&mut settings);

        assert_eq!(settings.keyboard.layout.as_deref(), Some("it"));
        assert_eq!(settings.keyboard.variant, "");

        added(&named("English (US, intl.)")).make(&mut settings);

        assert_eq!(settings.keyboard.layout.as_deref(), Some("it,us"));
        assert_eq!(settings.keyboard.variant, ",intl");
        assert_eq!(settings.keyboard.layouts().len(), 2);
    }

    #[test]
    fn the_layout_one_starts_with_takes_the_place_of_the_first_and_loses_no_other() {
        let layout = |name: &str| (name.to_owned(), String::new());
        let mut settings = Settings::default();

        for (chosen, layouts) in [("de", "de"), ("pl", "pl"), ("us", "us,pl")] {
            if chosen == "us" {
                added(&Layout {
                    name: "English (US)".to_owned(),
                    layout: "us".to_owned(),
                    variant: String::new(),
                })
                .make(&mut settings);
            }

            first(layout(chosen), settings.keyboard.layouts()).make(&mut settings);

            assert_eq!(settings.keyboard.layout.as_deref(), Some(layouts));
        }
    }
}
