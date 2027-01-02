use std::{cell::RefCell, rc::Rc};

use vde_config::MacroStep;
use vde_toolkit::{
    Drawn, Element, Stroke,
    widgets::{Ink, Rect, Size, Sketch},
};

use super::said;
use crate::{Message, words};

const BAR_HEIGHT: f32 = 34.0;
const BAR_RADIUS: f32 = 7.0;
const SEG_RADIUS: f32 = 4.0;
const SEG_GAP: f32 = 2.0;
const PAD: f32 = 4.0;
const MIN_ACT_WEIGHT: f32 = 12.0;
const MIN_WAIT_WEIGHT: f32 = 14.0;
const MAX_WAIT_WEIGHT: f32 = 72.0;
const MIN_SEG_PX: f32 = 16.0;

#[derive(Clone, Default)]
pub struct KeptTimeline {
    spans: Rc<RefCell<Vec<(f32, f32)>>>,
}

impl KeptTimeline {
    pub fn index_at(&self, across: f32) -> Option<usize> {
        let spans = self.spans.borrow();

        spans
            .iter()
            .position(|&(start, end)| across >= start && across <= end)
            .or_else(|| {
                spans
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        let da = ((a.0 + a.1) / 2.0 - across).abs();
                        let db = ((b.0 + b.1) / 2.0 - across).abs();

                        da.total_cmp(&db)
                    })
                    .map(|(idx, _)| idx)
            })
    }
}

pub fn view(
    steps: &[MacroStep],
    selected: Option<usize>,
    are_arranged: bool,
    kept: KeptTimeline,
    on_select: impl Fn(usize) -> Message + 'static,
) -> Element<Message> {
    let total_ms = said::total_duration_ms(steps);
    let spoken = words::macros_timeline_spoken(
        said::steps_summary(steps.len()),
        said::duration_text(total_ms),
    );
    let steps_owned = steps.to_vec();
    let kept_draw = kept.clone();
    let kept_click = kept;

    Element::Drawn(Drawn {
        wide: None,
        tall: BAR_HEIGHT,
        draw: Rc::new(move |rect, on| {
            draw_bar(&steps_owned, selected, are_arranged, &kept_draw, rect, on);
        }),
    })
    .stroked(move |stroke| {
        if let Stroke::Begins { across, .. } = stroke
            && let Some(index) = kept_click.index_at(across)
        {
            on_select(index)
        } else {
            Message::Ready
        }
    })
    .called(spoken)
}

fn draw_bar(
    steps: &[MacroStep],
    selected: Option<usize>,
    are_arranged: bool,
    kept: &KeptTimeline,
    rect: Rect,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let radius = on.of(BAR_RADIUS);
    let thin = on.thin();

    on.fill(rect, wear.raised, radius);
    on.border(rect, wear.line, radius, thin);

    let mut spans = kept.spans.borrow_mut();

    spans.clear();

    if steps.is_empty() {
        let ink = Ink::of(wear.faint, wear.raised).sized(Size::Small);

        on.middle(rect, words::macros_timeline_empty(), ink);
        return;
    }

    let pad = on.of(PAD);
    let gap = on.of(SEG_GAP);
    let inner = rect.inset(pad);
    let total_gaps = gap * steps.len().saturating_sub(1) as f32;

    let avail = (inner.width - total_gaps).max(1.0);

    let weights = segment_weights(steps);
    let sum_weight: f32 = weights.iter().sum::<f32>().max(1.0);
    let min_px = on.of(MIN_SEG_PX).min(avail / steps.len() as f32);

    let mut widths: Vec<f32> = weights
        .iter()
        .map(|w| (avail * (*w / sum_weight)).max(min_px))
        .collect();

    let total_w: f32 = widths.iter().sum();

    if total_w > avail && total_w > 0.0 {
        let scale = avail / total_w;

        for w in &mut widths {
            *w *= scale;
        }
    }

    let seg_radius = on.of(SEG_RADIUS);
    let full_w = rect.width.max(1.0);
    let mut x = inner.x;

    for (index, (step, width)) in steps.iter().zip(widths).enumerate() {
        let seg = Rect::new(x, inner.y, width, inner.height);
        let start = ((seg.x - rect.x) / full_w).clamp(0.0, 1.0);
        let end = ((seg.right() - rect.x) / full_w).clamp(0.0, 1.0);

        spans.push((start, end));

        let is_selected = selected == Some(index);
        let is_wait = matches!(step, MacroStep::Wait(_));

        let (fill, text_color, border) = if is_selected {
            (wear.accent, wear.on_accent, Some(wear.accent_ink))
        } else if is_wait {
            (wear.ground, wear.faint, Some(wear.line))
        } else {
            (wear.lifted, wear.text, None)
        };

        on.fill(seg, fill, seg_radius);

        if let Some(edge) = border {
            on.border(seg, edge, seg_radius, thin);
        }

        let label = said::step_timeline_label(*step, are_arranged);
        let label_w = on.measure.width_in(Size::Small, &label);

        if label_w + on.of(6.0) <= seg.width {
            let ink = Ink::of(text_color, fill).sized(Size::Small);
            let ink = if is_selected { ink.bold() } else { ink };

            on.middle(seg, &label, ink);
        }

        x += width + gap;
    }
}

fn segment_weights(steps: &[MacroStep]) -> Vec<f32> {
    let max_wait = steps
        .iter()
        .filter_map(|step| match step {
            MacroStep::Wait(ms) => Some(*ms as f32),
            _ => None,
        })
        .fold(0.0f32, f32::max)
        .max(1.0);

    steps
        .iter()
        .map(|step| match step {
            MacroStep::Wait(ms) => {
                let share = (*ms as f32 / max_wait).clamp(0.0, 1.0);

                MIN_WAIT_WEIGHT + share * (MAX_WAIT_WEIGHT - MIN_WAIT_WEIGHT)
            }

            _ => MIN_ACT_WEIGHT,
        })
        .collect()
}
