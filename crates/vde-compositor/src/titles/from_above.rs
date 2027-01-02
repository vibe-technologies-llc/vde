use vde_core::{Picture, Rect, Rgb, Scale, Size};
use vde_render::{Letters, Round, Scene, Sketched};
use vde_theme::mixed;
use vde_widgets::{Icon, Ink, Shape, Sketch};

use super::{Titles, at_rest, rect_of};
use crate::{
    shell::{
        CORNER_FROM_ABOVE, CORNER_OF_A_DESK, Fill, Plate, RING, SIDE_OF_AN_ICON, Shell, SurfaceId,
    },
    words,
};

const FRAME_OF_A_FILM: i32 = 4;
const WHITE: Rgb = Rgb::new(255, 255, 255);
const BLACK: Rgb = Rgb::new(0, 0, 0);

pub struct Below {
    title: String,
    icon: Option<Picture>,
    size: (i32, i32),
    shapes: Vec<Shape>,
}

impl Titles {
    pub fn draw_a_plate(
        &self,
        plate: &Plate,
        (shell, letters): (&Shell, &Letters),
        (area, scale): (Rect, Scale),
        scene: &mut Scene,
    ) {
        let shapes = match plate.fill {
            Fill::Title(frame) => self.title_below(frame, shell, letters, (area, scale)),
            fill => self.shapes_from_above(fill, (shell, letters), (area, scale)),
        };

        scene.round(Some(Round {
            window: rect_of(area),
            corner: 0.0,
            opacity: plate.opacity,
        }));
        scene.sketched(Sketched {
            shapes,
            from: (area.origin.x as f32, area.origin.y as f32),
            scale: scale.factor() as f32,
            stretched: (1.0, 1.0),
        });
        scene.round(None);
    }

    pub fn frame_a_film(
        &self,
        (part, screen): (Rect, Size),
        opacity: f32,
        drawn_with: (&Shell, &Letters),
        scale: Scale,
        scene: &mut Scene,
    ) {
        let whole = Rect {
            size: screen,
            ..Rect::default()
        };
        let around = part.inset(-scale.to_physical(FRAME_OF_A_FILM));

        if let Some(area) = around.shared_with(&whole) {
            let plate = Plate {
                area,
                fill: Fill::AroundAFilm,
                opacity,
            };

            self.draw_a_plate(&plate, drawn_with, (area, scale), scene);
        }
    }

    fn shapes_from_above(
        &self,
        fill: Fill,
        (shell, letters): (&Shell, &Letters),
        (area, scale): (Rect, Scale),
    ) -> Vec<Shape> {
        let mut measures = self.measures.borrow_mut();

        let measure = measures
            .entry(scale)
            .or_insert_with(|| letters.measure(scale.factor() as f32));
        let whole = rect_of(Rect {
            size: area.size,
            ..Rect::default()
        });

        let wear = self.head.wear;
        let mut on = Sketch::new(&self.head.wear, measure);

        match fill {
            Fill::Desk => on.fill(whole, wear.raised, on.of(CORNER_OF_A_DESK as f32)),

            Fill::AroundADesk { is_marked: true } => on.border(
                whole,
                wear.accent,
                on.of((CORNER_OF_A_DESK + RING) as f32),
                on.of(RING as f32),
            ),

            Fill::AroundADesk { is_marked: false } => on.border(
                whole,
                wear.line,
                on.of(CORNER_OF_A_DESK as f32) + on.thin(),
                on.thin(),
            ),

            Fill::NameOfADesk { desk, is_shown } => write_on_the_wallpaper(
                &mut on,
                whole,
                &shell.name_of_the_desk(desk),
                white().small().bold_if(is_shown),
            ),

            Fill::NameOfAnotherDesk => write_on_the_wallpaper(
                &mut on,
                whole,
                words::new_desktop(),
                white().small(),
            ),

            Fill::AnotherDesk { is_pointed } => {
                const DARKENED: f32 = 0.28;
                const LIT: f32 = 0.1;
                const PLUS: f32 = 20.0;

                let corner = on.of(CORNER_OF_A_DESK as f32);

                on.faded(whole, BLACK, DARKENED, corner);

                if is_pointed {
                    on.faded(whole, WHITE, LIT, corner);
                }

                on.icon_within(whole, PLUS, Icon::Plus, WHITE, BLACK);
            }

            Fill::NoWindows => {
                const SIGN: f32 = 32.0;

                let (above, below) = (
                    vde_widgets::Rect {
                        height: on.of(SIGN).round(),
                        ..whole
                    },
                    on.of(SIGN + 8.0).round(),
                );

                on.icon_within(above, SIGN, Icon::Windows, WHITE, BLACK);
                write_on_the_wallpaper(
                    &mut on,
                    vde_widgets::Rect {
                        y: whole.y + below,
                        height: whole.height - below,
                        ..whole
                    },
                    words::no_open_windows(),
                    white().bold(),
                );
            }

            Fill::AroundTheChosen => on.border(
                whole,
                wear.accent,
                on.of((CORNER_FROM_ABOVE + RING) as f32),
                on.of(RING as f32),
            ),

            Fill::Close { is_pointed } => {
                const CROSS: f32 = 13.0;
                const CORNER: f32 = 6.0;
                const LIT_BY_DANGER: f32 = 0.2;

                let (ground, ink) = if is_pointed {
                    (mixed(wear.raised, wear.danger, LIT_BY_DANGER), wear.danger)
                } else {
                    (wear.raised, wear.text)
                };
                let corner = on.of(CORNER);

                on.fill(whole, ground, corner);
                on.border(whole, wear.line, corner, on.thin());
                on.icon_within(whole, CROSS, Icon::Close, ink, ground);
            }

            Fill::Landing => {
                const CORNER: f32 = 12.0;
                const SEEN_THROUGH: f32 = 0.08;

                on.faded(whole, wear.accent, SEEN_THROUGH, on.of(CORNER));
                on.border(whole, wear.accent, on.of(CORNER), on.of(2.0));
            }

            Fill::AroundAFilm => draw_the_frame(&mut on, whole),
            Fill::Title(_) | Fill::Switcher => {}
        }

        on.shapes
    }

    fn title_below(
        &self,
        frame: SurfaceId,
        shell: &Shell,
        letters: &Letters,
        (area, scale): (Rect, Scale),
    ) -> Vec<Shape> {
        let Some(framed) = shell.frame_of(frame) else {
            return Vec::new();
        };
        let mut seen = self.seen_from_above.borrow_mut();

        let icon = shell.icon_of_frame(frame, scale.to_physical(SIDE_OF_AN_ICON).unsigned_abs());
        let title = if framed.title.is_empty() {
            framed.app_id
        } else {
            framed.title
        };
        let size = (area.size.width, area.size.height);

        let is_as_it_was = seen
            .get(&(frame, scale))
            .is_some_and(|below| (&below.title, &below.icon, below.size) == (&title, &icon, size));

        if !is_as_it_was {
            let shapes = self.title_with(&title, icon.as_ref(), letters, (area, scale));

            seen.insert(
                (frame, scale),
                Below {
                    title,
                    icon,
                    size,
                    shapes,
                },
            );
        }

        seen.get(&(frame, scale))
            .map(|below| below.shapes.clone())
            .unwrap_or_default()
    }

    fn title_with(
        &self,
        title: &str,
        icon: Option<&Picture>,
        letters: &Letters,
        (area, scale): (Rect, Scale),
    ) -> Vec<Shape> {
        const ASIDE: f32 = 10.0;
        const BESIDE_THE_ICON: f32 = 8.0;

        let mut measures = self.measures.borrow_mut();

        let measure = measures
            .entry(scale)
            .or_insert_with(|| letters.measure(scale.factor() as f32));
        let whole = rect_of(Rect {
            size: area.size,
            ..Rect::default()
        });
        let mut on = Sketch::new(&self.head.wear, measure);

        let side = on.of(SIDE_OF_AN_ICON as f32);
        let before = if icon.is_some() {
            side + on.of(BESIDE_THE_ICON)
        } else {
            0.0
        };
        let around = 2.0 * on.of(ASIDE);

        let most = (whole.width - around - before).max(0.0);
        let wide = before + measure.width_of(title).min(most);

        let centred = whole.centered((wide + around).ceil(), whole.height);
        let start = centred.x + on.of(ASIDE);

        let (icon_at, title_at) = if self.head.order.is_leftward {
            (centred.right() - on.of(ASIDE) - side, start)
        } else {
            (start, start + before)
        };

        if let Some(icon) = icon {
            let within = vde_widgets::Rect::new(icon_at, 0.0, side, whole.height);

            on.picture_amid(within, side, icon);
        }

        write_from_the_left_on_the_wallpaper(
            &mut on,
            vde_widgets::Rect::new(title_at, 0.0, (wide - before).ceil() + 1.0, whole.height),
            title,
            white(),
        );
        at_rest(&on.shapes, whole, scale.factor() as f32)
    }
}

const fn white() -> Ink {
    Ink::of(WHITE, BLACK)
}

fn write_on_the_wallpaper(on: &mut Sketch<'_>, rect: vde_widgets::Rect, text: &str, ink: Ink) {
    let width = on
        .measure
        .width_as(ink.size, ink.is_bold, text)
        .min(rect.width)
        .ceil();

    write_from_the_left_on_the_wallpaper(
        on,
        vde_widgets::Rect {
            x: (rect.x + (rect.width - width) / 2.0).round(),
            width,
            ..rect
        },
        text,
        ink,
    );
}

fn write_from_the_left_on_the_wallpaper(
    on: &mut Sketch<'_>,
    rect: vde_widgets::Rect,
    text: &str,
    ink: Ink,
) {
    const SHADOW: [(f32, f32, f32); 4] = [
        (0.0, 1.0, 0.5),
        (-1.0, 1.0, 0.2),
        (1.0, 1.0, 0.2),
        (0.0, 2.0, 0.25),
    ];

    for (right, down, opacity) in SHADOW {
        let (right, down) = (on.of(right), on.of(down));

        on.left(
            vde_widgets::Rect {
                x: rect.x + right,
                y: rect.y + down,
                ..rect
            },
            text,
            Ink::of(BLACK, BLACK).sized(ink.size).bold_if(ink.is_bold),
        );

        if let Some(Shape::Text { tint, .. }) = on.shapes.last_mut() {
            *tint = tint.faded(opacity);
        }
    }

    on.left(rect, text, ink);
}

fn draw_the_frame(on: &mut Sketch<'_>, whole: vde_widgets::Rect) {
    const LINE: f32 = 2.0;
    const LONGEST_CORNER: f32 = 24.0;

    let danger = on.wear.danger;
    let thick = on.of(FRAME_OF_A_FILM as f32);
    let line = on.of(LINE);

    let inner = vde_widgets::Rect::new(
        whole.x + thick - line,
        whole.y + thick - line,
        whole.width - 2.0 * (thick - line),
        whole.height - 2.0 * (thick - line),
    );
    let long = on
        .of(LONGEST_CORNER)
        .min(whole.width.min(whole.height) / 3.0)
        .round();

    on.border(inner, danger, 0.0, line);

    for (x, y, width, height) in [
        (whole.x, whole.y, long, thick),
        (whole.x, whole.y, thick, long),
        (whole.right() - long, whole.y, long, thick),
        (whole.right() - thick, whole.y, thick, long),
        (whole.x, whole.bottom() - thick, long, thick),
        (whole.x, whole.bottom() - long, thick, long),
        (whole.right() - long, whole.bottom() - thick, long, thick),
        (whole.right() - thick, whole.bottom() - long, thick, long),
    ] {
        on.fill(
            vde_widgets::Rect::new(x, y, width, height),
            danger,
            thick / 2.0,
        );
    }
}
