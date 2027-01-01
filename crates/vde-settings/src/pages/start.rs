use vde_config::{Opens, Settings, Start, StartButton, StartLists, StartPlace};
use vde_toolkit::{Element, Setting};
use vde_words::common;

use crate::{
    Message,
    sheet::{Change, Reach, Row, Sheet},
    words,
};

pub fn fill(sheet: &mut Sheet) {
    let opens = [
        (words::start_opens_menu(), Opens::Menu),
        (words::start_opens_search(), Opens::Search),
    ];

    let length = Reach {
        least: Start::SMALLEST,
        most: Start::LARGEST,
        step: 1.0,
        unit: "px",
    };
    let lists = [
        (
            words::start_pinned_first().to_owned(),
            StartLists::PinnedFirst,
        ),
        (words::start_all_first().to_owned(), StartLists::AllFirst),
        (
            words::start_only_pinned().to_owned(),
            StartLists::OnlyPinned,
        ),
        (words::start_only_all().to_owned(), StartLists::OnlyAll),
    ];

    let shows_most_used = sheet.now(|settings: &mut Settings| &mut settings.start.most_used) > 0;
    let most_used = shows_most_used.then(|| {
        sheet.number(
            words::start_used_most(),
            words::start_used_most_about(),
            Reach {
                least: 1,
                most: 24,
                step: 1.0,
                unit: "",
            },
            |settings| &mut settings.start.most_used,
        )
    });

    let looks = [
        sheet.choice(words::start_super_opens(), "", &opens, |settings| {
            &mut settings.start.opens
        }),
        sheet.drops(words::start_opens_with(), "", lists.into(), |settings| {
            &mut settings.start.lists
        }),
        most_used_or_not(shows_most_used),
    ]
    .into_iter()
    .chain(most_used)
    .collect();
    let places = sheet.in_order(
        &StartPlace::ALL.map(|place| (place, name_of_a_place(place))),
        |settings| &mut settings.start.places,
    );
    let buttons = sheet.some_of(
        &StartButton::ALL.map(|button| (button, name_of_a_button(button))),
        |settings| &mut settings.start.buttons,
    );
    let size = vec![
        sheet.number(
            words::width(),
            words::start_size_about(),
            length,
            |settings| &mut settings.start.width,
        ),
        sheet.number(words::height(), "", length, |settings| {
            &mut settings.start.height
        }),
    ];

    let recent = vec![
        sheet.switch(
            words::start_recent(),
            words::start_recent_about(),
            |settings| &mut settings.start.recent_files,
        ),
        Row::of(
            words::start_forget_recent(),
            words::start_forget_recent_about(),
            Element::setting(
                words::start_forget_recent(),
                words::start_forget_recent_about(),
                Setting::Press {
                    text: common::forget().to_owned(),
                    means: Some(Message::ForgetRecentFiles),
                },
                None,
            ),
        ),
    ];

    sheet.group(words::start_group_menu(), looks);
    sheet.group(words::start_group_recent(), recent);
    sheet.group(words::start_group_places(), places);
    sheet.group(words::start_group_buttons(), buttons);
    sheet.group(words::size(), size);
}

fn most_used_or_not(is_on: bool) -> Row {
    let turned = Change::by(move |settings| {
        settings.start.most_used = if is_on { 0 } else { Start::default().most_used };
    });

    Row::of(
        words::start_shows_used_most(),
        "",
        Element::switch(words::start_shows_used_most(), is_on, turned.into()),
    )
}

fn name_of_a_place(place: StartPlace) -> &'static str {
    match place {
        StartPlace::Home => words::start_home(),
        StartPlace::Desktop => words::start_desktop(),
        StartPlace::Documents => words::start_documents(),
        StartPlace::Downloads => words::start_downloads(),
        StartPlace::Pictures => words::start_pictures(),
        StartPlace::Music => words::start_music(),
        StartPlace::Videos => words::start_videos(),
        StartPlace::Settings => common::settings(),
    }
}

fn name_of_a_button(button: StartButton) -> &'static str {
    match button {
        StartButton::Power => words::start_power(),
        StartButton::Settings => common::settings(),
        StartButton::Lock => common::lock(),
        StartButton::LogOut => common::log_out(),
    }
}
