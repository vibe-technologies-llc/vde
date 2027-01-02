use vde_config::{Lid, WhenEmpty};
use vde_status::PowerProfiles;
use vde_toolkit::{
    Area, Element, Setting, Tone, Wide, in_a_card,
    widgets::{Icon, Rect},
};
use vde_words::common;

use crate::{
    Message, SettingsApp, scenes,
    sheet::{Change, Lens, Row, Sheet, only_the_value, value_of},
    words,
};

const SCREEN_MINUTES: [u32; 9] = [1, 2, 5, 10, 15, 30, 45, 60, 120];
const SLEEP_MINUTES: [u32; 9] = [5, 10, 15, 20, 30, 45, 60, 90, 120];

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    if let Some(profiles) = app
        .power_profiles
        .as_ref()
        .filter(|profiles| !profiles.offered.is_empty())
    {
        const BELOW: f32 = 8.0;

        sheet.picture(
            words::rest_power_profile(),
            BELOW,
            profiles_to_pick(profiles),
        );
        sheet.found(words::rest_power_profile(), vec![profile_row(profiles)]);
    }

    if app.has_a_battery {
        in_columns(sheet, app);
    } else {
        let sleep = of_the_sleep(sheet);

        sheet.group(words::rest_group_screen_and_sleep(), sleep);
    }

    let laptop = of_a_laptop(sheet, app);

    if !laptop.is_empty() {
        sheet.group(words::rest_group_laptop(), laptop);
    }

    let lock = of_the_lock(sheet);

    sheet.group(words::rest_group_lock(), lock);
}

fn sign_of(profile: &str) -> Icon {
    match profile {
        "power-saver" => Icon::Leaf,
        "performance" => Icon::Gauge,
        _ => Icon::Scales,
    }
}

fn profiles_to_pick(profiles: &PowerProfiles) -> Element<Message> {
    const LEAST_WIDE: f32 = 120.0;
    const TALL: f32 = 36.0;
    const SIGN: f32 = 22.0;
    const ABOVE: f32 = 11.0;
    const BELOW: f32 = 10.0;

    let all: Vec<Element<Message>> = profiles
        .offered
        .iter()
        .map(|profile| {
            let is_chosen = *profile == profiles.active;
            let sign = sign_of(profile);

            scenes::pick_with_room_below(
                PowerProfiles::label_of(profile),
                (TALL, BELOW),
                is_chosen,
                Message::ChooseProfile(profile.clone()),
                move |within, on| {
                    let ink = if is_chosen {
                        on.wear.accent_ink
                    } else {
                        on.wear.faint
                    };
                    let behind = on.wear.ground;
                    let at = Rect {
                        y: within.y + on.of(ABOVE),
                        height: on.of(SIGN),
                        ..within
                    };

                    on.icon_within(at, SIGN, sign, ink, behind);
                },
            )
        })
        .collect();

    Element::Wrapped(all.len(), LEAST_WIDE, all)
}

fn profile_row(profiles: &PowerProfiles) -> Row {
    let chosen = profiles
        .offered
        .iter()
        .position(|profile| *profile == profiles.active);
    let options = profiles
        .offered
        .iter()
        .map(|profile| {
            (
                PowerProfiles::label_of(profile).to_owned(),
                Message::ChooseProfile(profile.clone()),
            )
        })
        .collect();

    Row::of(
        words::rest_power_profile(),
        "",
        Element::setting(
            words::rest_power_profile(),
            "",
            Setting::Choice { chosen, options },
            None,
        ),
    )
}

fn of_the_screens(sheet: &mut Sheet) -> Row {
    sheet.drops(
        words::rest_turn_screens_off(),
        "",
        minutes(&SCREEN_MINUTES),
        |settings| &mut settings.rest.darkens_after,
    )
}

fn asleep(sheet: &mut Sheet, name: &str, lens: impl Lens<u32>) -> Row {
    sheet.drops(name, "", minutes(&SLEEP_MINUTES), lens)
}

fn of_the_sleep(sheet: &mut Sheet) -> Vec<Row> {
    vec![
        of_the_screens(sheet),
        asleep(sheet, words::rest_go_to_sleep(), |settings| {
            &mut settings.rest.sleeps_on_power
        }),
    ]
}

fn screens_on_battery(app: &SettingsApp) -> Row {
    let now = app
        .settings
        .rest
        .darkens_after_on_battery
        .unwrap_or(app.settings.rest.darkens_after);
    let choices = minutes(&SCREEN_MINUTES);

    let chosen = choices.iter().position(|(_, value)| *value == now);
    let options = choices
        .into_iter()
        .map(|(label, value)| {
            (
                label,
                Change::by(move |settings| {
                    settings.rest.darkens_after_on_battery = Some(value);
                })
                .into(),
            )
        })
        .collect();
    let undo = app
        .settings
        .rest
        .darkens_after_on_battery
        .is_some()
        .then(|| Change::by(|settings| settings.rest.darkens_after_on_battery = None).into());

    Row::of(
        words::rest_screens_on_battery(),
        "",
        Element::setting(
            words::rest_screens_on_battery(),
            "",
            value_of(options, chosen),
            undo,
        ),
    )
}

fn in_columns(sheet: &mut Sheet, app: &SettingsApp) {
    const WIDE: f32 = 168.0;
    const NARROW: f32 = 124.0;
    const BETWEEN: u16 = 12;

    let column = if app.is_narrow() { NARROW } else { WIDE };
    let in_a_column = |key: &str, inner| {
        Element::from(Area {
            wide: Wide::Fixed(column),
            ..Area::of(
                format!("column {key}"),
                Element::apart(0, vec![Element::Spread, inner]),
            )
        })
    };
    let screen_on_battery = screens_on_battery(app);
    let screen_plugged_in = sheet.drops(
        words::rest_screens_plugged_in(),
        "",
        minutes(&SCREEN_MINUTES),
        |settings| &mut settings.rest.darkens_after,
    );
    let on_battery = asleep(sheet, words::rest_sleep_on_battery(), |settings| {
        &mut settings.rest.sleeps_on_battery
    });
    let plugged_in = asleep(sheet, words::rest_sleep_plugged_in(), |settings| {
        &mut settings.rest.sleeps_on_power
    });

    let head = Row::of(
        "",
        "",
        Element::apart(
            BETWEEN,
            vec![
                Element::Spread,
                in_a_column(
                    "battery",
                    in_a_card::small(words::rest_on_battery(), Tone::Faint),
                ),
                in_a_column(
                    "power",
                    in_a_card::small(words::rest_plugged_in(), Tone::Faint),
                ),
            ],
        ),
    );
    let screens = Row::of(
        "",
        "",
        Element::apart(
            BETWEEN,
            vec![
                in_a_card::words(words::rest_turn_screens_off(), ""),
                in_a_column("screens on battery", only_the_value(&screen_on_battery)),
                in_a_column("screens plugged in", only_the_value(&screen_plugged_in)),
            ],
        ),
    );
    let sleep = Row::of(
        "",
        "",
        Element::apart(
            BETWEEN,
            vec![
                in_a_card::words(words::rest_go_to_sleep(), ""),
                in_a_column("sleep on battery", only_the_value(&on_battery)),
                in_a_column("sleep plugged in", only_the_value(&plugged_in)),
            ],
        ),
    );

    sheet.group(
        words::rest_group_screen_and_sleep(),
        vec![head, screens, sleep],
    );
    sheet.found(
        words::rest_group_screen_and_sleep(),
        vec![screen_on_battery, screen_plugged_in, on_battery, plugged_in],
    );
}

fn of_a_laptop(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    let mut rows = Vec::new();

    if app.has_a_lid {
        rows.extend(lid(sheet));
    }

    if app.has_a_battery {
        rows.push(battery(sheet, app.can_hibernate));
    }

    rows
}

fn battery(sheet: &mut Sheet, can_hibernate: bool) -> Row {
    let mut options = vec![(common::sleep().to_owned(), WhenEmpty::Sleep)];

    if can_hibernate {
        options.push((words::rest_hibernate().to_owned(), WhenEmpty::Hibernate));
    }

    options.push((words::nothing().to_owned(), WhenEmpty::Nothing));

    sheet.drops(
        words::rest_battery_empty(),
        words::rest_battery_empty_about(),
        options,
        |settings| &mut settings.rest.when_empty,
    )
}

fn lid(sheet: &mut Sheet) -> [Row; 2] {
    let actions = [
        (common::sleep(), Lid::Sleep),
        (common::lock(), Lid::Lock),
        (words::rest_turn_screens_off(), Lid::ScreensOff),
        (words::nothing(), Lid::Nothing),
    ]
    .into_iter()
    .map(|(name, action)| (name.to_owned(), action))
    .collect();

    [
        sheet.drops(words::rest_lid_closes(), "", actions, |settings| {
            &mut settings.rest.lid
        }),
        sheet
            .switch(
                words::rest_ignore_lid_with_screen(),
                words::rest_ignore_lid_with_screen_about(),
                |settings| &mut settings.rest.ignores_lid_with_screen,
            )
            .briefly(),
    ]
}

pub fn locks_with_the_screens(sheet: &mut Sheet) -> Row {
    sheet.switch(
        words::rest_lock_when_off(),
        words::rest_lock_when_off_about(),
        |settings| &mut settings.rest.locks,
    )
}

fn of_the_lock(sheet: &mut Sheet) -> Vec<Row> {
    vec![
        locks_with_the_screens(sheet),
        sheet
            .switch(
                words::rest_shows_what_plays(),
                words::rest_shows_what_plays_about(),
                |settings| &mut settings.rest.shows_what_plays,
            )
            .briefly(),
        sheet.switch(
            words::rest_lock_when_left(),
            words::rest_lock_when_left_about(),
            |settings| &mut settings.rest.locks_when_left,
        ),
    ]
}

fn minutes(choices: &[u32]) -> Vec<(String, u32)> {
    [(words::never().to_owned(), 0)]
        .into_iter()
        .chain(
            choices
                .iter()
                .copied()
                .map(|count| (words::rest_after_minutes(count), count)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;
    use vde_status::PowerProfiles;

    use super::fill;
    use crate::{
        SettingsApp,
        sheet::{Body, Sheet},
    };

    fn group_names(app: &SettingsApp) -> Vec<String> {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app);

        let mut names: Vec<String> = sheet.groups.into_iter().map(|group| group.name).collect();

        names.dedup();
        names
    }

    #[test]
    fn power_profiles_are_shown_only_when_the_service_is_present() {
        let without = SettingsApp {
            settings: Settings::default(),
            has_a_battery: true,
            has_a_lid: true,
            ..SettingsApp::default()
        };

        assert_eq!(
            group_names(&without),
            ["Screen and sleep", "Laptop", "Lock screen"]
        );

        let with = SettingsApp {
            power_profiles: Some(PowerProfiles {
                active: "balanced".to_owned(),
                offered: vec!["power-saver".to_owned(), "balanced".to_owned()],
            }),
            ..without
        };

        assert_eq!(
            group_names(&with),
            ["Power profile", "Screen and sleep", "Laptop", "Lock screen"]
        );

        let mut sheet = Sheet::of(&with.settings);

        fill(&mut sheet, &with);

        let is_found = sheet.groups.iter().any(|group| match &group.body {
            Body::Rows(rows) => rows.iter().any(|row| row.is_about(&["profile".to_owned()])),
            Body::Free(_) => false,
        });

        assert!(is_found);
    }

    #[test]
    fn what_a_machine_has_not_got_is_not_offered() {
        let on_a_desk = SettingsApp {
            settings: Settings::default(),
            ..SettingsApp::default()
        };

        assert_eq!(group_names(&on_a_desk), ["Screen and sleep", "Lock screen"]);
    }
}
