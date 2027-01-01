use vde_config::{Corner, Notifiers};
use vde_toolkit::{Element, Setting};
use vde_words::common;

use crate::{
    SettingsApp,
    sheet::{Change, Reach, Row, Sheet},
    words,
};

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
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
        sheet.switch(
            common::do_not_disturb(),
            words::notifications_quiet_about(),
            |settings| &mut settings.notifications.is_quiet,
        ),
        sheet.switch(
            words::notifications_quiet_while_filmed(),
            words::notifications_quiet_while_filmed_about(),
            |settings| &mut settings.notifications.quiet_while_filmed,
        ),
        sheet.switch(
            words::notifications_quiet_in_full_screen(),
            words::notifications_quiet_in_full_screen_about(),
            |settings| &mut settings.notifications.quiet_in_full_screen,
        ),
        sheet.switch(
            words::notifications_sounds(),
            words::notifications_sounds_about(),
            |settings| &mut settings.notifications.sounds,
        ),
        sheet.drops(words::place(), "", corners, |settings| {
            &mut settings.notifications.corner
        }),
        sheet.number(
            words::notifications_at_once(),
            words::notifications_at_once_about(),
            Reach {
                least: 1,
                most: 20,
                step: 1.0,
                unit: "",
            },
            |settings| &mut settings.notifications.at_most,
        ),
        sheet.number(
            words::notifications_stay_for(),
            words::notifications_stay_for_about(),
            Reach {
                least: 0,
                most: 60,
                step: 1.0,
                unit: "s",
            },
            |settings| &mut settings.notifications.seconds,
        ),
    ];

    if app
        .choices
        .sound_themes
        .iter()
        .any(|theme| !theme.is_the_usual())
    {
        rows.insert(4, sound_theme_row(sheet, app));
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
    let undo = is_silenced.then(|| {
        let program = program.clone();

        Change::by(move |settings| {
            settings.notifications.silence(&program, false);
        })
        .into()
    });

    Row::of(
        &program,
        about,
        app.faces.beside(
            app.shortcuts.program_called(&program),
            Element::setting(
                &program,
                about,
                Setting::Switch {
                    is_on: !is_silenced,
                    turned: turned.into(),
                },
                undo,
            ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use vde_config::{Notifiers, Settings};
    use vde_toolkit::{Element, Setting};

    use super::{fill, programs_of};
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

        let programs = match &sheet.groups[1].body {
            Body::Rows(rows) => rows,
            Body::Free(_) => panic!("program switches must be searchable rows"),
        };

        assert_eq!(sheet.groups[1].name, "Apps");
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
}
