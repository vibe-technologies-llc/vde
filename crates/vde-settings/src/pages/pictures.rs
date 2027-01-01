use std::path::{Path, PathBuf};

use vde_config::{Afterwards, Does, Marking, PictureFile, Pictures};
use vde_toolkit::{Element, Setting, widgets::Icon};
use vde_words::common;

use super::shortcuts;
use crate::{
    Message, SettingsApp,
    sheet::{Change, Row, Sheet, field},
    words,
};

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let delays = [
        (common::none(), 0),
        (words::delay_2s(), 2),
        (words::delay_3s(), 3),
        (words::delay_5s(), 5),
        (words::delay_10s(), 10),
    ];

    let keys = sheet.now(|settings| &mut settings.keys);
    let by_key = [
        Does::Picture,
        Does::PictureOfTheScreen,
        Does::PictureOfTheWindow,
    ]
    .into_iter()
    .map(|does| shortcuts::row_of(sheet, &keys, does))
    .collect();
    let taking = vec![
        sheet.switch(
            words::pictures_adjust_first(),
            words::pictures_adjust_first_about(),
            |settings| &mut settings.pictures.is_adjusted,
        ),
        sheet.choice(words::pictures_wait_before(), "", &delays, |settings| {
            &mut settings.pictures.delay
        }),
        sheet.switch(words::pictures_with_pointer(), "", |settings| {
            &mut settings.pictures.shows_the_pointer
        }),
    ];
    let afterwards = [
        (words::pictures_save_and_copy(), Afterwards::SaveAndCopy),
        (common::copy(), Afterwards::Copy),
        (common::save(), Afterwards::Save),
        (words::pictures_open_in_editor(), Afterwards::Edit),
    ]
    .map(|(name, then)| (name.to_owned(), then))
    .to_vec();
    let then = vec![
        sheet.drops(
            words::pictures_afterwards_what(),
            words::pictures_afterwards_what_about(),
            afterwards,
            |settings| &mut settings.pictures.afterwards,
        ),
        folder(&app.settings.pictures),
        names(sheet),
        own_name(&app.settings.pictures),
        sheet.choice(
            words::pictures_kept_as(),
            words::pictures_kept_as_about(),
            &[
                ("PNG", PictureFile::Png),
                ("JPEG", PictureFile::Jpeg),
                ("WebP", PictureFile::Webp),
            ],
            |settings| &mut settings.pictures.file,
        ),
        sheet.switch(
            words::pictures_tell_me(),
            words::pictures_tell_me_about(),
            |settings| &mut settings.pictures.is_told,
        ),
    ];
    let films = vec![
        shortcuts::row_of(sheet, &keys, Does::Film),
        sheet.switch(words::films_with_sound(), "", |settings| {
            &mut settings.films.has_the_sound
        }),
        sheet.switch(words::films_with_microphone(), "", |settings| {
            &mut settings.films.has_the_microphone
        }),
        sheet.switch(words::films_with_pointer(), "", |settings| {
            &mut settings.films.shows_the_pointer
        }),
    ];
    let tools = tools_of(&app.settings.pictures.tools());

    sheet.group(words::pictures_group_take(), by_key);
    sheet.group(words::pictures_group_while(), taking);
    sheet.group(words::pictures_group_afterwards(), then);
    sheet.group(words::pictures_group_films(), films);
    sheet.group(words::pictures_group_tools(), tools);
}

fn names(sheet: &mut Sheet) -> Row {
    let names = [
        ("Screen 2026-12-30 14.45.10", Pictures::NAME),
        ("Screenshot_20261230_144510", "Screenshot_%Y%m%d_%H%M%S"),
        ("2026-12-30_14-45-10", "%Y-%m-%d_%H-%M-%S"),
    ]
    .map(|(name, pattern)| (name.to_owned(), pattern.to_owned()))
    .to_vec();

    sheet.drops(words::pictures_its_name(), "", names, |settings| {
        &mut settings.pictures.name
    })
}

fn own_name(pictures: &Pictures) -> Row {
    let name = words::pictures_own_name();
    let about = words::pictures_own_name_about();

    let typed = field(
        "name of a picture",
        &pictures.name,
        Pictures::NAME,
        |name| Change::to(|settings| &mut settings.pictures.name, name).into(),
    );

    Row::of(
        name,
        about,
        Element::setting(name, about, Setting::Typed(typed), None),
    )
}

fn folder(pictures: &Pictures) -> Row {
    let name = words::folder();

    let about = pictures.folder.as_deref().map_or_else(
        || words::pictures_folder_usual().to_owned(),
        |folder| folder.display().to_string(),
    );
    let undo = pictures
        .folder
        .is_some()
        .then(|| Change::to(|settings| &mut settings.pictures.folder, None).into());

    Row::of(
        name,
        &about,
        Element::setting(
            name,
            &about,
            Setting::Press {
                text: words::choose_ellipsis().to_owned(),
                means: Some(Message::ChooseAFolderForPictures),
            },
            undo,
        ),
    )
}

pub fn put_into(folder: &Path) -> Change {
    let folder: PathBuf = folder.to_path_buf();

    Change::by(move |settings| settings.pictures.folder = Some(folder.clone()))
}

fn tools_of(shown: &[Marking]) -> Vec<Row> {
    let left_out = Marking::ALL
        .into_iter()
        .filter(|tool| !shown.contains(tool));

    shown
        .iter()
        .copied()
        .chain(left_out)
        .map(|tool| tool_row(tool, shown))
        .collect()
}

fn tool_row(tool: Marking, shown: &[Marking]) -> Row {
    let name = told(tool);
    let at = shown.iter().position(|known| *known == tool);
    let step = |icon, by: isize| {
        let to = at
            .and_then(|at| at.checked_add_signed(by))
            .filter(|to| *to < shown.len());

        Element::icon(
            icon,
            to.zip(at).map(|(to, at)| {
                Change::by(move |settings| {
                    let mut tools = settings.pictures.tools();

                    if at.max(to) < tools.len() {
                        tools.swap(at, to);
                        settings.pictures.tools = tools;
                    }
                })
                .into()
            }),
        )
    };

    let switch = Element::setting(
        name,
        "",
        Setting::Switch {
            is_on: at.is_some(),
            turned: Change::by(move |settings| settings.pictures.turn(tool)).into(),
        },
        None,
    );

    Row::of(
        name,
        words::pictures_tool_search(),
        Element::row(vec![
            step(Icon::Up, -1).told(common::move_up()),
            step(Icon::Down, 1).told(common::move_down()),
            switch,
        ]),
    )
}

fn told(tool: Marking) -> &'static str {
    match tool {
        Marking::Pen => words::tool_pen(),
        Marking::Highlighter => words::tool_highlighter(),
        Marking::Line => words::tool_line(),
        Marking::Arrow => words::tool_arrow(),
        Marking::Box => words::tool_box(),
        Marking::Ellipse => words::tool_ellipse(),
        Marking::Text => words::tool_text(),
        Marking::Number => words::tool_number(),
        Marking::Pixelate => words::tool_pixelate(),
        Marking::Blur => words::tool_blur(),
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;

    use super::fill;
    use crate::{SettingsApp, sheet::Sheet};

    #[test]
    fn a_tool_that_was_taken_off_is_still_listed() {
        let mut settings = Settings::default();

        settings.pictures.tools.truncate(2);

        let app = SettingsApp {
            settings: settings.clone(),
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&settings);

        fill(&mut sheet, &app);

        let crate::sheet::Body::Rows(rows) = &sheet.groups.last().unwrap().body else {
            panic!("tools are rows");
        };

        assert_eq!(rows.len(), 10);
        assert!(rows[8].is_about(&["pixelate".to_owned()]));
        assert!(rows[9].is_about(&["blur".to_owned()]));
    }
}
