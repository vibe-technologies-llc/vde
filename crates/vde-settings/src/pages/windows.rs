#[cfg(test)]
mod tests;

use std::rc::Rc;

use vde_config::{
    Desks, InACorner, Settings, SideBySide, StartPlace, Switcher, Tiles, TitleBarClick, TitleBars,
    TitleButtons, Typing, Windows,
};
use vde_core::Picture;
use vde_theme::{Wear, mixed};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Setting, Tone, in_a_card,
    widgets::{Icon, Ink, Rect, Sketch},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    pages::parts::Part,
    scenes::{self, Scene, rounded_on},
    sheet::{Change, Head, Lens, Reach, Row, Sheet, field, only_the_value},
    words,
};

type Said = fn() -> &'static str;

const LOOKS: [(Said, Tiles); 3] = [
    (words::windows_look_cards, Tiles::Cards),
    (words::windows_look_no_gaps, Tiles::NoGaps),
    (words::windows_look_with_names, Tiles::WithNames),
];

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    match part {
        Some(Part::Tiling) => side_by_side(sheet, app),
        Some(Part::TitleBars) => bars(sheet, app),
        _ => general(sheet, app),
    }
}

fn general(sheet: &mut Sheet, app: &SettingsApp) {
    const AROUND: f32 = 0.0;

    let typing = typed_into(sheet, app.settings.windows.typing);
    let switcher = sheet
        .choice(
            words::windows_alt_tab_show(),
            words::windows_alt_tab_show_about(),
            &[
                (words::pictures(), Switcher::Pictures),
                (words::windows_icons_and_names(), Switcher::Icons),
            ],
            |settings| &mut settings.windows.switcher,
        )
        .briefly();
    let desks = sheet.number(
        words::windows_how_many_desktops(),
        words::windows_how_many_desktops_about(),
        Reach {
            least: 1,
            most: Desks::MOST,
            step: 1.0,
            unit: "",
        },
        |settings| &mut settings.desks.count,
    );
    let are_apart = sheet
        .switch(
            words::windows_desktops_apart(),
            words::windows_desktops_apart_about(),
            |settings| &mut settings.desks.are_apart,
        )
        .briefly();
    let follows = sheet.switch(
        words::windows_desktops_follow(),
        words::windows_desktops_follow_about(),
        |settings| &mut settings.desks.follows_the_window,
    );
    let names = names_of_the_desktops(app);
    let corners = of_the_corners(sheet);

    sheet.group("", typing);
    sheet.group(
        words::group_desktops(),
        vec![desks, names, are_apart, follows],
    );
    sheet.group(words::windows_group_switching(), vec![switcher]);
    sheet.picture(
        words::windows_group_corners(),
        AROUND,
        corners_around_a_desk(app, &corners),
    );
    sheet.found(words::windows_group_corners(), corners);
}

fn names_of_the_desktops(app: &SettingsApp) -> Row {
    let desks = &app.settings.desks;
    let rows = (0..desks.there_are())
        .map(|place| {
            let kept = desks.names.get(place as usize).map_or("", String::as_str);

            name_of_a_desktop(place, kept)
        })
        .collect();

    Row::opening(
        Head::of(
            words::windows_desktop_names(),
            words::windows_desktop_names_about(),
            Vec::new(),
        ),
        app.fold("names of the desktops"),
        rows,
    )
    .only_to_open()
}

fn name_of_a_desktop(place: u32, kept: &str) -> Row {
    const WIDE: f32 = 232.0;

    let numbered = common::desktop_numbered(place + 1);
    let typed = field(
        &format!("name of desktop {place}"),
        kept,
        &numbered,
        move |name: String| {
            Message::Change(Change::by(move |settings: &mut Settings| {
                settings.desks.name(place as usize, &name);
            }))
        },
    );

    Row::of(
        &numbered,
        "",
        Element::apart(
            12,
            vec![
                in_a_card::words(&numbered, ""),
                Element::at_most(WIDE, Element::Typing(typed)),
            ],
        ),
    )
}

fn side_by_side(sheet: &mut Sheet, app: &SettingsApp) {
    const TALL: f32 = 230.0;
    const BAR: f32 = 0.54;
    const BELOW: f32 = 16.0;
    const BELOW_THE_LOOKS: f32 = 12.0;

    let kept = app.settings.side_by_side;
    let scene = Scene::of(app).view(TALL, move |scene, within, on| {
        let bar = scene.bar_within(within, BAR, on);
        let desk = Rect {
            height: bar.y - within.y,
            ..within
        };

        draw_the_tiles(&kept, desk, on);
    });
    let arranged = sheet.switch(
        words::windows_arranged(),
        words::windows_arranged_about(),
        |settings| &mut settings.windows.are_arranged,
    );

    sheet.picture("", BELOW, scene);
    sheet.group("", vec![arranged]);

    if !app.settings.windows.are_arranged {
        return;
    }

    let rows = of_the_tiles(sheet, app);
    let look = look_row(app);

    sheet.picture(words::windows_look(), BELOW_THE_LOOKS, looks(app));
    sheet.found("", vec![look]);
    sheet.group("", rows);
}

fn bars(sheet: &mut Sheet, app: &SettingsApp) {
    const TALL: f32 = 170.0;
    const BELOW: f32 = 16.0;

    let windows = app.settings.windows;
    let face = app.faces.named(vde_programs::own_icons::FILES);
    let tall = match app.settings.windows.title_bars {
        TitleBars::Small => 34.0,
        TitleBars::Usual => 38.0,
        TitleBars::Large => 46.0,
    };

    let scene = Scene::of(app).view(TALL, move |_, within, on| {
        draw_a_title_bar(&windows, (tall, face.as_ref()), within, on);
    });
    let rows = title_bars(sheet);
    let clicks = title_bar_clicks(sheet);
    let all_have_bars =
        !app.settings.windows.are_arranged || app.settings.side_by_side.has_title_bars;

    sheet.picture("", BELOW, scene);
    sheet.group("", rows);
    sheet.group(words::windows_group_clicks(), clicks);
    sheet.note(words::windows_own_bars_note());

    if !all_have_bars {
        sheet.note(words::windows_only_bars_of_those_that_float());
    }
}

fn of_the_tiles(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    let look = app.settings.side_by_side.look;
    let marked_by = match look {
        Tiles::Cards => words::windows_marked_by_a_line(),
        Tiles::NoGaps => words::windows_marked_by_a_bar(),
        Tiles::WithNames => words::windows_marked_by_its_name(),
    };
    let up_to = |most| Reach {
        least: 0,
        most,
        step: 1.0,
        unit: "px",
    };

    sheet.is_usually(|settings| &mut settings.side_by_side, SideBySide::of(look));

    vec![
        sheet.number(
            words::windows_gap(),
            "",
            up_to(SideBySide::WIDEST),
            |settings| &mut settings.side_by_side.gap,
        ),
        sheet.number(
            words::windows_round_corners(),
            "",
            up_to(SideBySide::ROUNDEST),
            |settings| &mut settings.side_by_side.corners,
        ),
        sheet.switch(words::windows_marked(), marked_by, |settings| {
            &mut settings.side_by_side.marks_the_used
        }),
        sheet
            .percent(
                words::windows_paler(),
                words::windows_paler_about(),
                SideBySide::PALEST,
                |settings| &mut settings.side_by_side.others_are_paler_by,
            )
            .briefly(),
        sheet.switch(
            words::windows_group_title_bars(),
            words::windows_bars_while_arranged_about(),
            |settings| &mut settings.side_by_side.has_title_bars,
        ),
    ]
}

fn arranged_as(look: Tiles) -> Change {
    Change::by(move |settings| settings.side_by_side = SideBySide::of(look))
}

fn look_row(app: &SettingsApp) -> Row {
    let control = Setting::Choice {
        chosen: LOOKS
            .iter()
            .position(|(_, look)| *look == app.settings.side_by_side.look),
        options: LOOKS
            .iter()
            .map(|(name, look)| (name().to_owned(), arranged_as(*look).into()))
            .collect(),
    };

    Row::of(
        words::windows_look(),
        "",
        Element::setting(words::windows_look(), "", control, None),
    )
}

fn looks(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 104.0;
    const LEAST_WIDE: f32 = 150.0;

    let chosen = app.settings.side_by_side.look;
    let scene = Scene::of(app);
    let all: Vec<Element<Message>> = LOOKS
        .into_iter()
        .map(|(name, look)| {
            let scene = scene.clone();

            scenes::pick(
                name(),
                TALL,
                look == chosen,
                arranged_as(look).into(),
                move |within, on| draw_a_look(look, &scene, within, on),
            )
        })
        .collect();

    Element::Wrapped(all.len(), LEAST_WIDE, all)
}

fn draw_a_look(look: Tiles, scene: &Scene, within: Rect, on: &mut Sketch<'_>) {
    const SMALLER: f32 = 0.6;
    const PART_OF_A_STRIP: f32 = 8.0;
    const TEXT: [f32; 3] = [0.56, 0.4, 0.62];
    const BETWEEN_LINES: f32 = 8.0;
    const FROM_THE_TOP: f32 = 16.0;

    let Wear {
        ground,
        line,
        lifted,
        accent,
        ..
    } = *on.wear;
    let usual = SideBySide::of(look);
    let gap = on.of(usual.gap() as f32 * SMALLER).round();
    let corner = on.of(usual.corner() * SMALLER / 1.5);
    let thin = on.thin();
    let strip = on.of(PART_OF_A_STRIP);

    scene.hang(within, on);

    let half = ((within.width - 3.0 * gap) / 2.0).round();
    let tall = within.height - 2.0 * gap;
    let low = ((tall - gap) / 2.0).round();
    let right = within.x + 2.0 * gap + half;
    let rest = within.right() - gap - right;

    let windows = [
        Rect::new(within.x + gap, within.y + gap, half, tall),
        Rect::new(right, within.y + gap, rest, low),
        Rect::new(right, within.y + 2.0 * gap + low, rest, tall - gap - low),
    ];

    for (at, window) in windows.into_iter().enumerate() {
        let is_used = at == 0;
        let seen = if is_used {
            1.0
        } else {
            usual.others_are_seen_by()
        };

        on.faded(window, ground, seen, corner);

        for (row, share) in TEXT.into_iter().enumerate() {
            let text = Rect::new(
                window.x + on.of(BETWEEN_LINES),
                window.y + on.of(FROM_THE_TOP + row as f32 * BETWEEN_LINES),
                (window.width * share).round(),
                on.of(3.0),
            );

            if text.bottom() + on.of(3.0) < window.bottom() {
                on.faded(text, lifted, seen, on.of(1.5));
            }
        }

        match look {
            Tiles::Cards if is_used => on.border(window, accent, corner, on.of(2.0)),
            Tiles::Cards => on.border(window, line, corner, thin),

            Tiles::NoGaps => {
                on.border(window, line, 0.0, thin);

                if is_used {
                    let height = on.of(2.0);

                    on.fill(Rect { height, ..window }, accent, 0.0);
                }
            }

            Tiles::WithNames => {
                let ground = if is_used {
                    mixed(ground, accent, 0.45)
                } else {
                    lifted
                };
                let name = Rect {
                    height: strip,
                    ..window
                };

                on.fill(name, ground, corner);
                on.fill(
                    Rect {
                        y: name.y + strip / 2.0,
                        height: strip / 2.0,
                        ..name
                    },
                    ground,
                    0.0,
                );
                on.border(window, line, corner, thin);
            }
        }
    }
}

fn draw_the_tiles(kept: &SideBySide, within: Rect, on: &mut Sketch<'_>) {
    const SMALLER: f32 = 0.75;
    const WIDER: f32 = 0.56;
    const TITLE: f32 = 18.0;
    const TEXT: [f32; 4] = [0.7, 0.45, 0.6, 0.38];

    let wear = *on.wear;
    let gap = on.of(kept.gap() as f32 * SMALLER).round().max(on.thin());
    let corner = on.of(kept.corner() * SMALLER);
    let thin = on.thin();
    let title = on.of(TITLE);

    let wide = ((within.width - 3.0 * gap) * WIDER).round();
    let tall = within.height - 2.0 * gap;
    let low = ((tall - gap) / 2.0).round();
    let right = within.x + 2.0 * gap + wide;
    let rest = within.right() - gap - right;

    let windows = [
        Rect::new(within.x + gap, within.y + gap, wide, tall),
        Rect::new(right, within.y + gap, rest, low),
        Rect::new(right, within.y + 2.0 * gap + low, rest, tall - gap - low),
    ];

    for (at, window) in windows.into_iter().enumerate() {
        let is_used = at == 0;
        let is_marked = is_used && kept.marks_the_used;
        let seen = if is_used {
            1.0
        } else {
            kept.others_are_seen_by()
        };
        let mut above = 0.0;

        on.faded(window, wear.ground, seen, corner);

        if kept.has_title_bars {
            let bar = Rect {
                height: title,
                ..window
            };
            let ink = if is_marked && kept.look == Tiles::WithNames {
                wear.accent_ink
            } else {
                wear.faint
            };

            above = title;
            on.fill(bar, wear.bar, corner);
            on.fill(
                Rect {
                    y: bar.y + title / 2.0,
                    height: title / 2.0,
                    ..bar
                },
                wear.bar,
                0.0,
            );
            on.fill(
                Rect::new(
                    bar.x + on.of(8.0),
                    bar.y + on.of(7.0),
                    on.of(56.0).min(bar.width / 2.0),
                    on.of(4.0),
                ),
                ink,
                on.of(2.0),
            );
        }

        for (row, share) in TEXT.into_iter().enumerate() {
            let line = Rect::new(
                window.x + on.of(12.0),
                window.y + above + on.of(12.0 + 13.0 * row as f32),
                (window.width * share).round(),
                on.of(6.0),
            );

            if line.bottom() + on.of(6.0) < window.bottom() {
                on.faded(line, wear.raised, seen, on.of(2.0));
            }
        }

        match kept.look {
            Tiles::NoGaps if is_marked => on.fill(
                Rect {
                    height: on.of(2.0),
                    ..window
                },
                wear.accent,
                0.0,
            ),

            Tiles::Cards if is_marked => {
                let thick = on.of(2.0);

                on.border(window, wear.accent, corner, thick);
            }

            _ => on.border(window, wear.line, corner, thin),
        }
    }
}

fn draw_a_title_bar(
    windows: &Windows,
    (tall, face): (f32, Option<&Picture>),
    within: Rect,
    on: &mut Sketch<'_>,
) {
    const ABOVE: f32 = 34.0;
    const BESIDE: f32 = 90.0;
    const SIGN: f32 = 15.0;
    const BUTTON: f32 = 42.0;
    const FACE: f32 = 18.0;
    const TEXT: [f32; 3] = [0.52, 0.7, 0.44];

    let wear = *on.wear;
    let beside = on.of(BESIDE).min(within.width * 0.08);
    let window = Rect::new(
        within.x + beside,
        within.y + on.of(ABOVE),
        within.width - 2.0 * beside,
        within.height,
    );
    let bar = Rect {
        height: on.of(tall).round(),
        ..window
    };
    let (radius, thin) = (on.of(10.0), on.thin());

    on.shade(window, on.of(20.0), 0.34);
    on.fill(window, wear.ground, radius);
    on.fill(bar, wear.bar, radius);
    on.fill(
        Rect {
            y: bar.y + bar.height / 2.0,
            height: bar.height / 2.0,
            ..bar
        },
        wear.bar,
        0.0,
    );
    on.fill(
        Rect {
            y: bar.bottom(),
            height: thin,
            ..bar
        },
        wear.line,
        0.0,
    );
    on.border(window, wear.line, radius, thin);

    let button = on.of(BUTTON);
    let signs = match windows.buttons {
        TitleButtons::Right => [Icon::Minimize, Icon::Maximize, Icon::Close],
        TitleButtons::Left => [Icon::Close, Icon::Minimize, Icon::Maximize],
    };

    let all = button * signs.len() as f32;
    let (begins, text) = match windows.buttons {
        TitleButtons::Right => (bar.right() - all, bar.x + on.of(10.0)),
        TitleButtons::Left => (bar.x, bar.x + all + on.of(10.0)),
    };

    for (place, sign) in signs.into_iter().enumerate() {
        let at = Rect {
            x: begins + place as f32 * button,
            width: button,
            ..bar
        };

        on.icon_within(at, SIGN, sign, wear.faint, wear.bar);
    }

    let mut left = text;

    if let Some(face) = face.filter(|_| windows.shows_icons) {
        let side = on.of(FACE);
        let at = Rect {
            x: left,
            width: side,
            ..bar
        };

        on.picture_amid(at, side, face);
        left += side + on.of(9.0);
    }

    let name = Rect {
        x: left,
        width: bar.width / 2.0,
        ..bar
    };

    on.left(
        name,
        &vde_start::name_of_a_place(&StartPlace::Documents),
        Ink::of(wear.faint, wear.bar).bold(),
    );

    for (place, share) in TEXT.into_iter().enumerate() {
        let line = Rect::new(
            window.x + on.of(18.0),
            bar.bottom() + on.of(16.0 + 16.0 * place as f32),
            ((window.width - on.of(36.0)) * share).round(),
            on.of(7.0),
        );

        on.fill(line, wear.raised, on.of(4.0));
    }
}

fn corners_around_a_desk(app: &SettingsApp, rows: &[Row]) -> Element<Message> {
    const AROUND_THE_DESK: f32 = 27.0;
    const DESK: (f32, f32) = (300.0, 170.0);
    const NARROW_DESK: (f32, f32) = (140.0, 100.0);
    const BESIDE: f32 = 130.0;
    const BETWEEN: u16 = 30;
    const ABOVE: f32 = 18.0;
    const SPOT: f32 = 34.0;

    let is_narrow = app.is_narrow();
    let (wide, tall) = if is_narrow { NARROW_DESK } else { DESK };
    let corners = app.settings.corners;
    let desk = Scene::of(app);

    let drawn = Element::Drawn(Drawn {
        wide: Some(wide),
        tall,
        draw: Rc::new(move |within, on| {
            let outer = on.clip_within(within);

            desk.hang(within, on);
            desk.window_at(
                Rect::new(
                    within.x + within.width * 0.2,
                    within.y + within.height * 0.18,
                    within.width * 0.6,
                    within.height,
                ),
                on,
            );

            let side = on.of(SPOT);
            let all = [
                (corners.top_left, within.x, within.y),
                (corners.top_right, within.right() - side, within.y),
                (corners.bottom_left, within.x, within.bottom() - side),
                (
                    corners.bottom_right,
                    within.right() - side,
                    within.bottom() - side,
                ),
            ];

            for (does, x, y) in all {
                if does == InACorner::Nothing {
                    continue;
                }

                let accent = on.wear.accent;
                let (cx, cy) = (
                    if x == within.x { x } else { x + side },
                    if y == within.y { y } else { y + side },
                );

                for (reach, seen_by) in [(side, 0.16), (side * 0.7, 0.2), (side * 0.42, 0.35)] {
                    let around = Rect::new(cx - reach, cy - reach, 2.0 * reach, 2.0 * reach);

                    on.faded(around, accent, seen_by, reach);
                }
            }

            rounded_on(within, on.wear.raised, on);
            on.clip_to(outer);
        }),
    });
    let one = |row: &Row, is_at_the_left: bool| {
        let label = in_a_card::small(row.name.clone(), Tone::Faint);
        let control = only_the_value(row);
        let line = |inner| {
            let parts = if is_at_the_left {
                vec![Element::Spread, inner]
            } else {
                vec![inner, Element::Spread]
            };

            Element::apart(0, parts)
        };

        Element::stacked(vec![line(label), Element::gap(2.0), line(control)])
    };
    let side = |above: &Row, below: &Row, is_at_the_left| {
        let wide = if is_narrow { 104.0 } else { BESIDE };

        Element::at_most(
            wide,
            Element::stacked(vec![
                one(above, is_at_the_left),
                Element::gap(tall - 2.0 * 46.0),
                one(below, is_at_the_left),
            ]),
        )
    };
    let [top_left, top_right, bottom_left, bottom_right] = rows else {
        return Element::stacked(Vec::new());
    };

    let parts = vec![
        Element::Spread,
        side(top_left, bottom_left, true),
        drawn,
        side(top_right, bottom_right, false),
        Element::Spread,
    ];

    Area {
        ground: Ground::Card,
        least: tall + AROUND_THE_DESK,
        around: (0.0, ABOVE),
        ..Area::of(
            "hot corners",
            Element::apart(if is_narrow { 12 } else { BETWEEN }, parts),
        )
    }
    .into()
}

fn of_the_corners(sheet: &mut Sheet) -> Vec<Row> {
    fn corner(sheet: &mut Sheet, name: &str, lens: impl Lens<InACorner>) -> Row {
        let options = [
            (words::nothing(), InACorner::Nothing),
            (words::shortcuts_all_windows(), InACorner::AllWindows),
            (words::windows_corner_desktop(), InACorner::TheDesktop),
            (words::shortcuts_start_menu(), InACorner::StartMenu),
            (words::windows_corner_lock(), InACorner::Lock),
        ];

        sheet.drops(
            name,
            "",
            options.map(|(name, does)| (name.to_owned(), does)).into(),
            lens,
        )
    }

    vec![
        corner(
            sheet,
            words::corner_top_left(),
            |settings: &mut Settings| &mut settings.corners.top_left,
        ),
        corner(
            sheet,
            words::corner_top_right(),
            |settings: &mut Settings| &mut settings.corners.top_right,
        ),
        corner(
            sheet,
            words::corner_bottom_left(),
            |settings: &mut Settings| &mut settings.corners.bottom_left,
        ),
        corner(
            sheet,
            words::corner_bottom_right(),
            |settings: &mut Settings| &mut settings.corners.bottom_right,
        ),
    ]
}

fn typed_into(sheet: &mut Sheet, typing: Typing) -> Vec<Row> {
    let mut rows = vec![
        sheet
            .choice(
                words::windows_typing(),
                words::windows_typing_about(),
                &[
                    (words::windows_typing_click(), Typing::Click),
                    (words::windows_typing_follows(), Typing::Follows),
                ],
                |settings| &mut settings.windows.typing,
            )
            .briefly(),
    ];

    if typing == Typing::Follows {
        rows.extend([
            sheet.number(
                words::windows_typing_after(),
                words::windows_typing_after_about(),
                Reach {
                    least: 0,
                    most: Windows::LONGEST_REST,
                    step: 10.0,
                    unit: "ms",
                },
                |settings| &mut settings.windows.typing_after,
            ),
            sheet.switch(
                words::windows_comes_forward(),
                words::windows_comes_forward_about(),
                |settings| &mut settings.windows.comes_forward,
            ),
        ]);
    }

    rows.extend([
        sheet
            .switch(
                words::windows_darken_unused(),
                words::windows_darken_unused_about(),
                |settings| &mut settings.windows.darkens_unused,
            )
            .briefly(),
        sheet.switch(
            words::windows_open_on_the_main_screen(),
            words::windows_open_on_the_main_screen_about(),
            |settings| &mut settings.windows.open_on_the_main_screen,
        ),
    ]);

    rows
}

fn title_bars(sheet: &mut Sheet) -> Vec<Row> {
    let heights = [
        (words::size_slim(), TitleBars::Small),
        (words::speed_normal(), TitleBars::Usual),
        (words::size_tall(), TitleBars::Large),
    ];

    vec![
        sheet
            .choice(
                words::windows_title_bar_height(),
                "",
                &heights,
                |settings| &mut settings.windows.title_bars,
            )
            .shown_as(words::height()),
        sheet
            .choice(
                words::windows_buttons(),
                words::windows_buttons_about(),
                &[
                    (words::edge_left(), TitleButtons::Left),
                    (words::edge_right(), TitleButtons::Right),
                ],
                |settings| &mut settings.windows.buttons,
            )
            .shown_as(words::windows_bar_buttons()),
        sheet
            .switch(
                words::windows_icon_in_title_bar(),
                words::windows_icon_in_title_bar_about(),
                |settings| &mut settings.windows.shows_icons,
            )
            .shown_as(words::windows_bar_icon()),
    ]
}

fn title_bar_clicks(sheet: &mut Sheet) -> Vec<Row> {
    let options = || {
        [
            (words::windows_click_maximize(), TitleBarClick::Maximize),
            (words::windows_click_minimize(), TitleBarClick::Minimize),
            (
                words::windows_click_send_behind(),
                TitleBarClick::SendBehind,
            ),
            (words::windows_click_stay_on_top(), TitleBarClick::StayOnTop),
            (words::windows_click_close(), TitleBarClick::Close),
            (words::windows_click_menu(), TitleBarClick::Menu),
            (words::nothing(), TitleBarClick::Nothing),
        ]
        .map(|(name, action)| (name.to_owned(), action))
        .into()
    };

    vec![
        sheet.drops(words::windows_double_click(), "", options(), |settings| {
            &mut settings.windows.double_click
        }),
        sheet.drops(words::windows_middle_click(), "", options(), |settings| {
            &mut settings.windows.middle_click
        }),
        sheet.drops(words::windows_right_click(), "", options(), |settings| {
            &mut settings.windows.right_click
        }),
    ]
}
