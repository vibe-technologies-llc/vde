mod door;
mod feel;
mod mice;
#[cfg(test)]
mod mice_tests;
mod said;
#[cfg(test)]
pub mod stage;

use std::{path::PathBuf, thread};

use vde_config::{Clicks, DrawingTablet, Pace, PenButton, Settings, TipFeel, Watch};
use vde_input::{Kind, PluggedIn, plugged_in};
use vde_toolkit::Post;

#[cfg(test)]
pub use self::door::{Door, Watching};
pub use self::mice::{Asked, Mice};
use crate::{
    Message, SettingsApp,
    sheet::{Lens, Reach, Row, Sheet},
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

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    mice::fill(
        sheet,
        &app.mice,
        app.is_narrow(),
        app.settings.text.size > 1.25,
    );

    let mouse = of_the_mouse(sheet);
    let touchpad = of_the_touchpad(sheet);

    sheet.group(words::pointing_mouse(), mouse);
    sheet.group(words::pointing_touchpad(), touchpad);

    for tablet in app.plugged_in.iter().filter(|plugged| is_a_tablet(plugged)) {
        let rows = of_a_tablet(sheet, tablet, app);

        sheet.group(name_shown(&tablet.name), rows);
    }

    let touchscreens: Vec<&PluggedIn> = app
        .plugged_in
        .iter()
        .filter(|plugged| plugged.kind == Kind::Touchscreen)
        .collect();

    for touchscreen in &touchscreens {
        let row = of_a_touchscreen(sheet, touchscreen, app);

        let name = match touchscreens.len() {
            1 => words::pointing_touchscreen().to_owned(),
            _ => words::pointing_touchscreen_named(name_shown(&touchscreen.name)),
        };

        sheet.group(name, vec![row]);
    }
}

pub fn follow_what_is_plugged_in(post: Post<Message>) {
    const A_DEVICE: &str = "/dev/input/event0";

    thread::spawn(move || {
        let watch = Watch::over(PathBuf::from(A_DEVICE));
        let mut known = Vec::new();

        let mut look = || {
            let found = with_settings_of_their_own(plugged_in());

            if found != known {
                known.clone_from(&found);
                post.send(Message::PluggedIn(found));
            }
        };

        look();

        match watch {
            Ok(watch) => {
                while watch.wait().is_ok() {
                    look();
                }
            }

            Err(error) => {
                eprintln!("vde-settings: tablets that are plugged in later are not seen: {error}");
            }
        }
    });
}

fn of_the_mouse(sheet: &mut Sheet) -> Vec<Row> {
    vec![
        sheet.share(
            words::pointing_pointer_speed(),
            "",
            SPEED,
            |settings: &mut Settings| &mut settings.pointer.speed,
        ),
        sheet.switch_between(
            words::pointing_acceleration(),
            words::pointing_acceleration_about(),
            (Pace::Even, Pace::Grows),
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
        sheet.switch_between(
            words::pointing_acceleration(),
            words::pointing_acceleration_about(),
            (Pace::Even, Pace::Grows),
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

fn is_a_tablet(plugged: &PluggedIn) -> bool {
    matches!(plugged.kind, Kind::PenDisplay | Kind::PenTablet)
}

fn with_settings_of_their_own(mut plugged: Vec<PluggedIn>) -> Vec<PluggedIn> {
    plugged.retain(|plugged| is_a_tablet(plugged) || plugged.kind == Kind::Touchscreen);
    plugged.dedup_by(|second, first| second.name == first.name && second.kind == first.kind);
    plugged
}

fn name_shown(name: &str) -> &str {
    [" Pen", " Stylus", " Finger"]
        .into_iter()
        .find_map(|part| name.strip_suffix(part))
        .unwrap_or(name)
}

fn displays(
    app: &SettingsApp,
    unless_chosen: &str,
    chosen: Option<String>,
) -> Vec<(String, Option<String>)> {
    let here = &app.screens.here;
    let unplugged = chosen.filter(|chosen| here.iter().all(|screen| screen.name() != chosen));

    [(unless_chosen.to_owned(), None)]
        .into_iter()
        .chain(
            here.iter()
                .map(|screen| (screen.label(), Some(screen.name().to_owned()))),
        )
        .chain(unplugged.map(|name| (name.clone(), Some(name))))
        .collect()
}

fn of_a_touchscreen(sheet: &mut Sheet, touchscreen: &PluggedIn, app: &SettingsApp) -> Row {
    let screen = screen_of_the_touchscreen(touchscreen.name.clone());
    let displays = displays(app, words::pointing_automatic(), sheet.now(screen.clone()));

    sheet.drops(
        words::pointing_map_to_display(),
        words::pointing_map_touchscreen_about(),
        displays,
        screen,
    )
}

fn of_a_tablet(sheet: &mut Sheet, tablet: &PluggedIn, app: &SettingsApp) -> Vec<Row> {
    let lens = tablet_named(tablet.name.clone());
    let is_a_screen = tablet.kind == Kind::PenDisplay;
    let (unless_chosen, about) = if is_a_screen {
        (
            words::pointing_automatic(),
            words::pointing_map_pen_display_about(),
        )
    } else {
        (
            words::appearance_all_screens(),
            words::pointing_map_tablet_about(),
        )
    };
    let chosen = sheet.now(lens.clone()).screen;

    let mut rows = vec![sheet.drops(
        words::pointing_map_to_display(),
        about,
        displays(app, unless_chosen, chosen),
        within(&lens, |tablet| &mut tablet.screen),
    )];

    if !is_a_screen {
        rows.extend(of_the_area(sheet, &lens));
    }

    if tablet.feels_pressure {
        rows.extend(of_the_tip(sheet, &lens));
    }

    rows.extend(of_the_buttons(sheet, tablet.pen_buttons, &lens));
    rows
}

fn of_the_area(sheet: &mut Sheet, lens: &impl Lens<DrawingTablet>) -> Vec<Row> {
    const AREA: Reach<f64> = Reach {
        least: DrawingTablet::SMALLEST_AREA,
        most: 1.0,
        step: 0.01,
        unit: "%",
    };
    const PLACE: Reach<f64> = Reach { least: 0.0, ..AREA };

    let DrawingTablet {
        keeps_its_proportions,
        area_width,
        area_height,
        ..
    } = sheet.now(lens.clone());
    let leaves_some_out = |share: f64| keeps_its_proportions || share < 1.0;

    let mut rows = vec![
        sheet.switch(
            words::pointing_keep_aspect_ratio(),
            words::pointing_keep_aspect_ratio_about(),
            within(lens, |tablet| &mut tablet.keeps_its_proportions),
        ),
        sheet.share(
            words::pointing_area_width(),
            words::pointing_area_width_about(),
            AREA,
            within(lens, |tablet| &mut tablet.area_width),
        ),
        sheet.share(
            words::pointing_area_height(),
            words::pointing_area_height_about(),
            AREA,
            within(lens, |tablet| &mut tablet.area_height),
        ),
    ];

    if leaves_some_out(area_width) {
        rows.push(sheet.share(
            words::pointing_area_across(),
            words::pointing_area_across_about(),
            PLACE,
            within(lens, |tablet| &mut tablet.area_across),
        ));
    }

    if leaves_some_out(area_height) {
        rows.push(sheet.share(
            words::pointing_area_down(),
            words::pointing_area_down_about(),
            PLACE,
            within(lens, |tablet| &mut tablet.area_down),
        ));
    }

    rows
}

fn of_the_tip(sheet: &mut Sheet, lens: &impl Lens<DrawingTablet>) -> [Row; 2] {
    const PRESSURE: Reach<f64> = Reach {
        least: 0.0,
        most: DrawingTablet::HARDEST_TIP,
        step: 0.01,
        unit: "%",
    };

    let feels = [
        (words::pointing_tip_very_soft(), TipFeel::VerySoft),
        (words::pointing_tip_soft(), TipFeel::Soft),
        (words::pointing_tip_normal(), TipFeel::Normal),
        (words::pointing_tip_firm(), TipFeel::Firm),
        (words::pointing_tip_very_firm(), TipFeel::VeryFirm),
    ]
    .map(|(name, feel)| (name.to_owned(), feel));

    [
        sheet.share(
            words::pointing_tip_pressure(),
            words::pointing_tip_pressure_about(),
            PRESSURE,
            within(lens, |tablet| &mut tablet.tip_pressure),
        ),
        sheet.drops(
            words::pointing_tip_feel(),
            words::pointing_tip_feel_about(),
            feels.into(),
            within(lens, |tablet| &mut tablet.tip_feel),
        ),
    ]
}

fn of_the_buttons(
    sheet: &mut Sheet,
    there_are: [bool; 3],
    lens: &impl Lens<DrawingTablet>,
) -> Vec<Row> {
    type Button = fn(&mut DrawingTablet) -> &mut PenButton;

    let does = [
        (words::pointing_button_default(), PenButton::Default),
        (words::pointing_right_click(), PenButton::RightClick),
        (words::pointing_middle_click(), PenButton::MiddleClick),
        (words::pointing_button_back(), PenButton::Back),
        (words::pointing_button_forward(), PenButton::Forward),
        (words::pointing_button_disabled(), PenButton::Nothing),
    ]
    .map(|(name, does)| (name.to_owned(), does));
    let buttons: [(&str, Button); 3] = [
        (words::pointing_lower_pen_button(), |tablet| {
            &mut tablet.lower_button
        }),
        (words::pointing_upper_pen_button(), |tablet| {
            &mut tablet.upper_button
        }),
        (words::pointing_third_pen_button(), |tablet| {
            &mut tablet.third_button
        }),
    ];

    buttons
        .into_iter()
        .zip(there_are)
        .filter(|(_, is_there)| *is_there)
        .map(|((name, button), _)| sheet.drops(name, "", does.to_vec(), within(lens, button)))
        .collect()
}

fn screen_of_the_touchscreen(name: String) -> impl Lens<Option<String>> {
    move |settings: &mut Settings| {
        &mut settings
            .touchscreens
            .entry(name.clone())
            .or_default()
            .screen
    }
}

fn tablet_named(name: String) -> impl Lens<DrawingTablet> {
    move |settings: &mut Settings| settings.tablets.entry(name.clone()).or_default()
}

fn within<L: Lens<DrawingTablet>, T: 'static>(
    lens: &L,
    part: fn(&mut DrawingTablet) -> &mut T,
) -> impl Lens<T> + use<L, T> {
    let lens = lens.clone();

    move |settings: &mut Settings| part(lens(settings))
}

#[cfg(test)]
mod tests {
    use vde_config::{DrawingTablet, Page};
    use vde_input::{Kind, PluggedIn};

    use super::with_settings_of_their_own;
    use crate::{
        SettingsApp,
        pages::{screens::Known, sheet_of},
        sheet::Body,
    };

    fn plugged(name: &str, kind: Kind) -> PluggedIn {
        PluggedIn {
            name: name.to_owned(),
            kind,
            feels_pressure: true,
            pen_buttons: [true, true, false],
        }
    }

    fn shown(app: &SettingsApp) -> Vec<(String, Vec<String>)> {
        sheet_of(Page::Pointing, app)
            .groups
            .into_iter()
            .skip(2)
            .map(|group| {
                let rows = match group.body {
                    Body::Rows(rows) => rows.into_iter().map(|row| row.name).collect(),
                    Body::Free(_) => Vec::new(),
                };

                (group.name, rows)
            })
            .collect()
    }

    #[test]
    fn tablets_and_touchscreens_have_settings_only_while_they_are_plugged_in() {
        let mut app = SettingsApp::default();

        assert!(shown(&app).is_empty());

        app.plugged_in = with_settings_of_their_own(vec![
            plugged("A keyboard", Kind::Keyboard),
            plugged("A screen Finger", Kind::Touchscreen),
            plugged("A tablet Pen", Kind::PenTablet),
            plugged("A tablet Pen", Kind::PenTablet),
        ]);

        let groups = shown(&app);
        let [(tablet, rows), (touchscreen, of_touch)] = &groups[..] else {
            panic!("{groups:?}");
        };

        assert_eq!(
            (tablet.as_str(), touchscreen.as_str()),
            ("A tablet", "Touchscreen")
        );
        assert_eq!(
            rows[..],
            [
                "Map to display",
                "Keep aspect ratio",
                "Area width",
                "Area height",
                "Tip pressure",
                "Tip feel",
                "Lower pen button",
                "Upper pen button",
            ]
        );
        assert_eq!(of_touch[..], ["Map to display"]);
    }

    #[test]
    fn where_the_used_area_lies_is_asked_once_a_part_of_the_tablet_is_left_out() {
        let mut app = SettingsApp {
            plugged_in: vec![plugged("A tablet Pen", Kind::PenTablet)],
            ..SettingsApp::default()
        };

        app.settings.tablets.insert(
            "A tablet Pen".to_owned(),
            DrawingTablet {
                area_width: 0.5,
                ..DrawingTablet::default()
            },
        );

        let (_, rows) = shown(&app).remove(0);

        assert!(rows.iter().any(|row| row == "Horizontal position"));
        assert!(!rows.iter().any(|row| row == "Vertical position"));
    }

    #[test]
    fn a_pen_display_has_no_area_and_keeps_a_display_that_is_not_there_to_choose() {
        let mut app = SettingsApp {
            plugged_in: vec![plugged("A display Pen", Kind::PenDisplay)],
            ..SettingsApp::default()
        };

        app.screens.here = vec![Known::made_up("DP-1", "A monitor")];

        let (_, rows) = shown(&app).remove(0);
        let names: Vec<String> = super::displays(&app, "Automatic", Some("DP-9".to_owned()))
            .into_iter()
            .map(|(name, _)| name)
            .collect();

        assert!(!rows.iter().any(|row| row == "Keep aspect ratio"));
        assert_eq!(names, ["Automatic", "A monitor (DP-1)", "DP-9"]);
    }
}
