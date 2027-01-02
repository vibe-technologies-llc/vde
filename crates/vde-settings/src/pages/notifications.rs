use jiff::{ZonedDateTime, civil::Weekday as CivilWeekday};
use vde_config::{Corner, Notifiers, OfDay, Weekday};
use vde_dates::{Dates, is_quiet_at, quiet_hours_change_after};
use vde_toolkit::{
    Element, Setting, Stroke, Tone,
    widgets::{Icon, Ink, Rect, Size, Sketch, mixed},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    pages::times::Moment,
    scenes::Scene,
    sheet::{Change, Head, Reach, Row, Sheet, only_a_switch},
    words,
};

const NOTE: (f32, f32) = (270.0, 60.0);

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW_THE_SCENE: f32 = 12.0;
    const BELOW: f32 = 16.0;

    sheet.picture("", BELOW_THE_SCENE, scene(app));
    sheet.picture(
        "",
        BELOW,
        Element::prose(words::notifications_click_a_corner(), Tone::Faint),
    );

    let quiet = quiet_row(sheet, app);
    let quiet_hours = quiet_hours_rows(sheet, app);

    sheet.group("", vec![quiet]);
    sheet.group("", quiet_hours);

    let corners = [
        (words::corner_top_left(), Corner::TopLeft),
        (words::edge_top(), Corner::Top),
        (words::corner_top_right(), Corner::TopRight),
        (words::corner_bottom_left(), Corner::BottomLeft),
        (words::edge_bottom(), Corner::Bottom),
        (words::corner_bottom_right(), Corner::BottomRight),
    ]
    .into_iter()
    .map(|(name, corner)| (name.to_owned(), corner))
    .collect();
    let mut rows = vec![
        sheet.drops(words::place(), "", corners, |settings| {
            &mut settings.notifications.corner
        }),
        sheet
            .number(
                words::notifications_stay_for(),
                words::notifications_stay_for_about(),
                Reach {
                    least: 0,
                    most: 60,
                    step: 1.0,
                    unit: "s",
                },
                |settings| &mut settings.notifications.seconds,
            )
            .briefly(),
        sheet
            .number(
                words::notifications_at_once(),
                words::notifications_at_once_about(),
                Reach {
                    least: 1,
                    most: 20,
                    step: 1.0,
                    unit: "",
                },
                |settings| &mut settings.notifications.at_most,
            )
            .briefly(),
        sheet
            .switch(
                words::notifications_sounds(),
                words::notifications_sounds_about(),
                |settings| &mut settings.notifications.sounds,
            )
            .briefly(),
    ];

    if app
        .choices
        .sound_themes
        .iter()
        .any(|theme| !theme.is_the_usual())
    {
        rows.push(sound_theme_row(sheet, app).briefly());
    }

    let programs = programs_of(&app.notifiers, &app.settings.notifications.silenced);
    let by_program = if programs.is_empty() {
        vec![Row::of(
            words::notifications_none_yet(),
            words::notifications_none_yet_about(),
            Element::setting(
                words::notifications_none_yet(),
                words::notifications_none_yet_about(),
                Setting::Told(String::new()),
                None,
            ),
        )]
    } else {
        programs
            .into_iter()
            .map(|program| row_of(program, app))
            .collect()
    };

    sheet.group("", rows);
    sheet.group(words::programs(), by_program);
}

fn quiet_row(sheet: &mut Sheet, app: &SettingsApp) -> Row {
    let is_quiet = app.settings.notifications.is_quiet;
    let turned = Change::to(|settings| &mut settings.notifications.is_quiet, !is_quiet);

    let switch = only_a_switch(common::do_not_disturb(), is_quiet, turned.into());
    let rows = vec![
        sheet
            .switch(
                words::notifications_quiet_while_filmed(),
                words::notifications_quiet_while_filmed_about(),
                |settings| &mut settings.notifications.quiet_while_filmed,
            )
            .shown_as(words::notifications_while_filmed())
            .briefly(),
        sheet
            .switch(
                words::notifications_quiet_in_full_screen(),
                words::notifications_quiet_in_full_screen_about(),
                |settings| &mut settings.notifications.quiet_in_full_screen,
            )
            .shown_as(words::notifications_in_full_screen()),
    ];

    Row::opening(
        Head::of(
            common::do_not_disturb(),
            words::notifications_quiet_about(),
            vec![switch],
        )
        .with_a_sign(Icon::Hushed),
        app.fold("do not disturb"),
        rows,
    )
}

fn quiet_hours_rows(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    let about = quiet_hours_about(app, &ZonedDateTime::now());
    let mut rows = vec![
        sheet.switch(words::notifications_quiet_hours(), &about, |settings| {
            &mut settings.notifications.quiet_hours.is_on
        }),
    ];

    if app.settings.notifications.quiet_hours.is_on {
        rows.push(Moment::QuietFrom.row(sheet, &app.settings));
        rows.push(Moment::QuietUntil.row(sheet, &app.settings));
        rows.push(quiet_days_row(app));
    }

    rows
}

fn quiet_hours_about(app: &SettingsApp, now: &ZonedDateTime) -> String {
    let hours = &app.settings.notifications.quiet_hours;

    if is_quiet_at(hours, now)
        && let Some(until) = quiet_hours_change_after(hours, now)
    {
        let dates = Dates::of_the_person(app.settings.time.hours);
        let time = until.to_zoned_datetime(now.time_zone().clone()).time();

        return words::notifications_quiet_hours_active(dates.time(time));
    }

    words::notifications_quiet_hours_about().to_owned()
}

fn quiet_days_row(app: &SettingsApp) -> Row {
    let time = app.settings.time;
    let dates = Dates::of_the_person(time.hours).beginning_on(time.week_begins);
    let begins = dates.begins_on();
    let chosen = &app.settings.notifications.quiet_hours.days;

    let options = (0..7)
        .map(|offset| {
            let civil = begins.wrapping_add(offset);
            let day = from_civil_weekday(civil);
            let is_chosen = chosen.contains(&day);
            let means = Change::by(move |settings| {
                let days = &mut settings.notifications.quiet_hours.days;

                if days.contains(&day) {
                    days.retain(|kept| *kept != day);
                } else {
                    days.push(day);
                }
            });

            (
                dates.short_name_of_the_day(civil).to_owned(),
                is_chosen,
                means.into(),
            )
        })
        .collect();

    Row::of(
        words::notifications_quiet_days(),
        "",
        Element::setting(
            words::notifications_quiet_days(),
            "",
            Setting::Several { options },
            None,
        ),
    )
}

const fn from_civil_weekday(day: CivilWeekday) -> Weekday {
    match day {
        CivilWeekday::Monday => Weekday::Monday,
        CivilWeekday::Tuesday => Weekday::Tuesday,
        CivilWeekday::Wednesday => Weekday::Wednesday,
        CivilWeekday::Thursday => Weekday::Thursday,
        CivilWeekday::Friday => Weekday::Friday,
        CivilWeekday::Saturday => Weekday::Saturday,
        CivilWeekday::Sunday => Weekday::Sunday,
    }
}

fn place_of(corner: Corner, within: Rect, size: (f32, f32), on: &Sketch<'_>) -> Rect {
    const AWAY: f32 = 14.0;
    const FOOT: f32 = 40.0;

    let (wide, tall) = (on.of(size.0), on.of(size.1));
    let (away, foot) = (on.of(AWAY), on.of(FOOT));

    let x = match corner {
        Corner::TopLeft | Corner::BottomLeft => within.x + away,
        Corner::Top | Corner::Bottom => (within.x + (within.width - wide) / 2.0).round(),
        Corner::TopRight | Corner::BottomRight => within.right() - away - wide,
    };
    let y = match corner {
        Corner::TopLeft | Corner::Top | Corner::TopRight => within.y + away,
        _ => within.bottom() - foot - tall,
    };

    Rect::new(x, y, wide, tall)
}

fn corner_at(across: f32, down: f32) -> Corner {
    const THIRD: f32 = 1.0 / 3.0;

    match (down < 0.5, across < THIRD, across > 2.0 * THIRD) {
        (true, true, _) => Corner::TopLeft,
        (true, _, true) => Corner::TopRight,
        (true, ..) => Corner::Top,
        (false, true, _) => Corner::BottomLeft,
        (false, _, true) => Corner::BottomRight,
        (false, ..) => Corner::Bottom,
    }
}

fn scene(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 232.0;
    const BAR: f32 = 0.56;
    const GHOST: (f32, f32) = (190.0, 46.0);
    const NARROW_GHOST: (f32, f32) = (110.0, 46.0);
    const BETWEEN: f32 = 8.0;
    const EVERY: [Corner; 6] = [
        Corner::TopLeft,
        Corner::Top,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::Bottom,
        Corner::BottomRight,
    ];

    let now = app.settings.notifications.corner;
    let ghost = if app.is_narrow() { NARROW_GHOST } else { GHOST };
    let dates = Dates::of_the_person(app.settings.time.hours);
    let notes = [
        (
            app.faces.named(vde_programs::own_icons::PDF),
            words::notifications_sample_first(),
            words::notifications_sample_first_text(dates.time_of_day(OfDay::at(18, 4))),
        ),
        (
            app.faces.named(vde_programs::own_icons::FETCH),
            words::notifications_sample_second(),
            words::notifications_sample_second_text().to_owned(),
        ),
    ];

    let drawn = Scene::of(app).view(TALL, move |scene, within, on| {
        let text = on.wear.text;

        for corner in EVERY.into_iter().filter(|corner| *corner != now) {
            let at = place_of(corner, within, ghost, on);
            let (radius, edge) = (on.of(10.0), on.of(1.25).max(on.thin()));

            on.border(at, mixed(on.wear.floor, text, 0.32), radius, edge);
        }

        let is_at_the_top = matches!(now, Corner::TopLeft | Corner::Top | Corner::TopRight);
        let first = place_of(now, within, NOTE, on);

        for (place, (face, title, text)) in notes.iter().enumerate() {
            let away = place as f32 * (on.of(NOTE.1) + on.of(BETWEEN));
            let at = first.moved(0.0, if is_at_the_top { away } else { -away });

            draw_a_note(at, (face.as_ref(), title, text), on);
        }

        scene.bar_within(within, BAR, on);
    });

    drawn
        .stroked(|stroke| match stroke {
            Stroke::Begins { across, down } => Message::Change(Change::to(
                |settings| &mut settings.notifications.corner,
                corner_at(across, down),
            )),
            _ => Message::Ready,
        })
        .spoken(words::place())
}

fn draw_a_note(
    at: Rect,
    (face, title, text): (Option<&vde_core::Picture>, &str, &str),
    on: &mut Sketch<'_>,
) {
    const AROUND: f32 = 12.0;
    const FACE: f32 = 24.0;
    const LINE: f32 = 18.0;

    let wear = *on.wear;
    let (radius, thin) = (on.of(10.0), on.thin());
    let around = on.of(AROUND);
    let side = on.of(FACE);

    on.shade(at, on.of(18.0), 0.3);
    on.fill(at, wear.bar, radius);
    on.border(at, wear.line, radius, thin);

    if let Some(face) = face {
        let within = Rect {
            x: at.x + around,
            width: side,
            ..at
        };

        on.picture_amid(within, side, face);
    }

    let left = at.x + 2.0 * around + side;
    let line = Rect::new(
        left,
        at.y + (at.height / 2.0 - on.of(LINE)).round(),
        at.right() - around - left,
        on.of(LINE),
    );
    let below = line.moved(0.0, on.of(LINE));
    let now = Ink::of(wear.faint, wear.bar).sized(Size::Small);

    let taken = on.right(line, words::notifications_sample_now(), now);

    on.left(
        Rect {
            width: line.width - taken - around,
            ..line
        },
        title,
        Ink::of(wear.text, wear.bar).bold(),
    );
    on.left(
        below,
        text,
        Ink::of(mixed(wear.bar, wear.text, 0.78), wear.bar).sized(Size::Small),
    );
}

fn sound_theme_row(sheet: &mut Sheet, app: &SettingsApp) -> Row {
    let chosen = &app.settings.notifications.sound_theme;
    let mut themes: Vec<(String, Option<String>)> =
        vec![(words::quality_as_usual().to_owned(), None)];

    themes.extend(
        app.choices
            .sound_themes
            .iter()
            .filter(|theme| !theme.is_the_usual())
            .map(|theme| (theme.name.clone(), Some(theme.id.clone()))),
    );

    if let Some(gone) = chosen.clone().filter(|chosen| {
        themes
            .iter()
            .all(|(_, theme)| theme.as_ref() != Some(chosen))
    }) {
        themes.push((gone.clone(), Some(gone)));
    }

    sheet.drops(
        words::notifications_sound_theme(),
        words::notifications_sound_theme_about(),
        themes,
        |settings| &mut settings.notifications.sound_theme,
    )
}

fn programs_of(notifiers: &Notifiers, silenced: &[String]) -> Vec<String> {
    let mut programs = notifiers.clone();

    for program in silenced {
        programs.add(program);
    }

    programs.all()
}

fn row_of(program: String, app: &SettingsApp) -> Row {
    let is_silenced = app.settings.notifications.is_silenced(&program);
    let about = if is_silenced {
        words::notifications_quiet_about()
    } else {
        ""
    };
    let turned = {
        let program = program.clone();

        Change::by(move |settings| {
            settings.notifications.silence(&program, !is_silenced);
        })
    };
    Row::of(
        &program,
        about,
        app.faces.in_a_card_beside(
            app.shortcuts.program_called(&program),
            Element::setting(
                &program,
                "",
                Setting::Switch {
                    is_on: !is_silenced,
                    turned: turned.into(),
                },
                None,
            ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use vde_config::{Notifiers, Settings};
    use vde_toolkit::{Element, Setting};

    use super::{CivilWeekday, Dates, fill, programs_of, quiet_days_row};
    use crate::{Message, SettingsApp, sheet::Body};

    #[test]
    fn known_and_silenced_programs_are_listed_together_and_searchable() {
        let mut notifiers = Notifiers::default();
        let mut settings = Settings::default();

        notifiers.add("Mail");
        notifiers.add("Chat");
        settings.notifications.silence("chat", true);
        settings.notifications.silence("Calendar", true);

        assert_eq!(
            programs_of(&notifiers, &settings.notifications.silenced),
            ["Calendar", "Chat", "Mail"]
        );

        let app = SettingsApp {
            notifiers,
            settings: settings.clone(),
            ..SettingsApp::default()
        };
        let mut sheet = crate::sheet::Sheet::of(&settings);

        fill(&mut sheet, &app);

        let group = sheet.groups.last().unwrap();
        let programs = match &group.body {
            Body::Rows(rows) => rows,
            Body::Free(_) => panic!("program switches must be searchable rows"),
        };

        assert_eq!(group.name, "Apps");
        assert_eq!(programs.len(), 3);
        assert!(
            programs
                .iter()
                .any(|row| row.is_about(&["mail".to_owned()]))
        );
        assert!(
            programs
                .iter()
                .any(|row| row.is_about(&["calendar".to_owned()]))
        );

        for row in programs {
            let Element::Several(_, parts) = &row.element else {
                panic!("each program row must begin with its icon");
            };
            let Some(Element::Setting {
                name,
                control: Setting::Switch { is_on, turned },
                ..
            }) = parts.last()
            else {
                panic!("each program row must hold a switch");
            };
            let Message::Change(change) = turned else {
                panic!("switching a program must change the settings");
            };

            if name == "Mail" {
                assert!(*is_on);

                change.make(&mut settings);

                assert!(settings.notifications.is_silenced("Mail"));
            } else if name == "Chat" {
                assert!(!*is_on);

                change.make(&mut settings);

                assert!(!settings.notifications.is_silenced("Chat"));
            }
        }
    }

    #[test]
    fn the_days_of_the_quiet_hours_begin_on_the_first_day_of_the_week() {
        use vde_config::WeekBegins;

        for (begins, first) in [
            (WeekBegins::Monday, CivilWeekday::Monday),
            (WeekBegins::Sunday, CivilWeekday::Sunday),
            (WeekBegins::Saturday, CivilWeekday::Saturday),
        ] {
            let mut app = SettingsApp::default();

            app.settings.time.week_begins = begins;

            let Element::Setting {
                control: Setting::Several { options },
                ..
            } = quiet_days_row(&app).element
            else {
                panic!("the days are several choices");
            };

            let name = Dates::of_the_person(app.settings.time.hours).short_name_of_the_day(first);

            assert_eq!(options.len(), 7);
            assert_eq!(options[0].0, name);
        }
    }

    #[test]
    fn quiet_hours_row_says_when_quiet_hours_are_active_now() {
        use jiff::{Timestamp, tz::TimeZone};
        use vde_config::{Hours, OfDay, QuietHours, Weekday};

        use super::quiet_hours_about;

        let mut settings = Settings::default();

        settings.time.hours = Hours::TwentyFour;
        settings.notifications.quiet_hours = QuietHours {
            is_on: true,
            from: OfDay::at(22, 0),
            until: OfDay::at(7, 0),
            days: Weekday::ALL.to_vec(),
        };

        let app = SettingsApp {
            settings,
            ..SettingsApp::default()
        };
        let during = "2026-05-01T23:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .to_zoned_datetime(TimeZone::UTC);
        let outside = "2026-05-01T12:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .to_zoned_datetime(TimeZone::UTC);

        assert_eq!(quiet_hours_about(&app, &during), "Active until 07:00");
        assert_eq!(
            quiet_hours_about(&app, &outside),
            "Silence non-urgent notifications on a schedule"
        );
    }
}
