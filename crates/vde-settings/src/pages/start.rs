use vde_config::{Opens, Start};
use vde_toolkit::{Element, Setting};
use vde_words::common;

use crate::{
    Message,
    sheet::{Reach, Row, Sheet},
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
        step: 10.0,
        unit: "px",
    };
    let looks = vec![
        sheet.choice(words::start_super_opens(), "", &opens, |settings| {
            &mut settings.start.opens
        }),
        sheet.number(
            words::start_used_most(),
            words::start_used_most_about(),
            Reach {
                least: 0,
                most: 24,
                step: 1.0,
                unit: "",
            },
            |settings| &mut settings.start.most_used,
        ),
    ];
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
    sheet.group(words::size(), size);
}
