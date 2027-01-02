use std::rc::Rc;

use vde_config::{Comes, Crosses, Motion, Movement, Settings};
use vde_toolkit::{
    Afloat, Element, Tone, in_a_card,
    widgets::{Coming, Entrance, Icon, Rect, Sketch},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    scenes::{self, Ghost, Scene},
    sheet::{Change, Head, Lens, Reach, Row, Sheet},
    words,
};

type Said = fn() -> &'static str;

const STYLES: [(Said, Said, Movement); 5] = [
    (
        words::movement_flow,
        words::movement_flow_about,
        Movement::Flow,
    ),
    (
        words::movement_hinge,
        words::movement_hinge_about,
        Movement::Hinge,
    ),
    (
        words::movement_depth,
        words::movement_depth_about,
        Movement::Depth,
    ),
    (
        words::movement_calm,
        words::movement_calm_about,
        Movement::Calm,
    ),
    (
        words::movement_custom,
        words::movement_custom_about,
        Movement::Custom,
    ),
];

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 16.0;
    const BELOW_THE_STYLES: f32 = 8.0;

    let motion = app.settings.motion;
    let switch = sheet.switch(words::animations(), "", |settings| {
        &mut settings.motion.is_on
    });

    sheet.picture("", BELOW, shown(app));

    if !motion.is_on {
        sheet.group("", vec![switch]);
        return;
    }

    let speed = sheet.share(
        words::speed(),
        words::exact_speed_about(),
        Reach {
            least: Motion::SLOWEST,
            most: Motion::FASTEST,
            step: 0.01,
            unit: "%",
        },
        |settings| &mut settings.motion.speed,
    );
    let style = sheet.choice(
        words::movement(),
        "",
        &STYLES.map(|(name, _, style)| (name(), style)),
        |settings| &mut settings.motion.style,
    );

    sheet.group("", vec![switch, speed.briefly()]);
    sheet.found("", vec![style]);
    sheet.picture(words::movement(), BELOW_THE_STYLES, styles(motion.style));

    if motion.style == Movement::Custom {
        let rows = each(sheet, app);

        sheet.group(words::customize(), rows);
    }
}

fn each(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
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
    let motion = &app.settings.motion;

    let windows = vec![
        sheet
            .choice(
                words::opening_and_closing(),
                words::opening_and_closing_windows_about(),
                &comes,
                |settings| &mut settings.motion.windows,
            )
            .briefly(),
        lasting(sheet, |settings| &mut settings.motion.windows_last),
    ];
    let sizes = vec![
        sheet
            .switch(
                words::glide_to_a_new_size(),
                words::glide_to_a_new_size_about(),
                |settings| &mut settings.motion.sizes_move,
            )
            .briefly(),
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

    let of_comes = |comes_as: Comes, lasts| {
        let (name, _) = comes
            .iter()
            .find(|(_, one)| *one == comes_as)
            .unwrap_or(&comes[3]);

        told(name, comes_as != Comes::AtOnce, lasts)
    };
    let of_crosses = |crosses_as: Crosses, lasts| {
        let (name, _) = crosses
            .iter()
            .find(|(_, one)| *one == crosses_as)
            .unwrap_or(&crosses[2]);

        told(name, crosses_as != Crosses::AtOnce, lasts)
    };
    let glides = if motion.sizes_move {
        words::glides()
    } else {
        common::none()
    };

    let all = [
        (
            words::group_windows(),
            Icon::Window,
            of_comes(motion.windows, motion.windows_last),
            windows,
        ),
        (
            words::resizing_and_snapping(),
            Icon::Maximize,
            told(glides, motion.sizes_move, motion.sizes_last),
            sizes,
        ),
        (
            words::group_desktops(),
            Icon::Start,
            of_crosses(motion.desktops, motion.desktops_last),
            desktops,
        ),
        (
            words::group_menus_and_search(),
            Icon::List,
            of_comes(motion.menus, motion.menus_last),
            menus,
        ),
        (
            words::group_notifications_and_panel(),
            Icon::Bell,
            of_crosses(motion.notices, motion.notices_last),
            notices,
        ),
    ];

    all.into_iter()
        .map(|(name, sign, end, rows)| {
            let head = Head::of(name, "", vec![end]).with_a_sign(sign);

            Row::opening(head, app.fold(&format!("animation of {name}")), rows).only_to_open()
        })
        .collect()
}

fn told(name: &str, moves: bool, lasts: u32) -> Element<Message> {
    let text = if moves {
        words::animation_and_its_time(name, lasts)
    } else {
        name.to_owned()
    };

    in_a_card::small(text, Tone::Faint)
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

fn shown(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 236.0;
    const BAR: f32 = 0.56;
    const WINDOW: (f32, f32, f32) = (236.0, 18.0, 292.0);
    const TRAIL: [Ghost; 3] = [
        Ghost {
            at: (24.0, 178.0),
            size: (40.0, 28.0),
            seen_by: 0.12,
        },
        Ghost {
            at: (52.0, 126.0),
            size: (108.0, 70.0),
            seen_by: 0.16,
        },
        Ghost {
            at: (110.0, 64.0),
            size: (190.0, 124.0),
            seen_by: 0.22,
        },
    ];

    let (played, motion) = (app.played, app.settings.motion);

    let scene = Scene::of(app).view(TALL, move |scene, within, on| {
        for ghost in TRAIL {
            ghost.draw(within, on);
        }

        let left = within.x + on.of(WINDOW.0).min(within.width * 0.34);
        let window = Rect::new(
            left,
            within.y + on.of(WINDOW.1),
            on.of(WINDOW.2).min(within.right() - left - on.of(20.0)),
            on.of(188.0),
        );

        on.come(Coming::from(Entrance::Of(played), comes_from(&motion, on)));
        scene.window_at(window, on);
        on.entered();
        scene.bar_within(within, BAR, on);
    });
    let play = in_a_card::acting(
        "play the animation",
        Icon::Play,
        words::play(),
        Message::PlayTheAnimation,
    );

    if app.settings.motion.is_on {
        scene.under(vec![Afloat {
            place: Rc::new(|within, (wide, _), measure| {
                const AWAY: f32 = 12.0;

                (
                    within.right() - wide - measure.of(AWAY),
                    within.y + measure.of(AWAY),
                )
            }),
            inner: play,
        }])
    } else {
        scene
    }
}

fn comes_from(motion: &Motion, on: &Sketch<'_>) -> (f32, f32) {
    let rises = match motion.style {
        Movement::Calm => 0.0,
        Movement::Hinge => 12.0,
        Movement::Depth => 24.0,
        Movement::Flow => 60.0,

        Movement::Custom => match motion.windows {
            Comes::Rising => 60.0,
            Comes::Growing => 24.0,
            Comes::Fading | Comes::AtOnce => 0.0,
        },
    };

    (0.0, on.of(rises))
}

fn styles(now: Movement) -> Element<Message> {
    const TALL: f32 = 84.0;
    const LEAST_WIDE: f32 = 88.0;

    let all: Vec<Element<Message>> = STYLES
        .into_iter()
        .map(|(name, about, style)| {
            let change = Change::to(|settings: &mut Settings| &mut settings.motion.style, style);

            scenes::pick(
                name(),
                TALL,
                style == now,
                change.into(),
                move |within, on| draw_a_style(style, style == now, within, on),
            )
            .told(about())
        })
        .collect();

    Element::Wrapped(all.len(), LEAST_WIDE, all)
}

fn draw_a_style(style: Movement, is_chosen: bool, within: Rect, on: &mut Sketch<'_>) {
    const SIGN: f32 = 26.0;

    let wear = *on.wear;
    let middle = within.width / on.measure.scale / 2.0;
    let ghost = |left: f32, top: f32, size, seen_by| Ghost {
        at: (middle + left, top),
        size,
        seen_by,
    };

    on.fill(within, wear.bar, 0.0);

    let ghosts: Vec<Ghost> = match style {
        Movement::Flow => vec![
            ghost(-7.0, 68.0, (14.0, 10.0), 0.08),
            ghost(-15.0, 53.0, (30.0, 20.0), 0.14),
            ghost(-25.0, 36.0, (50.0, 32.0), 0.22),
            ghost(-37.0, 15.0, (74.0, 48.0), 0.34),
        ],
        Movement::Hinge => vec![
            ghost(-36.0, 52.0, (72.0, 12.0), 0.1),
            ghost(-36.0, 36.0, (72.0, 28.0), 0.14),
            ghost(-36.0, 16.0, (72.0, 48.0), 0.26),
        ],
        Movement::Depth => vec![
            ghost(-47.0, 8.0, (94.0, 64.0), 0.07),
            ghost(-39.0, 14.0, (78.0, 52.0), 0.13),
            ghost(-31.0, 19.0, (62.0, 42.0), 0.24),
        ],
        Movement::Calm => vec![
            ghost(-52.0, 26.0, (32.0, 34.0), 0.07),
            ghost(-16.0, 26.0, (32.0, 34.0), 0.14),
            ghost(20.0, 26.0, (32.0, 34.0), 0.26),
        ],
        Movement::Custom => Vec::new(),
    };

    for ghost in ghosts {
        ghost.draw(within, on);
    }

    if style == Movement::Custom {
        let ink = if is_chosen {
            wear.accent_ink
        } else {
            wear.faint
        };

        on.icon_within(within, SIGN, Icon::Sliders, ink, wear.bar);
    }
}
