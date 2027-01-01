use vde_config::{Clicks, Pace, Settings};

use crate::{
    sheet::{Reach, Row, Sheet},
    words,
};

const SPEED: Reach<f64> = Reach {
    least: -1.0,
    most: 1.0,
    step: 0.01,
    unit: "%",
};
const SCROLLING: Reach<f64> = Reach {
    least: 0.25,
    most: 4.0,
    step: 0.01,
    unit: "%",
};

fn paces() -> [(&'static str, Pace); 2] {
    [
        (words::pointing_pace_steady(), Pace::Even),
        (words::pointing_pace_faster(), Pace::Grows),
    ]
}

pub fn fill(sheet: &mut Sheet) {
    let mouse = of_the_mouse(sheet);
    let touchpad = of_the_touchpad(sheet);

    sheet.group(words::pointing_mouse(), mouse);
    sheet.group(words::pointing_touchpad(), touchpad);
}

fn of_the_mouse(sheet: &mut Sheet) -> Vec<Row> {
    let paces = paces();

    vec![
        sheet.share(
            words::pointing_pointer_speed(),
            "",
            SPEED,
            |settings: &mut Settings| &mut settings.pointer.speed,
        ),
        sheet.choice(
            words::pointing_acceleration(),
            words::pointing_acceleration_about(),
            &paces,
            |settings| &mut settings.pointer.pace,
        ),
        sheet.share(
            words::pointing_scrolling_speed(),
            "",
            SCROLLING,
            |settings| &mut settings.pointer.scroll_speed,
        ),
        sheet.switch(
            words::pointing_natural_scrolling(),
            words::pointing_natural_scrolling_mouse_about(),
            |settings| &mut settings.pointer.scrolls_naturally,
        ),
        sheet.switch(
            words::pointing_middle_scrolls(),
            words::pointing_middle_scrolls_about(),
            |settings| &mut settings.pointer.scrolls_with_the_middle_held,
        ),
        sheet.switch(
            words::pointing_left_handed(),
            words::pointing_left_handed_about(),
            |settings| &mut settings.pointer.is_left_handed,
        ),
    ]
}

fn of_the_touchpad(sheet: &mut Sheet) -> Vec<Row> {
    let paces = paces();
    let clicks = [
        (words::pointing_two_fingers(), Clicks::ByFingers),
        (words::pointing_right_corner(), Clicks::ByPlace),
    ];

    vec![
        sheet.switch(words::pointing_use_touchpad(), "", |settings| {
            &mut settings.touchpad.is_on
        }),
        sheet.share(words::pointing_pointer_speed(), "", SPEED, |settings| {
            &mut settings.touchpad.speed
        }),
        sheet.choice(
            words::pointing_acceleration(),
            words::pointing_acceleration_about(),
            &paces,
            |settings| &mut settings.touchpad.pace,
        ),
        sheet.switch(
            words::pointing_tap_to_click(),
            words::pointing_tap_to_click_about(),
            |settings| &mut settings.touchpad.taps,
        ),
        sheet.switch(
            words::pointing_tap_and_drag(),
            words::pointing_tap_and_drag_about(),
            |settings| &mut settings.touchpad.drags_after_a_tap,
        ),
        sheet.choice(
            words::pointing_right_click_with(),
            "",
            &clicks,
            |settings| &mut settings.touchpad.clicks,
        ),
        sheet.share(
            words::pointing_scrolling_speed(),
            "",
            SCROLLING,
            |settings| &mut settings.touchpad.scroll_speed,
        ),
        sheet.switch(
            words::pointing_natural_scrolling(),
            words::pointing_natural_scrolling_touchpad_about(),
            |settings| &mut settings.touchpad.scrolls_naturally,
        ),
        sheet.switch(words::pointing_rest_while_typing(), "", |settings| {
            &mut settings.touchpad.rests_while_typing
        }),
    ]
}
