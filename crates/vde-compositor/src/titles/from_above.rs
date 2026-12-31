use vde_core::{Picture, Rect, Scale, Size};
use vde_render::{Letters, Round, Scene, Sketched};
use vde_widgets::{Icon, Ink, Shape, Sketch};

use super::{Titles, at_rest, rect_of};
use crate::shell::{
    CORNER_FROM_ABOVE, CORNER_OF_A_DESK, Fill, Plate, RING, SIDE_OF_AN_ICON, Shell, SurfaceId,
};

const FRAME_OF_A_FILM: i32 = 4;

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
            fill => self.shapes_from_above(fill, letters, (area, scale)),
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
        letters: &Letters,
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

            Fill::AroundADesk { is_shown: true } => {
                on.border(
                    whole,
                    wear.accent,
                    on.of(CORNER_OF_A_DESK as f32),
                    on.of(2.0),
                );
            }

            Fill::AroundADesk { is_shown: false } => {
                on.border(whole, wear.line, on.of(CORNER_OF_A_DESK as f32), on.thin());
            }

            Fill::AroundTheChosen => on.border(
                whole,
                wear.accent,
                on.of((CORNER_FROM_ABOVE + RING) as f32),
                on.of(RING as f32),
            ),

            Fill::Close { is_pointed } => {
                const CROSS: f32 = 14.0;

                let (ground, ink) = if is_pointed {
                    (wear.danger, wear.bar)
                } else {
                    (wear.raised, wear.text)
                };
                let radius = whole.height / 2.0;

                on.fill(whole, ground, radius);

                if !is_pointed {
                    on.border(whole, wear.line, radius, on.thin());
                }

                on.icon_within(whole, CROSS, Icon::Close, ink, ground);
            }

            Fill::Landing => {
                const CORNER: f32 = 12.0;
                const SEEN_THROUGH: f32 = 0.08;

                on.faded(whole, wear.accent, SEEN_THROUGH, on.of(CORNER));
                on.border(whole, wear.accent, on.of(CORNER), on.of(2.0));
            }

            Fill::AroundAFilm => draw_the_frame(&mut on, whole),
            Fill::Title(_) => {}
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
        let wear = self.head.wear;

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

        let pill = whole.centered((wide + around).ceil(), whole.height);
        let start = pill.x + on.of(ASIDE);

        let (icon_at, title_at) = if self.head.order.is_leftward {
            (pill.right() - on.of(ASIDE) - side, start)
        } else {
            (start, start + before)
        };

        on.fill(pill, wear.bar, on.of(CORNER_OF_A_DESK as f32));
        on.border(pill, wear.line, on.of(CORNER_OF_A_DESK as f32), on.thin());

        if let Some(icon) = icon {
            let within = vde_widgets::Rect::new(icon_at, 0.0, side, whole.height);

            on.picture_amid(within, side, icon);
        }

        on.left(
            vde_widgets::Rect::new(title_at, 0.0, (wide - before).ceil() + 1.0, whole.height),
            title,
            Ink::of(wear.text, wear.bar),
        );
        at_rest(&on.shapes, whole, scale.factor() as f32)
    }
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
