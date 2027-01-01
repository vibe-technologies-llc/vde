use vde_config::{Clipboard, Keyboard, Layout, Settings};
use vde_toolkit::{Drops, Element, Setting, widgets::Icon};
use vde_words::common;

use crate::{
    SettingsApp,
    sheet::{Change, Reach, Row, Sheet},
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
    let mut layouts: Vec<Row> = used
        .iter()
        .enumerate()
        .map(|(place, one)| row_of(place, one, used.len() > 1, &app.choices.layouts))
        .collect();
    let of_the_machine = if used.is_empty() {
        words::keyboard_of_machine()
    } else {
        words::keyboard_first_starts()
    };

    layouts.push(Row::of(
        words::keyboard_add_layout(),
        of_the_machine,
        Element::setting(
            words::keyboard_add_layout(),
            of_the_machine,
            Setting::Drops {
                text: words::choose().to_owned(),
                drops: Drops::Leaf(LAYOUT),
            },
            None,
        ),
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

    let special = vec![
        option(
            sheet,
            words::keyboard_compose_key(),
            words::keyboard_compose_key_about(),
            &COMPOSES,
            &[COMPOSING],
        ),
        option(sheet, words::keyboard_caps_writes(), "", &CAPITALS, &CAPS),
        sheet.switch(words::keyboard_num_lock(), "", |settings| {
            &mut settings.keyboard.locks_numbers
        }),
    ];
    let repeats = vec![
        sheet.number(
            words::keyboard_repeat_after(),
            words::keyboard_repeat_after_about(),
            Reach {
                least: Keyboard::SHORTEST_WAIT,
                most: Keyboard::LONGEST_WAIT,
                step: 10.0,
                unit: "ms",
            },
            |settings| &mut settings.keyboard.repeats_after,
        ),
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

    sheet.group(words::keyboard_group_layouts(), layouts);
    sheet.group(words::keyboard_group_special(), special);
    sheet.group(words::keyboard_group_held(), repeats);
    sheet.group(words::clipboard(), clipboard);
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

fn row_of(place: usize, used: &(String, String), can_be_removed: bool, known: &[Layout]) -> Row {
    let name = name_of(used, known);
    let first = Change::by(move |settings| {
        let mut used = settings.keyboard.layouts();

        if place < used.len() {
            used.swap(0, place);
        }

        use_these(&mut settings.keyboard, &used);
    });
    let mut parts = vec![Element::text(name.clone()), Element::Spread];

    if place > 0 {
        parts.push(Element::button(
            words::keyboard_start_with_it(),
            first.into(),
        ));
    }

    let told = if can_be_removed {
        words::take_it_away()
    } else {
        words::keyboard_last_layout()
    };
    let remove = can_be_removed.then(|| without(place).into());

    parts.push(Element::icon(Icon::Trash, remove).told(told));
    Row::of(&name, words::keyboard_layout_search(), Element::row(parts))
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

    let control = Setting::Choice {
        chosen: options.iter().position(|(_, value)| *value == now),
        options: options
            .iter()
            .map(|(name, value)| (name().to_owned(), changed(value).into()))
            .collect(),
    };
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
        let last = format!("{:?}", row_of(0, &layout, false, &[]).element);
        let one_of_two = format!("{:?}", row_of(0, &layout, true, &[]).element);

        assert!(last.contains(words::keyboard_last_layout()));
        assert!(one_of_two.contains(words::take_it_away()));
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
