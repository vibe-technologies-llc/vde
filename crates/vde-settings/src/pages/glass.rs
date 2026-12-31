use vde_config::{Glass, Settings};

use crate::{
    sheet::{Reach, Sheet},
    words,
};

const SHARE: Reach<f64> = Reach {
    least: 0.0,
    most: 1.0,
    step: 0.05,
    unit: "%",
};

pub fn fill(sheet: &mut Sheet) {
    let is_on = sheet.now(|settings: &mut Settings| &mut settings.glass.is_on);
    let switch = sheet.switch(words::glass_on(), words::glass_on_about(), |settings| {
        &mut settings.glass.is_on
    });

    if !is_on {
        sheet.group("", vec![switch]);
        return;
    }

    let whole = vec![
        switch,
        sheet.share(words::glass_strength(), "", SHARE, |settings| {
            &mut settings.glass.blur
        }),
        sheet.share(
            words::glass_see_through(),
            words::glass_see_through_about(),
            Reach {
                least: Glass::LEAST_SEEN_THROUGH,
                most: Glass::MOST_SEEN_THROUGH,
                ..SHARE
            },
            |settings| &mut settings.glass.see_through,
        ),
        sheet.share(
            words::glass_noise(),
            words::glass_noise_about(),
            SHARE,
            |settings| &mut settings.glass.grain,
        ),
    ];
    let places = vec![
        sheet.switch(words::glass_taskbar(), "", |settings| {
            &mut settings.glass.taskbar
        }),
        sheet.switch(words::glass_cards(), "", |settings| {
            &mut settings.glass.cards
        }),
        sheet.switch(words::glass_menus(), "", |settings| {
            &mut settings.glass.menus
        }),
        sheet.switch(words::glass_notifications(), "", |settings| {
            &mut settings.glass.notifications
        }),
        sheet.switch(words::glass_search(), "", |settings| {
            &mut settings.glass.search
        }),
    ];

    sheet.group("", whole);
    sheet.group(words::glass_where(), places);
}
