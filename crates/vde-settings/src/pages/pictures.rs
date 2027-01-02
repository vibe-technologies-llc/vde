use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use vde_config::{Afterwards, Captures, Does, Marking, PictureFile, Pictures};
use vde_toolkit::{
    Area, Element, Ground, Menus, Setting, Shuffle, Text, Tone, Wide, in_a_card,
    widgets::{Entry, Icon, Size},
};
use vde_words::common;

use super::{parts::Part, shortcuts, uploaders};
use crate::{
    Message, SettingsApp,
    sheet::{Change, Row, Sheet, field},
    words,
};

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    if part == Some(Part::ScreenRecording) {
        of_recording(sheet, app);
    } else {
        of_screenshots(sheet, app);
    }
}

fn of_screenshots(sheet: &mut Sheet, app: &SettingsApp) {
    let delays = [
        (common::none(), 0),
        (words::delay_2s(), 2),
        (words::delay_3s(), 3),
        (words::delay_5s(), 5),
        (words::delay_10s(), 10),
    ]
    .map(|(name, delay)| (name.to_owned(), delay))
    .to_vec();

    let keys = sheet.now(|settings| &mut settings.keys);
    let by_key = [
        (Does::Picture, Icon::Crop),
        (Does::PictureOfTheScreen, Icon::Screen),
        (Does::PictureOfTheWindow, Icon::Window),
    ]
    .into_iter()
    .map(|(does, sign)| shortcuts::row_of(sheet, &keys, does).with_a_sign(sign))
    .collect();
    let taking = vec![
        sheet.switch(
            words::pictures_adjust_first(),
            words::pictures_adjust_first_about(),
            |settings| &mut settings.pictures.is_adjusted,
        ),
        sheet.drops(words::pictures_wait_before(), "", delays, |settings| {
            &mut settings.pictures.delay
        }),
        sheet.switch(words::pictures_with_pointer(), "", |settings| {
            &mut settings.pictures.shows_the_pointer
        }),
    ];
    let Pictures {
        uploads,
        afterwards: chosen,
        ..
    } = app.settings.pictures;

    let save_and_copy = if chosen == Afterwards::Upload && !uploads {
        chosen
    } else {
        Afterwards::SaveAndCopy
    };
    let afterwards = [
        (words::pictures_save_and_copy(), save_and_copy),
        (common::copy(), Afterwards::Copy),
        (common::save(), Afterwards::Save),
        (words::pictures_open_in_editor(), Afterwards::Edit),
    ]
    .into_iter()
    .chain(uploads.then(|| (words::pictures_upload(), Afterwards::Upload)))
    .map(|(name, then)| (name.to_owned(), then))
    .collect();
    let (names, is_own_name) = names(sheet);

    let mut then = vec![
        sheet
            .drops(
                words::pictures_afterwards_what(),
                words::pictures_afterwards_what_about(),
                afterwards,
                |settings| &mut settings.pictures.afterwards,
            )
            .briefly(),
        sheet.switch(
            words::pictures_tell_me(),
            words::pictures_tell_me_about(),
            |settings| &mut settings.pictures.is_told,
        ),
        folder(&app.settings.pictures),
        names,
    ];
    let own_name = own_name(&app.settings.pictures);

    let only_found = if is_own_name {
        then.push(own_name);
        Vec::new()
    } else {
        vec![own_name]
    };

    then.push(
        sheet
            .drops(
                words::pictures_kept_as(),
                words::pictures_kept_as_about(),
                [
                    ("PNG", PictureFile::Png),
                    ("JPEG", PictureFile::Jpeg),
                    ("WebP", PictureFile::Webp),
                ]
                .map(|(name, file)| (name.to_owned(), file))
                .to_vec(),
                |settings| &mut settings.pictures.file,
            )
            .briefly(),
    );

    let shown = app.settings.pictures.tools();

    sheet.group("", by_key);
    sheet.group(words::pictures_group_while(), taking);
    sheet.group(words::pictures_group_afterwards(), then);

    if !only_found.is_empty() {
        sheet.found(words::pictures_group_afterwards(), only_found);
    }

    uploaders::fill(sheet, app);
    sheet.headed(words::pictures_group_tools(), None, tools_to_pick(&shown));
    sheet.found(words::pictures_group_tools(), tools_of(&shown));
}

fn of_recording(sheet: &mut Sheet, app: &SettingsApp) {
    let keys = sheet.now(|settings| &mut settings.keys);
    let key = shortcuts::row_of(sheet, &keys, Does::Film).with_a_sign(Icon::Film);
    let films = vec![
        sheet.switch(words::films_with_sound(), "", |settings| {
            &mut settings.films.has_the_sound
        }),
        sheet.switch(words::films_with_microphone(), "", |settings| {
            &mut settings.films.has_the_microphone
        }),
        sheet.switch(words::films_with_pointer(), "", |settings| {
            &mut settings.films.shows_the_pointer
        }),
        recordings_folder(&app.settings.captures),
    ];

    sheet.group("", vec![key]);
    sheet.group("", films);
}

fn names(sheet: &mut Sheet) -> (Row, bool) {
    const TO_BEGIN_WITH: &str = "Screenshot %Y-%m-%d %H.%M.%S";

    let usual = [
        ("Screen 2026-12-30 14.45.10", Pictures::NAME),
        ("Screenshot_20261230_144510", "Screenshot_%Y%m%d_%H%M%S"),
        ("2026-12-30_14-45-10", "%Y-%m-%d_%H-%M-%S"),
    ];
    let now = sheet.now(|settings| &mut settings.pictures.name);

    let is_own = usual.iter().all(|(_, pattern)| *pattern != now);
    let own = if is_own {
        now
    } else {
        TO_BEGIN_WITH.to_owned()
    };
    let names = usual
        .map(|(name, pattern)| (name.to_owned(), pattern.to_owned()))
        .into_iter()
        .chain([(words::movement_custom().to_owned(), own)])
        .collect();

    let row = sheet.drops(words::pictures_its_name(), "", names, |settings| {
        &mut settings.pictures.name
    });

    (row, is_own)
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
    let usual = pictures.folder.is_some().then(|| {
        let usual = Change::to(|settings| &mut settings.pictures.folder, None);

        Element::icon(Icon::TurnBack, Some(usual.into())).told(words::reset())
    });
    let choose = in_a_card::button(
        "folder for pictures",
        words::choose_ellipsis(),
        (Tone::Plain, None),
        Some(Message::ChooseAFolderForPictures),
    );

    let parts = [
        in_a_card::words(name, ""),
        in_a_card::small(about.clone(), Tone::Faint),
    ]
    .into_iter()
    .chain(usual)
    .chain([choose])
    .collect();

    Row::of(name, &about, Element::apart(12, parts))
}

pub fn put_into(folder: &Path) -> Change {
    let folder: PathBuf = folder.to_path_buf();

    Change::by(move |settings| settings.pictures.folder = Some(folder.clone()))
}

fn recordings_folder(captures: &Captures) -> Row {
    let name = words::folder();

    let about = captures.recordings.as_deref().map_or_else(
        || words::films_folder_usual().to_owned(),
        |folder| folder.display().to_string(),
    );
    let usual = captures.recordings.is_some().then(|| {
        let usual = Change::to(|settings| &mut settings.captures.recordings, None);

        Element::icon(Icon::TurnBack, Some(usual.into())).told(words::reset())
    });
    let choose = in_a_card::button(
        "folder for recordings",
        words::choose_ellipsis(),
        (Tone::Plain, None),
        Some(Message::ChooseAFolderForRecordings),
    );

    let parts = [
        in_a_card::words(name, ""),
        in_a_card::small(about.clone(), Tone::Faint),
    ]
    .into_iter()
    .chain(usual)
    .chain([choose])
    .collect();

    Row::of(name, &about, Element::apart(12, parts))
}

pub fn put_recordings_into(folder: &Path) -> Change {
    let folder: PathBuf = folder.to_path_buf();

    Change::by(move |settings| settings.captures.recordings = Some(folder.clone()))
}

fn in_order(shown: &[Marking]) -> Vec<Marking> {
    let mut all = Pictures {
        tools: shown.to_vec(),
        ..Pictures::default()
    };

    for tool in Marking::ALL {
        if !all.tools.contains(&tool) {
            all.turn(tool);
        }
    }

    all.tools
}

fn tools_of(shown: &[Marking]) -> Vec<Row> {
    in_order(shown)
        .into_iter()
        .map(|tool| {
            let turned = Change::by(move |settings| settings.pictures.turn(tool));

            Row::of(
                told(tool),
                words::pictures_tool_search(),
                Element::switch(told(tool), shown.contains(&tool), turned.into())
                    .called(told(tool)),
            )
            .with_a_sign(sign_of(tool))
        })
        .collect()
}

fn carried(tool: Marking, to: usize) -> Change {
    Change::by(move |settings| {
        let mut tools = settings.pictures.tools();

        if !tools.contains(&tool) {
            return;
        }

        tools.retain(|known| *known != tool);
        tools.insert(to.min(tools.len()), tool);
        settings.pictures.tools = tools;
    })
}

fn tools_to_pick(shown: &[Marking]) -> Element<Message> {
    const BETWEEN: f32 = 8.0;
    const ABOVE: f32 = 12.0;
    const BESIDE: f32 = 14.0;
    const BELOW: f32 = 10.0;

    let chips = in_order(shown)
        .into_iter()
        .map(|tool| {
            let place = shown.iter().position(|known| *known == tool);

            tool_to_pick(tool, place, shown.len())
        })
        .collect();
    let hint = Element::Prose(Text {
        text: words::pictures_tools_about().to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });

    Area {
        ground: Ground::Card,
        around: (BESIDE, ABOVE),
        ..Area::of(
            "editing tools",
            Element::stacked(vec![
                Element::Flowing(BETWEEN, chips),
                Element::gap(BELOW),
                hint,
            ]),
        )
    }
    .into()
}

fn tool_to_pick(tool: Marking, place: Option<usize>, count: usize) -> Element<Message> {
    const TALL: f32 = 32.0;
    const BESIDE: f32 = 11.0;
    const SIGN: f32 = 16.0;
    const BETWEEN: u16 = 7;

    let name = told(tool);
    let tone = if place.is_some() {
        Tone::Plain
    } else {
        Tone::Faint
    };
    let ink = if place.is_some() {
        Tone::Accent
    } else {
        Tone::Faint
    };
    let turned: Message = Change::by(move |settings| settings.pictures.turn(tool)).into();
    let moved = |icon, text: &str, to: usize| Entry {
        means: carried(tool, to).into(),
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };
    let moves: Vec<Entry<Message>> = place
        .into_iter()
        .flat_map(|place| {
            let before =
                (place > 0).then(|| moved(Icon::Back, words::move_left(), place.saturating_sub(1)));
            let after =
                (place + 1 < count).then(|| moved(Icon::Arrow, words::move_right(), place + 1));

            before.into_iter().chain(after)
        })
        .collect();
    let menu: Option<Menus<Message>> =
        (!moves.is_empty()).then(|| -> Menus<Message> { Rc::new(move || vec![moves.clone()]) });
    let key = format!("editing tool {}", tool as u8);

    let chip = Element::from(Area {
        ground: if place.is_some() {
            Ground::Button
        } else {
            Ground::Clear
        },
        wide: Wide::Snug,
        around: (BESIDE, 0.0),
        least: TALL,
        means: Some(turned),
        menu,
        ..Area::of(
            key.clone(),
            Element::apart(
                BETWEEN,
                vec![
                    in_a_card::sign_of(SIGN, sign_of(tool), ink),
                    Element::toned(name, tone),
                ],
            ),
        )
    })
    .called(name);

    if place.is_none() {
        return chip;
    }

    chip.shuffled(key, move |shuffle| match shuffle {
        Shuffle::To(to) => carried(tool, to).into(),
        Shuffle::Away | Shuffle::LetGo => Message::Ready,
    })
}

const fn sign_of(tool: Marking) -> Icon {
    match tool {
        Marking::Pen => Icon::Pencil,
        Marking::Highlighter => Icon::Marker,
        Marking::Line => Icon::Segment,
        Marking::Arrow => Icon::Aimed,
        Marking::Box => Icon::Maximize,
        Marking::Ellipse => Icon::Ellipse,
        Marking::Text => Icon::Letters,
        Marking::Number => Icon::Numbered,
        Marking::Pixelate => Icon::Checkers,
        Marking::Blur => Icon::Drop,
    }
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

        fill(&mut sheet, &app, None);

        let crate::sheet::Body::Rows(rows) = &sheet.groups.last().unwrap().body else {
            panic!("tools are rows");
        };

        assert_eq!(rows.len(), 10);
        assert!(rows[8].is_about(&["pixelate".to_owned()]));
        assert!(rows[9].is_about(&["blur".to_owned()]));
    }
}
