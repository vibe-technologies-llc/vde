use vde_config::{Glass, Settings};
use vde_toolkit::{
    Element, Setting,
    widgets::{Icon, Ink, Rect, Size, Sketch, mixed},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    scenes::Scene,
    sheet::{Change, Reach, Row, Sheet},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    blur: f64,
    see_through: f64,
    grain: f64,
}

type Said = fn() -> &'static str;

const SHARE: Reach<f64> = Reach {
    least: 0.0,
    most: 1.0,
    step: 0.01,
    unit: "%",
};
const LOOKS: [(Said, Said, Look); 3] = [
    (
        words::glass_subtle,
        words::glass_subtle_about,
        Look {
            blur: 0.15,
            see_through: 0.1,
            grain: 0.2,
        },
    ),
    (
        words::glass_balanced,
        words::glass_balanced_about,
        Look {
            blur: 0.5,
            see_through: 0.3,
            grain: 0.15,
        },
    ),
    (
        words::glass_clear,
        words::glass_clear_about,
        Look {
            blur: 0.3,
            see_through: 0.6,
            grain: 0.05,
        },
    ),
];

impl Look {
    fn of(glass: &Glass) -> Self {
        Self {
            blur: glass.blur,
            see_through: glass.see_through,
            grain: glass.grain,
        }
    }

    fn worn(self) -> Change {
        Change::by(move |settings| {
            settings.glass.blur = self.blur;
            settings.glass.see_through = self.see_through;
            settings.glass.grain = self.grain;
        })
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 16.0;

    let switch = sheet
        .switch(words::glass_on(), words::glass_on_about(), |settings| {
            &mut settings.glass.is_on
        })
        .briefly();

    sheet.picture("", BELOW, shown(app));

    if !app.settings.glass.is_on {
        sheet.group("", vec![switch]);
        return;
    }

    let whole = vec![
        switch,
        look_row(&app.settings.glass),
        sheet
            .share(
                words::glass_see_through(),
                words::glass_see_through_about(),
                Reach {
                    least: Glass::LEAST_SEEN_THROUGH,
                    most: Glass::MOST_SEEN_THROUGH,
                    ..SHARE
                },
                |settings| &mut settings.glass.see_through,
            )
            .briefly(),
        sheet.share(words::glass_strength(), "", SHARE, |settings| {
            &mut settings.glass.blur
        }),
        sheet
            .share(
                words::glass_noise(),
                words::glass_noise_about(),
                SHARE,
                |settings| &mut settings.glass.grain,
            )
            .briefly(),
    ];
    let places = vec![
        sheet
            .switch(words::glass_taskbar(), "", |settings: &mut Settings| {
                &mut settings.glass.taskbar
            })
            .with_a_sign(Icon::Window),
        sheet
            .switch(words::glass_cards(), "", |settings| {
                &mut settings.glass.cards
            })
            .with_a_sign(Icon::Start),
        sheet
            .switch(words::glass_menus(), "", |settings| {
                &mut settings.glass.menus
            })
            .with_a_sign(Icon::List),
        sheet
            .switch(words::glass_notifications(), "", |settings| {
                &mut settings.glass.notifications
            })
            .with_a_sign(Icon::Bell),
        sheet
            .switch(words::glass_search(), "", |settings| {
                &mut settings.glass.search
            })
            .with_a_sign(Icon::Search),
    ];

    sheet.group("", whole);
    sheet.group(words::glass_where(), places);
}

fn look_row(glass: &Glass) -> Row {
    let now = Look::of(glass);
    let chosen = LOOKS.iter().position(|(.., look)| *look == now);
    let about = chosen.map_or(words::glass_custom_about(), |chosen| LOOKS[chosen].1());

    let mut options: Vec<(String, Message)> = LOOKS
        .iter()
        .map(|(name, _, look)| (name().to_owned(), look.worn().into()))
        .collect();

    if chosen.is_none() {
        options.push((words::movement_custom().to_owned(), now.worn().into()));
    }

    let control = Setting::Choice {
        chosen: chosen.or(Some(LOOKS.len())),
        options,
    };

    Row::of(
        words::glass_look(),
        about,
        Element::setting(words::glass_look(), about, control, None),
    )
}

fn shown(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 250.0;
    const BAR: f32 = 0.56;

    let glass = app.settings.glass;
    let shows = move |is_glass: bool| {
        if glass.is_on && is_glass {
            glass.see_through as f32
        } else {
            0.0
        }
    };
    let (of_the_card, of_the_bar) = (
        shows(app.settings.glass.cards),
        shows(app.settings.glass.taskbar),
    );

    Scene::of(app).view(TALL, move |scene, within, on| {
        let window = Rect::new(
            within.x + (within.width * 0.32).round(),
            within.y + on.of(16.0),
            (within.width * 0.52).round(),
            within.height,
        );

        scene.window_at(window, on);

        let behind = |at, on: &mut Sketch<'_>| {
            scene.lie_softly_behind(at, within, window, on);
        };
        let bar = scene.bar_seen_through(within, (BAR, 1.0 - of_the_bar), on, |bar, on| {
            if of_the_bar > 0.0 {
                behind(bar, on);
            }
        });

        let card = Rect::new(
            within.x + on.of(30.0),
            bar.y - on.of(7.0) - on.of(172.0),
            on.of(290.0).min(within.width * 0.44),
            on.of(172.0),
        );

        if of_the_card > 0.0 {
            behind(card, on);
        }

        draw_a_menu(scene, card, 1.0 - of_the_card, on);
    })
}

fn draw_a_menu(scene: &Scene, card: Rect, seen_by: f32, on: &mut Sketch<'_>) {
    const COLUMNS: usize = 4;
    const ICON: f32 = 24.0;

    let wear = *on.wear;
    let (radius, thin) = (on.of(10.0), on.thin());

    if seen_by >= 1.0 {
        on.shade(card, on.of(14.0), 0.28);
    }

    on.faded(card, wear.ground, seen_by, radius);
    on.border(card, wear.line, radius, thin);

    let field = Rect::new(
        card.x + on.of(10.0),
        card.y + on.of(10.0),
        card.width - on.of(20.0),
        on.of(24.0),
    );
    let sign = Rect {
        x: field.x + on.of(8.0),
        width: on.of(12.0),
        ..field
    };

    on.fill(field, wear.raised, on.of(6.0));
    on.icon_within(sign, 12.0, Icon::Search, wear.faint, wear.raised);
    on.left(
        Rect {
            x: sign.right() + on.of(7.0),
            width: field.width - on.of(30.0),
            ..field
        },
        common::search(),
        Ink::of(wear.faint, wear.raised).sized(Size::OfAPicture),
    );

    let across = field.width / COLUMNS as f32;
    let down = on.of(56.0);
    let side = on.of(ICON);
    let icons = scene.icons();

    if icons.is_empty() {
        return;
    }

    for place in 0..2 * COLUMNS {
        let (column, row) = (place % COLUMNS, place / COLUMNS);

        let cell = Rect::new(
            field.x + column as f32 * across,
            field.bottom() + on.of(14.0) + row as f32 * down,
            across,
            down,
        );
        let at = Rect {
            height: side,
            ..cell
        };

        let name = Rect::new(
            cell.x + (cell.width * 0.25).round(),
            at.bottom() + on.of(7.0),
            (cell.width * 0.5).round(),
            on.of(4.0),
        );

        on.picture_amid(at, side, &icons[place % icons.len()]);
        on.fill(name, mixed(wear.ground, wear.text, 0.25), on.of(2.0));
    }
}
