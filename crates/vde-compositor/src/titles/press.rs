use vde_core::{Rect, Rgb, Scale};
use vde_render::{Letters, Scene, Sketched};
use vde_theme::{Wear, mixed};
use vde_widgets::{Ink, Measure, Rect as BoxRect, Size, Sketch};

use super::{Titles, rect_of};
use crate::{
    shell::{PressWord, SeenPress, Shell},
    words,
};

const CORNER: f32 = 5.0;
const NOTICE_CORNER: f32 = 10.0;
const SHADOW_REACH: f32 = 8.0;
const SHADOW_OPACITY: f32 = 0.26;
const PAD_X: f32 = 5.0;
const PAD_Y: f32 = 2.0;
const NOTICE_PAD_X: f32 = 12.0;
const NOTICE_PAD_Y: f32 = 7.0;
const NOTICE_MARGIN_BOTTOM: f32 = 16.0;
const GAP: f32 = 2.0;
const TYPED_WEAKEN: f32 = 0.45;

pub(crate) fn badge_colours(wear: Wear) -> (Rgb, Rgb, Rgb, Rgb) {
    let ground = wear.text;
    let border = wear.floor;
    let letter = wear.floor;
    let typed = mixed(wear.floor, wear.text, TYPED_WEAKEN);

    (ground, border, letter, typed)
}

impl Titles {
    pub fn draw_the_press(
        &self,
        (shell, letters): (&Shell, &Letters),
        on_screen: impl Fn(Rect) -> Rect,
        scale: Scale,
        scene: &mut Scene,
    ) {
        let Some(seen) = shell.seen_press() else {
            return;
        };
        let mut measures = self.measures.borrow_mut();

        let measure = measures
            .entry(scale)
            .or_insert_with(|| letters.measure(scale.factor() as f32));

        let shapes = self.shapes_of_press(&seen, on_screen, measure);

        if !shapes.is_empty() {
            scene.sketched(Sketched {
                shapes,
                from: (0.0, 0.0),
                scale: scale.factor() as f32,
                stretched: (1.0, 1.0),
            });
        }
    }

    fn shapes_of_press(
        &self,
        seen: &SeenPress,
        on_screen: impl Fn(Rect) -> Rect,
        measure: &Measure,
    ) -> Vec<vde_widgets::Shape> {
        let wear = self.head.wear;
        let mut on = Sketch::new(&wear, measure);
        let window = rect_of(on_screen(seen.window));

        if let Some(word) = seen.notice {
            draw_notice(&mut on, window, word);
            return on.finished();
        }

        let (badge_ground, badge_border, badge_letter, badge_typed) = badge_colours(wear);
        let pad_x = on.of(PAD_X);
        let pad_y = on.of(PAD_Y);
        let corner = on.of(CORNER);
        let shadow_reach = on.of(SHADOW_REACH);
        let gap = on.of(GAP);
        let thin = on.thin();
        let is_rtl = self.head.order.is_leftward;

        let small_ink = Ink::of(badge_letter, badge_ground).small().bold();
        let typed_ink = Ink::of(badge_typed, badge_ground).small().bold();
        let small_letters = measure.letters(Size::Small);
        let badge_height = (small_letters.height + pad_y * 2.0).ceil();

        let mut placed: Vec<BoxRect> = Vec::with_capacity(seen.badges.len());

        for badge in &seen.badges {
            let control = rect_of(on_screen(badge.area));
            let display: String = badge.label.to_uppercase();
            let text_width = measure.width_as(Size::Small, true, &display);
            let badge_width = (text_width + pad_x * 2.0).ceil().max(badge_height);

            let preferred_x = if is_rtl {
                control.right() - badge_width
            } else {
                control.x
            };
            let preferred_y = control.y;

            let rect = place_without_overlap(
                BoxRect::new(preferred_x, preferred_y, badge_width, badge_height),
                window,
                &placed,
                gap,
            );

            placed.push(rect);

            on.shade(rect, shadow_reach, SHADOW_OPACITY);
            on.fill(rect, badge_ground, corner);
            on.border(rect, badge_border, corner, thin);

            let text_x = (rect.x + ((rect.width - text_width) / 2.0).max(pad_x)).round();
            let text_y = small_letters.top_within(rect.y, rect.height);

            if badge.typed_chars > 0 {
                let split = display
                    .char_indices()
                    .nth(badge.typed_chars)
                    .map_or(display.len(), |(idx, _)| idx);
                let (typed_part, rest_part) = display.split_at(split);
                let typed_width = measure.width_as(Size::Small, true, typed_part);

                on.write(text_x, text_y, typed_part, typed_ink);

                if !rest_part.is_empty() {
                    on.write(text_x + typed_width, text_y, rest_part, small_ink);
                }
            } else {
                on.write(text_x, text_y, &display, small_ink);
            }
        }

        on.finished()
    }
}

fn draw_notice(on: &mut Sketch<'_>, window: BoxRect, word: PressWord) {
    let text = match word {
        PressWord::NoControls => words::press_no_controls(),
        PressWord::NoAccessibility => words::press_no_accessibility(),
        PressWord::JustEnabled => words::press_just_enabled(),
        PressWord::Gone => words::press_gone(),
        PressWord::Failed => words::press_failed(),
    };
    let wear = *on.wear;
    let pad_x = on.of(NOTICE_PAD_X);
    let pad_y = on.of(NOTICE_PAD_Y);
    let margin_bottom = on.of(NOTICE_MARGIN_BOTTOM);
    let corner = on.of(NOTICE_CORNER);
    let shadow_reach = on.of(SHADOW_REACH);
    let thin = on.thin();
    let ink = Ink::of(wear.text, wear.raised).small();
    let text_width = on.measure.width_in(Size::Small, text);
    let line_height = on.measure.letters(Size::Small).height;

    let width = (text_width + pad_x * 2.0)
        .ceil()
        .min(window.width.max(40.0));
    let height = (line_height + pad_y * 2.0).ceil();
    let x = window.x + ((window.width - width) / 2.0).max(0.0);
    let y = (window.bottom() - height - margin_bottom).max(window.y);

    let rect = BoxRect::new(x, y, width, height);

    on.shade(rect, shadow_reach, SHADOW_OPACITY);
    on.fill(rect, wear.raised, corner);
    on.border(rect, wear.line, corner, thin);
    on.middle(rect, text, ink);
}

fn place_without_overlap(
    preferred: BoxRect,
    bounds: BoxRect,
    placed: &[BoxRect],
    gap: f32,
) -> BoxRect {
    let clamp = |x: f32, y: f32| {
        let max_x = (bounds.right() - preferred.width).max(bounds.x);
        let max_y = (bounds.bottom() - preferred.height).max(bounds.y);

        BoxRect::new(
            x.clamp(bounds.x, max_x).round(),
            y.clamp(bounds.y, max_y).round(),
            preferred.width,
            preferred.height,
        )
    };

    let overlaps_any = |candidate: BoxRect| {
        placed.iter().any(|other| {
            candidate.x < other.right() + gap
                && candidate.right() + gap > other.x
                && candidate.y < other.bottom() + gap
                && candidate.bottom() + gap > other.y
        })
    };

    let base = clamp(preferred.x, preferred.y);

    if !overlaps_any(base) {
        return base;
    }

    let step_x = preferred.width + gap;
    let step_y = preferred.height + gap;

    for ring in 1..=12 {
        let r = ring as f32;
        let candidates = [
            (base.x + step_x * r, base.y),
            (base.x, base.y + step_y * r),
            (base.x - step_x * r, base.y),
            (base.x, base.y - step_y * r),
            (base.x + step_x * r, base.y + step_y * r),
            (base.x - step_x * r, base.y + step_y * r),
        ];

        for (cx, cy) in candidates {
            let candidate = clamp(cx, cy);

            if !overlaps_any(candidate) {
                return candidate;
            }
        }
    }

    base
}
