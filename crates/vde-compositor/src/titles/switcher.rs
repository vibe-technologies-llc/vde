use vde_config::{BEHIND_A_PANE, Glass, hidden_by_a_pane, light_of};
use vde_core::{Picture, Rect, Rgb, Scale};
use vde_render::{Blurred, Letters, Round, Scene, Sketched};
use vde_theme::mixed;
use vde_widgets::{Icon, Ink, Measure, Shape, Sketch};

use super::{DrawnTile, Titles, rect_of};
use crate::shell::{SeenSwitcher, Shell, Shows, Switched, Tile};

const CHOSEN: f32 = 0.19;
const SIDE_OF_A_MINIMIZED_ONE: i32 = 32;

#[derive(Clone, Copy, Debug)]
pub struct Manner {
    pub scale: Scale,
    pub glass: Option<Glass>,
    pub is_for_others: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tiled {
    tile: Tile,
    switched: Switched,
    icon: Option<Picture>,
    large_icon: Option<Picture>,
    is_chosen: bool,
    is_pointed: bool,
    is_cross_pointed: bool,
}

impl Tiled {
    const fn side_of_its_icon(&self) -> i32 {
        const IN_A_TITLE: i32 = 16;
        const ALONE: i32 = 48;

        if self.tile.shows.is_some() {
            IN_A_TITLE
        } else {
            ALONE
        }
    }
}

impl Titles {
    pub fn draw_the_switcher(
        &self,
        (shell, letters): (&Shell, &Letters),
        on_screen: impl Fn(Rect) -> Rect,
        manner: &Manner,
        scene: &mut Scene,
    ) {
        let Some(seen) = shell.switcher() else {
            return;
        };
        let mut measures = self.measures.borrow_mut();

        let measure = measures
            .entry(manner.scale)
            .or_insert_with(|| letters.measure(manner.scale.factor() as f32));

        self.draw_the_card(&seen, &on_screen, manner, measure, scene);

        let mut drawn = self.tiled.borrow_mut();

        for tile in seen.board.seen() {
            let is_pointed = seen.pointed == Some(tile.at);
            let mut tiled = Tiled {
                tile: in_pixels(tile, &on_screen),
                switched: seen.windows[tile.at].clone(),
                icon: None,
                large_icon: None,
                is_chosen: seen.chosen == tile.at,
                is_pointed,
                is_cross_pointed: is_pointed && seen.is_cross_pointed,
            };

            let icon_at = |side: i32| {
                shell.icon_of_frame(
                    tiled.switched.frame,
                    manner.scale.to_physical(side).unsigned_abs(),
                )
            };
            let has_a_large_one = tile.shows.is_some() && tiled.switched.is_put_away;

            (tiled.icon, tiled.large_icon) = (
                icon_at(tiled.side_of_its_icon()),
                has_a_large_one
                    .then(|| icon_at(SIDE_OF_A_MINIMIZED_ONE))
                    .flatten(),
            );

            if manner.is_for_others && shell.is_kept_from_captures(tiled.switched.frame) {
                tiled.switched.title.clear();
            }

            let key = (tiled.switched.frame, manner.scale);

            if drawn.get(&key).is_none_or(|known| known.tiled != tiled) {
                let shapes = self.shapes_of_a_tile(&tiled, measure);

                drawn.insert(key, DrawnTile { tiled, shapes });
            }

            if let Some(known) = drawn.get(&key) {
                scene.sketched(sketched(known.shapes.clone(), manner.scale));
            }
        }
    }

    fn draw_the_card(
        &self,
        seen: &SeenSwitcher,
        on_screen: impl Fn(Rect) -> Rect,
        manner: &Manner,
        measure: &Measure,
        scene: &mut Scene,
    ) {
        const CORNER: f32 = 12.0;
        const SHADOW: f32 = 0.26;

        let wear = self.head.wear;
        let area = on_screen(seen.board.card);
        let mut on = Sketch::new(&self.head.wear, measure);

        let (card, corner) = (rect_of(area), on.of(CORNER));

        if let Some(glass) = &manner.glass {
            scene.round(Some(Round {
                window: card,
                corner,
                opacity: 1.0,
            }));
            scene.blurred(Blurred {
                area,
                around: area,
                shape: scene.items().len(),
                spread: (glass.spreads() * manner.scale.factor()) as f32,
                grain: glass.grain(),
                opacity: 1.0,
            });
            scene.round(None);
            on.shade(card, on.of(22.0), SHADOW);
            on.faded(card, wear.ground, hides(wear.ground, glass), corner);
            on.border(card, wear.line, corner, on.thin());
        } else {
            on.card(card, wear.ground, corner);
        }

        if let Some(title) = seen.board.title {
            on.middle(
                rect_of(on_screen(title)),
                &seen.windows[seen.chosen].title,
                Ink::of(wear.text, wear.ground),
            );
        }

        scene.sketched(sketched(on.finished(), manner.scale));
    }

    fn shapes_of_a_tile(&self, tiled: &Tiled, measure: &Measure) -> Vec<Shape> {
        const POINTED: f32 = 0.07;

        let wear = self.head.wear;
        let mut on = Sketch::new(&self.head.wear, measure);

        let whole = rect_of(tiled.tile.area);
        let behind = if tiled.is_chosen {
            tinted(&mut on, whole, wear.accent, CHOSEN)
        } else if tiled.is_pointed {
            tinted(&mut on, whole, wear.text, POINTED)
        } else {
            wear.ground
        };

        draw_the_icon(
            &mut on,
            rect_of(tiled.tile.icon),
            tiled.icon.as_ref(),
            behind,
        );

        if tiled.tile.shows.is_some() {
            draw_the_head(&mut on, tiled, behind);
            draw_the_place_of_the_picture(&mut on, tiled);
        }

        on.finished()
    }
}

fn tinted(on: &mut Sketch<'_>, whole: vde_widgets::Rect, tone: Rgb, share: f32) -> Rgb {
    const CORNER: f32 = 9.0;

    let ground = on.wear.ground;
    let wanted = mixed(ground, tone, share);
    let corner = on.of(CORNER);

    on.faded(whole, tone, veil_of(ground, tone, wanted), corner);
    wanted
}

fn veil_of(ground: Rgb, tone: Rgb, wanted: Rgb) -> f32 {
    let light = |colour: Rgb| {
        [colour.red, colour.green, colour.blue]
            .map(|channel| light_of(f32::from(channel) / 255.0))
            .into_iter()
            .sum::<f32>()
    };
    let (from, to) = (light(ground), light(tone));

    if (to - from).abs() < f32::EPSILON {
        0.0
    } else {
        ((light(wanted) - from) / (to - from)).clamp(0.0, 1.0)
    }
}

fn draw_the_icon(
    on: &mut Sketch<'_>,
    within: vde_widgets::Rect,
    icon: Option<&Picture>,
    behind: Rgb,
) {
    match icon {
        Some(icon) => on.picture_amid(within, within.height, icon),
        None => on.icon(within, Icon::Window, on.wear.faint, behind),
    }
}

fn draw_the_head(on: &mut Sketch<'_>, tiled: &Tiled, behind: Rgb) {
    const BESIDE: f32 = 8.0;
    const CROSS: f32 = 12.0;
    const CORNER_OF_THE_CROSS: f32 = 5.0;
    const LIT_BY_DANGER: f32 = 0.2;

    let Some(shows) = tiled.tile.shows else {
        return;
    };
    let wear = *on.wear;
    let title = rect_of(shows.title);
    let ink = if tiled.is_chosen {
        wear.accent_ink
    } else {
        wear.text
    };

    let mut right = title.right();

    if tiled.is_pointed {
        let close = rect_of(shows.close);
        let (ground, ink) = if tiled.is_cross_pointed {
            let ground = mixed(behind, wear.danger, LIT_BY_DANGER);

            on.fill(close, ground, on.of(CORNER_OF_THE_CROSS));
            (ground, wear.danger)
        } else {
            (behind, ink)
        };

        on.icon_within(close, CROSS, Icon::Close, ink, ground);
        right = close.x - on.of(BESIDE) / 2.0;
    }

    if let Some(desk) = tiled.switched.desk {
        let width = on.right(
            vde_widgets::Rect {
                width: right - title.x,
                ..title
            },
            &(desk + 1).to_string(),
            Ink::of(wear.faint, behind).small(),
        );

        right -= width + on.of(BESIDE);
    }

    on.left(
        vde_widgets::Rect {
            width: (right - title.x).max(0.0),
            ..title
        },
        &tiled.switched.title,
        Ink::of(ink, behind),
    );
}

fn draw_the_place_of_the_picture(on: &mut Sketch<'_>, tiled: &Tiled) {
    const CORNER: f32 = 5.0;

    let Some(shows) = tiled.tile.shows else {
        return;
    };
    let wear = *on.wear;
    let (picture, thin) = (rect_of(shows.picture), on.thin());
    let ground = if tiled.switched.is_put_away {
        wear.raised
    } else {
        wear.ground
    };

    on.fill(picture.inset(-thin), wear.line, on.of(CORNER) + thin);
    on.fill(picture, ground, on.of(CORNER));

    if tiled.switched.is_put_away {
        let side = on.of(SIDE_OF_A_MINIMIZED_ONE as f32).round();

        draw_the_icon(
            on,
            picture.centered(side, side),
            tiled.large_icon.as_ref(),
            ground,
        );
    }
}

fn hides(ground: Rgb, glass: &Glass) -> f32 {
    const CALMER_THAN_A_SEARCH: f32 = 0.5;
    const OF_A_BRIGHT_ONE: f32 = 0.6;

    let seen_through = glass.seen_through() * CALMER_THAN_A_SEARCH;
    let [red, green, blue] =
        [ground.red, ground.green, ground.blue].map(|channel| f32::from(channel) / 255.0);

    let brightness = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    let share = if brightness > BEHIND_A_PANE {
        seen_through * OF_A_BRIGHT_ONE
    } else {
        seen_through
    };

    hidden_by_a_pane(brightness, share).clamp(0.05, 1.0)
}

fn in_pixels(tile: &Tile, on_screen: impl Fn(Rect) -> Rect) -> Tile {
    Tile {
        area: on_screen(tile.area),
        icon: on_screen(tile.icon),
        shows: tile.shows.map(|shows| Shows {
            title: on_screen(shows.title),
            close: on_screen(shows.close),
            picture: on_screen(shows.picture),
        }),
        ..*tile
    }
}

fn sketched(shapes: Vec<Shape>, scale: Scale) -> Sketched {
    Sketched {
        shapes,
        from: (0.0, 0.0),
        scale: scale.factor() as f32,
        stretched: (1.0, 1.0),
    }
}
