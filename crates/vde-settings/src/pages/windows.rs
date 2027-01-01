use std::rc::Rc;

use vde_config::{
    Desks, InACorner, Settings, SideBySide, Switcher, Tiles, TitleBars, TitleButtons, Typing,
    Windows,
};
use vde_scenery::Scenery;
use vde_theme::{Wear, mixed};
use vde_toolkit::{
    Element, Room, Shown,
    widgets::{Rect, Sketch},
};

use crate::{
    Message, SettingsApp,
    sheet::{Change, Lens, Reach, Row, Sheet},
    words,
};

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let side_by_side = arranged(sheet, app);
    let all_have_bars =
        !app.settings.windows.are_arranged || app.settings.side_by_side.has_title_bars;
    let bars = title_bars(sheet);
    let typing = typed_into(sheet, app.settings.windows.typing);
    let switcher = sheet.choice(
        words::windows_alt_tab_show(),
        words::windows_alt_tab_show_about(),
        &[
            (words::pictures(), Switcher::Pictures),
            (words::windows_icons_and_names(), Switcher::Icons),
        ],
        |settings| &mut settings.windows.switcher,
    );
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
    let are_apart = sheet.switch(
        words::windows_desktops_apart(),
        words::windows_desktops_apart_about(),
        |settings| &mut settings.desks.are_apart,
    );

    let follows = sheet.switch(
        words::windows_desktops_follow(),
        words::windows_desktops_follow_about(),
        |settings| &mut settings.desks.follows_the_window,
    );

    sheet.group(words::windows_group_side_by_side(), side_by_side);
    sheet.group(
        if all_have_bars {
            words::windows_group_title_bars()
        } else {
            words::windows_group_bars_of_those_that_float()
        },
        bars,
    );
    sheet.group(words::windows_group_typing(), typing);
    sheet.group(words::windows_group_switching(), vec![switcher]);
    sheet.group(words::group_desktops(), vec![desks, are_apart, follows]);

    let corners = of_the_corners(sheet);

    sheet.group(words::windows_group_corners(), corners);
}

fn arranged(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    let mut rows = vec![sheet.switch(
        words::windows_arranged(),
        words::windows_arranged_about(),
        |settings| &mut settings.windows.are_arranged,
    )];

    if !app.settings.windows.are_arranged {
        return rows;
    }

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
    rows.extend([
        Row::of(words::windows_look(), "", looks(app)),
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
        sheet.percent(
            words::windows_paler(),
            words::windows_paler_about(),
            SideBySide::PALEST,
            |settings| &mut settings.side_by_side.others_are_paler_by,
        ),
        sheet.switch(
            words::windows_group_title_bars(),
            words::windows_bars_while_arranged_about(),
            |settings| &mut settings.side_by_side.has_title_bars,
        ),
    ]);
    rows
}

fn looks(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 112.0;
    const ASIDE: f32 = 15.0;
    const ABOVE: f32 = 14.0;

    let chosen = app.settings.side_by_side.look;
    let wall = super::appearance::wall_that_hangs(app);
    let shown = [
        (words::windows_look_cards(), Tiles::Cards),
        (words::windows_look_no_gaps(), Tiles::NoGaps),
        (words::windows_look_with_names(), Tiles::WithNames),
    ]
    .map(|(name, look)| {
        let wall = wall.clone();

        Element::Shown(Shown {
            name: name.to_owned(),
            tall: TALL,
            draw: Rc::new(move |within, on| draw_a_look(look, wall.as_ref(), within, on)),
            is_chosen: look == chosen,
            is_open: false,
            means: Some(
                Change::by(move |settings| settings.side_by_side = SideBySide::of(look)).into(),
            ),
            menu: None,
        })
    });

    Element::Around(
        Room {
            before: ASIDE,
            after: ASIDE,
            above: ABOVE,
            below: ABOVE,
        },
        Box::new(Element::row(shown.into())),
    )
}

fn draw_a_look(look: Tiles, wall: Option<&Scenery>, within: Rect, on: &mut Sketch<'_>) {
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
        floor,
        ..
    } = *on.wear;
    let usual = SideBySide::of(look);
    let gap = on.of(usual.gap() as f32 * SMALLER).round();
    let corner = on.of(usual.corner() * SMALLER / 1.5);
    let thin = on.thin();
    let strip = on.of(PART_OF_A_STRIP);

    on.fill(within, floor, 0.0);

    if let Some(wall) = wall {
        wall.draw(within, on);
    }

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
    let mut rows = vec![sheet.choice(
        words::windows_typing(),
        words::windows_typing_about(),
        &[
            (words::windows_typing_click(), Typing::Click),
            (words::windows_typing_follows(), Typing::Follows),
        ],
        |settings| &mut settings.windows.typing,
    )];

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

    rows.push(sheet.switch(
        words::windows_darken_unused(),
        words::windows_darken_unused_about(),
        |settings| &mut settings.windows.darkens_unused,
    ));

    rows
}

pub fn title_bars(sheet: &mut Sheet) -> Vec<Row> {
    let heights = [
        (words::size_slim(), TitleBars::Small),
        (words::speed_normal(), TitleBars::Usual),
        (words::size_tall(), TitleBars::Large),
    ];

    vec![
        sheet.choice(
            words::windows_title_bar_height(),
            "",
            &heights,
            |settings| &mut settings.windows.title_bars,
        ),
        sheet.choice(
            words::windows_buttons(),
            words::windows_buttons_about(),
            &[
                (words::edge_left(), TitleButtons::Left),
                (words::edge_right(), TitleButtons::Right),
            ],
            |settings| &mut settings.windows.buttons,
        ),
        sheet.switch(
            words::windows_icon_in_title_bar(),
            words::windows_icon_in_title_bar_about(),
            |settings| &mut settings.windows.shows_icons,
        ),
    ]
}
