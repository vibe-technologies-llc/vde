use vde_config::{Comes, Crosses, Motion, Movement, Settings};
use vde_words::common;

use crate::{
    sheet::{Lens, Reach, Row, Sheet},
    words,
};

pub fn fill(sheet: &mut Sheet) {
    let speeds = [
        (words::speed_slow(), 0.5),
        (words::speed_normal(), 1.0),
        (words::speed_fast(), 1.6),
        (words::speed_very_fast(), 2.5),
    ];
    let comes = [
        (words::comes_grow(), Comes::Growing),
        (words::comes_rise(), Comes::Rising),
        (words::comes_fade(), Comes::Fading),
        (common::none(), Comes::AtOnce),
    ];
    let crosses = [
        (words::crosses_slide(), Crosses::Sliding),
        (words::comes_fade(), Crosses::Fading),
        (common::none(), Crosses::AtOnce),
    ];

    let is_on = sheet.now(|settings: &mut Settings| &mut settings.motion.is_on);
    let switch = sheet.switch(words::animations(), "", |settings| {
        &mut settings.motion.is_on
    });

    if !is_on {
        sheet.group("", vec![switch]);
        return;
    }

    let styles = [
        (words::movement_depth(), Movement::Depth),
        (words::movement_flow(), Movement::Flow),
        (words::movement_hinge(), Movement::Hinge),
        (words::movement_calm(), Movement::Calm),
        (words::movement_custom(), Movement::Custom),
    ];
    let style = sheet.now(|settings: &mut Settings| &mut settings.motion.style);
    let about = match style {
        Movement::Flow => words::movement_flow_about(),
        Movement::Hinge => words::movement_hinge_about(),
        Movement::Depth => words::movement_depth_about(),
        Movement::Calm => words::movement_calm_about(),
        Movement::Custom => words::movement_custom_about(),
    };

    let whole = vec![
        switch,
        sheet.choice(words::movement(), about, &styles, |settings| {
            &mut settings.motion.style
        }),
        sheet.choice(words::speed(), "", &speeds, |settings| {
            &mut settings.motion.speed
        }),
        sheet.share(
            words::exact_speed(),
            words::exact_speed_about(),
            Reach {
                least: Motion::SLOWEST,
                most: Motion::FASTEST,
                step: 0.01,
                unit: "%",
            },
            |settings| &mut settings.motion.speed,
        ),
    ];

    sheet.group("", whole);

    if style != Movement::Custom {
        return;
    }

    let windows = vec![
        sheet.choice(
            words::opening_and_closing(),
            words::opening_and_closing_windows_about(),
            &comes,
            |settings| &mut settings.motion.windows,
        ),
        lasting(sheet, |settings| &mut settings.motion.windows_last),
        sheet.switch(
            words::glide_to_a_new_size(),
            words::glide_to_a_new_size_about(),
            |settings| &mut settings.motion.sizes_move,
        ),
        lasting(sheet, |settings| &mut settings.motion.sizes_last),
    ];
    let desktops = vec![
        sheet.choice(words::going_to_another(), "", &crosses, |settings| {
            &mut settings.motion.desktops
        }),
        lasting(sheet, |settings| &mut settings.motion.desktops_last),
    ];
    let menus = vec![
        sheet.choice(words::opening_and_closing(), "", &comes, |settings| {
            &mut settings.motion.menus
        }),
        lasting(sheet, |settings| &mut settings.motion.menus_last),
    ];
    let notices = vec![
        sheet.choice(words::coming_and_going(), "", &crosses, |settings| {
            &mut settings.motion.notices
        }),
        lasting(sheet, |settings| &mut settings.motion.notices_last),
    ];

    sheet.group(words::group_windows(), windows);
    sheet.group(words::group_desktops(), desktops);
    sheet.group(words::group_menus_and_search(), menus);
    sheet.group(words::group_notifications_and_panel(), notices);
}

fn lasting(sheet: &mut Sheet, lens: impl Lens<u32>) -> Row {
    const SHORTEST: u32 = 40;

    sheet.number(
        words::how_long(),
        "",
        Reach {
            least: SHORTEST,
            most: Motion::LONGEST,
            step: 10.0,
            unit: "ms",
        },
        lens,
    )
}
