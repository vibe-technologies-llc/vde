mod door;
mod feel;
mod mice;
#[cfg(test)]
mod mice_tests;
mod said;
#[cfg(test)]
pub mod stage;

use std::{path::PathBuf, rc::Rc, thread};

use vde_config::{Clicks, DrawingTablet, Pace, PenButton, Settings, TipFeel, Watch};
use vde_input::{Kind, PluggedIn, plugged_in};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Post, Tone, in_a_card,
    widgets::{Icon, Ink, Rect, Size, Sketch, mixed},
};

#[cfg(test)]
pub use self::door::{Door, Watching};
pub use self::mice::{Asked, Mice};
use crate::{
    Message, SettingsApp,
    pages::parts::Part,
    scenes,
    sheet::{Change, Head, Lens, Reach, Row, Sheet},
    words,
};

const PAD: (f32, f32) = (220.0, 138.0);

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

#[derive(Clone, Copy, Debug)]
pub enum Grip {
    Whole { across: f32, down: f32 },
    Corner { across: f32, down: f32 },
}

pub fn grip_at(kept: &DrawingTablet, across: f32, down: f32) -> Option<Grip> {
    const REACH: f32 = 14.0;

    let area = area_of(kept);
    let near = |x: f32, y: f32| {
        ((across - x) * PAD.0).abs() <= REACH && ((down - y) * PAD.1).abs() <= REACH
    };
    let corners = [
        ((area.x, area.y), (area.right(), area.bottom())),
        ((area.right(), area.y), (area.x, area.bottom())),
        ((area.x, area.bottom()), (area.right(), area.y)),
        ((area.right(), area.bottom()), (area.x, area.y)),
    ];

    let corner = corners
        .into_iter()
        .find(|((x, y), _)| near(*x, *y))
        .map(|(_, (across, down))| Grip::Corner { across, down });

    corner.or_else(|| {
        area.holds(across, down).then_some(Grip::Whole {
            across: across - area.x,
            down: down - area.y,
        })
    })
}

pub fn area_drawn(
    name: String,
    kept: &DrawingTablet,
    grip: Grip,
    (across, down): (f32, f32),
) -> Change {
    let least = DrawingTablet::SMALLEST_AREA as f32;
    let (across, down) = (across.clamp(0.0, 1.0), down.clamp(0.0, 1.0));
    let sized = |fixed: f32, now: f32| {
        let size = (now - fixed).abs().max(least);
        let from = if now < fixed { fixed - size } else { fixed };

        (from.clamp(0.0, 1.0 - size), size)
    };
    let before = area_of(kept);

    let ((x, wide), (y, tall)) = match grip {
        Grip::Corner {
            across: fixed_across,
            down: fixed_down,
        } => (sized(fixed_across, across), sized(fixed_down, down)),
        Grip::Whole {
            across: held_across,
            down: held_down,
        } => (
            (
                (across - held_across).clamp(0.0, 1.0 - before.width),
                before.width,
            ),
            (
                (down - held_down).clamp(0.0, 1.0 - before.height),
                before.height,
            ),
        ),
    };
    let place = |from: f32, size: f32, unless: f64| {
        if size < 1.0 {
            rounded(f64::from(from / (1.0 - size)).clamp(0.0, 1.0))
        } else {
            unless
        }
    };

    let area = (
        rounded(f64::from(wide)),
        rounded(f64::from(tall)),
        place(x, wide, kept.area_across),
        place(y, tall, kept.area_down),
    );
    let lens = tablet_named(name);

    Change::by(move |settings| {
        let tablet = lens(settings);

        (
            tablet.area_width,
            tablet.area_height,
            tablet.area_across,
            tablet.area_down,
        ) = area;
    })
}

fn rounded(share: f64) -> f64 {
    (share * 100.0).round() / 100.0
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    match part {
        Some(Part::Touchpad) => touchpad(sheet, app),
        Some(Part::PenTablet) => tablets(sheet, app),
        Some(Part::Touchscreen) => touchscreens(sheet, app),
        _ => mouse(sheet, app),
    }
}

fn mouse(sheet: &mut Sheet, app: &SettingsApp) {
    const LARGE_LETTERS: f64 = 1.25;

    mice::fill(
        sheet,
        &app.mice,
        app.is_narrow(),
        app.settings.text.size > LARGE_LETTERS,
    );

    let mouse = of_the_mouse(sheet);
    let theme = Row::of(
        words::pointing_theme_and_size(),
        "",
        in_a_card::leading(
            "pointer theme and size",
            (Some(Icon::Pointer), words::pointing_theme_and_size(), ""),
            words::pointing_in_appearance(),
            Message::Part(Part::IconsAndPointer),
        ),
    );
    let shaken = sheet
        .switch(
            words::ease_shaken_pointer(),
            words::ease_shaken_pointer_about(),
            |settings| &mut settings.ease.enlarges_a_shaken_pointer,
        )
        .briefly();

    sheet.group("", mouse);
    sheet.group("", vec![theme, shaken]);
    sheet.found(
        "",
        vec![
            of_the_sensor(
                words::pointing_dpi_search_dpi(),
                words::pointing_dpi_search_dpi_about(),
            ),
            of_the_sensor(
                words::pointing_dpi_search_rate(),
                words::pointing_dpi_search_rate_about(),
            ),
        ],
    );
}

fn of_the_sensor(name: &str, about: &str) -> Row {
    Row::of(
        name,
        about,
        in_a_card::leading(
            name,
            (Some(Icon::Mouse), name, about),
            "",
            Message::Part(Part::Mouse),
        ),
    )
}

fn touchpad(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 16.0;

    let (rows, scrolling) = of_the_touchpad(sheet);

    sheet.picture("", BELOW, gestures(app));
    sheet.group("", rows);
    sheet.group(words::pointing_scrolling(), scrolling);
}

fn tablets(sheet: &mut Sheet, app: &SettingsApp) {
    for tablet in app.plugged_in.iter().filter(|plugged| is_a_tablet(plugged)) {
        of_a_tablet(sheet, tablet, app);
    }
}

fn touchscreens(sheet: &mut Sheet, app: &SettingsApp) {
    let touchscreens: Vec<&PluggedIn> = app
        .plugged_in
        .iter()
        .filter(|plugged| plugged.kind == Kind::Touchscreen)
        .collect();

    for touchscreen in &touchscreens {
        let row = of_a_touchscreen(sheet, touchscreen, app);

        let name = match touchscreens.len() {
            1 => String::new(),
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

fn of_the_touchpad(sheet: &mut Sheet) -> (Vec<Row>, Vec<Row>) {
    let clicks = vec![
        (words::pointing_two_fingers().to_owned(), Clicks::ByFingers),
        (words::pointing_right_corner().to_owned(), Clicks::ByPlace),
    ];

    let rows = vec![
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
        sheet.drops(words::pointing_right_click_with(), "", clicks, |settings| {
            &mut settings.touchpad.clicks
        }),
        sheet.switch(words::pointing_rest_while_typing(), "", |settings| {
            &mut settings.touchpad.rests_while_typing
        }),
    ];
    let scrolling = vec![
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
    ];

    (rows, scrolling)
}

fn gestures(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 150.0;
    const PAD: (f32, f32) = (150.0, 92.0);
    const ABOVE: f32 = 19.0;
    const BETWEEN: f32 = 30.0;
    const SHOWN: usize = 3;

    let touchpad = app.settings.touchpad.clone();
    let shown = if app.is_narrow() { SHOWN - 1 } else { SHOWN };

    scenes::plain(TALL, move |within, on| {
        let (wide, tall, gap) = (on.of(PAD.0), on.of(PAD.1), on.of(BETWEEN));

        let all = shown as f32 * (wide + gap) - gap;
        let left = (within.x + (within.width - all) / 2.0).round();
        let corner = touchpad.clicks == Clicks::ByPlace;

        for place in 0..shown {
            let pad = Rect::new(
                left + place as f32 * (wide + gap),
                within.y + on.of(ABOVE),
                wide,
                tall,
            );
            let (fingers, name): (&[(f32, f32)], _) = match place {
                0 => (&[(75.0, 46.0)], words::pointing_shows_a_click()),
                1 if corner => (&[(126.0, 74.0)], words::pointing_right_click()),
                1 => (&[(62.0, 48.0), (88.0, 42.0)], words::pointing_right_click()),
                _ => (&[(62.0, 60.0), (88.0, 54.0)], words::pointing_scrolling()),
            };

            draw_a_pad(pad, (fingers, place == SHOWN - 1), name, on);
        }
    })
}

fn draw_a_pad(
    pad: Rect,
    (fingers, scrolls): (&[(f32, f32)], bool),
    name: &str,
    on: &mut Sketch<'_>,
) {
    const FINGER: f32 = 18.0;
    const BELOW: f32 = 7.0;
    const NAME: f32 = 16.0;
    const ARROW: (f32, f32, f32) = (106.0, 26.0, 20.0);

    let wear = *on.wear;
    let side = on.of(FINGER);

    on.fill(pad, wear.raised, on.of(9.0));

    for (x, y) in fingers {
        let finger = Rect::new(
            pad.x + on.of(*x) - side / 2.0,
            pad.y + on.of(*y) - side / 2.0,
            side,
            side,
        );
        let edge = on.of(1.5);

        on.fill(finger, mixed(wear.raised, wear.accent, 0.3), side / 2.0);
        on.border(finger, wear.accent, side / 2.0, edge);
    }

    if scrolls {
        let at = Rect::new(
            pad.x + on.of(ARROW.0),
            pad.y + on.of(ARROW.1),
            on.of(ARROW.2),
            on.of(2.0 * ARROW.2),
        );

        on.icon_within(at, ARROW.2, Icon::UpAndDown, wear.faint, wear.raised);
    }

    let below = Rect::new(pad.x, pad.bottom() + on.of(BELOW), pad.width, on.of(NAME));

    on.middle(
        below,
        name,
        Ink::of(wear.faint, wear.bar).sized(Size::Small),
    );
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

fn of_a_tablet(sheet: &mut Sheet, tablet: &PluggedIn, app: &SettingsApp) {
    const BELOW: f32 = 12.0;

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

    let mut rows = vec![
        sheet
            .drops(
                words::pointing_map_to_display(),
                about,
                displays(app, unless_chosen, chosen.clone()),
                within(&lens, |tablet| &mut tablet.screen),
            )
            .briefly(),
    ];

    if !is_a_screen {
        let kept = sheet.now(lens.clone());
        let screen = chosen
            .and_then(|chosen| {
                app.screens
                    .here
                    .iter()
                    .position(|screen| screen.name() == chosen)
            })
            .or_else(|| (app.screens.here.len() == 1).then_some(0))
            .map(|place| {
                let name = app.screens.here[place].name().to_owned();

                (format!("{}", place + 1), name)
            });

        sheet.picture("", BELOW, area_shown(&tablet.name, kept, screen));
        sheet.note(words::pointing_area_drag());
        rows.extend(of_the_area(sheet, app, &lens));
    }

    let mut pen = Vec::new();

    if tablet.feels_pressure {
        pen.extend(of_the_tip(sheet, &lens));
    }

    pen.extend(of_the_buttons(sheet, tablet.pen_buttons, &lens));

    sheet.group(name_shown(&tablet.name), rows);

    if !pen.is_empty() {
        sheet.group(words::pointing_pen(), pen);
    }
}

fn area_shown(
    name: &str,
    kept: DrawingTablet,
    screen: Option<(String, String)>,
) -> Element<Message> {
    const AROUND: f32 = 19.0;
    const BETWEEN: u16 = 30;
    const SIGN: f32 = 20.0;
    const SCREEN: (f32, f32) = (216.0, 122.0);

    let tablet = name.to_owned();
    let pad = Element::Drawn(Drawn {
        wide: Some(PAD.0),
        tall: PAD.1,
        draw: Rc::new(move |within, on| draw_the_area(&kept, within, on)),
    })
    .stroked(move |stroke| Message::Area(tablet.clone(), stroke));
    let screen = Element::Drawn(Drawn {
        wide: Some(SCREEN.0),
        tall: SCREEN.1,
        draw: Rc::new(move |within, on| {
            let wear = *on.wear;
            let ground = mixed(wear.ground, wear.accent, 0.2);
            let thick = on.of(2.0);

            on.fill(within, ground, on.of(7.0));
            on.border(within, wear.accent, on.of(7.0), thick);

            let (number, name) = match &screen {
                Some((number, name)) => (number.as_str(), name.as_str()),
                None => ("", words::appearance_all_screens()),
            };
            let line = Rect {
                y: within.y + within.height / 2.0 - on.of(18.0),
                height: on.of(20.0),
                ..within
            };

            on.middle(line, number, Ink::of(wear.text, ground).bold());

            let below = if number.is_empty() {
                within
            } else {
                line.moved(0.0, on.of(18.0))
            };

            on.middle(below, name, Ink::of(wear.text, ground).sized(Size::Small));
        }),
    });

    Area {
        ground: Ground::Stage,
        around: (0.0, AROUND),
        ..Area::of(
            "area of the tablet",
            Element::apart(
                BETWEEN,
                vec![
                    Element::Spread,
                    pad,
                    in_a_card::sign_of(SIGN, Icon::Arrow, Tone::Faint),
                    screen,
                    Element::Spread,
                ],
            ),
        )
    }
    .into()
}

fn area_of(kept: &DrawingTablet) -> Rect {
    let (wide, tall) = (kept.area_width as f32, kept.area_height as f32);

    Rect::new(
        kept.area_across as f32 * (1.0 - wide),
        kept.area_down as f32 * (1.0 - tall),
        wide,
        tall,
    )
}

fn draw_the_area(kept: &DrawingTablet, within: Rect, on: &mut Sketch<'_>) {
    const HANDLE: f32 = 8.0;

    let wear = *on.wear;
    let area = area_of(kept);
    let at = Rect::new(
        within.x + area.x * within.width,
        within.y + area.y * within.height,
        area.width * within.width,
        area.height * within.height,
    );
    let (radius, edge) = (on.of(6.0), on.of(1.5));
    let ground = mixed(wear.raised, wear.accent, 0.16);

    on.fill(within, wear.raised, on.of(9.0));
    on.fill(at, ground, radius);
    on.border(at, wear.accent, radius, edge);

    for (x, y) in [
        (at.x, at.y),
        (at.right(), at.y),
        (at.x, at.bottom()),
        (at.right(), at.bottom()),
    ] {
        let side = on.of(HANDLE);
        let handle = Rect::new(
            (x - side / 2.0).clamp(within.x, within.right() - side),
            (y - side / 2.0).clamp(within.y, within.bottom() - side),
            side,
            side,
        );

        on.fill(handle, wear.ground, side / 2.0);
        on.border(handle, wear.accent, side / 2.0, edge);
    }

    on.middle(
        at,
        words::pointing_area_in_use(),
        Ink::of(wear.accent_ink, ground).sized(Size::Small),
    );
}

fn of_the_area(sheet: &mut Sheet, app: &SettingsApp, lens: &impl Lens<DrawingTablet>) -> Vec<Row> {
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

    let keeps = sheet.switch(
        words::pointing_keep_aspect_ratio(),
        words::pointing_keep_aspect_ratio_about(),
        within(lens, |tablet| &mut tablet.keeps_its_proportions),
    );
    let mut rows = vec![
        sheet
            .share(
                words::pointing_area_width(),
                words::pointing_area_width_about(),
                AREA,
                within(lens, |tablet| &mut tablet.area_width),
            )
            .shown_as(words::width())
            .briefly(),
        sheet
            .share(
                words::pointing_area_height(),
                words::pointing_area_height_about(),
                AREA,
                within(lens, |tablet| &mut tablet.area_height),
            )
            .shown_as(words::height())
            .briefly(),
    ];

    if leaves_some_out(area_width) {
        rows.push(
            sheet
                .share(
                    words::pointing_area_across(),
                    words::pointing_area_across_about(),
                    PLACE,
                    within(lens, |tablet| &mut tablet.area_across),
                )
                .briefly(),
        );
    }

    if leaves_some_out(area_height) {
        rows.push(
            sheet
                .share(
                    words::pointing_area_down(),
                    words::pointing_area_down_about(),
                    PLACE,
                    within(lens, |tablet| &mut tablet.area_down),
                )
                .briefly(),
        );
    }

    let head = Head::of(words::pointing_area_in_numbers(), "", Vec::new());

    vec![keeps, Row::opening(head, app.fold("area in numbers"), rows)]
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
        pages::{name_of_a_group, screens::Known, sheets_of},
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
        sheets_of(Page::Pointing, app)
            .into_iter()
            .filter(|(part, _)| *part != Some(super::Part::Mouse))
            .flat_map(|(part, sheet)| {
                sheet.groups.into_iter().map(move |group| {
                    let name = name_of_a_group(&group.name, part).to_owned();
                    let rows = group.every_row().into_iter().map(|row| row.name).collect();

                    (name, rows)
                })
            })
            .filter(|(_, rows): &(String, Vec<String>)| !rows.is_empty())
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
        let [(tablet, rows), (pen, of_the_pen), (touchscreen, of_touch)] = &groups[..] else {
            panic!("{groups:?}");
        };

        assert_eq!(
            (tablet.as_str(), pen.as_str(), touchscreen.as_str()),
            ("A tablet", "Pen", "Touchscreen")
        );
        assert_eq!(
            rows[..],
            [
                "Map to display",
                "Keep aspect ratio",
                "Area width",
                "Area height",
            ]
        );
        assert_eq!(
            of_the_pen[..],
            [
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
