use std::rc::Rc;

use vde_toolkit::{
    Drawn, Element, Stroke,
    widgets::{Ink, Rect, Size, Sketch},
};

use super::said;
use crate::{Message, words};

const PAD_HEIGHT: f32 = 82.0;
const PAD_HEIGHT_LARGE: f32 = 104.0;
const PAD_RADIUS: f32 = 8.0;
const MARGIN_X: f32 = 16.0;
const HINT_TOP: f32 = 6.0;
const BAR_THICKNESS: f32 = 2.5;
const REF_THICKNESS: f32 = 1.5;
const DOT_SIDE: f32 = 7.0;
const REF_DOT_SIDE: f32 = 6.0;
const DASH_LEN: f32 = 5.0;
const DASH_GAP: f32 = 4.0;
const LABEL_GAP: f32 = 10.0;
const MIN_BAR: f32 = 24.0;
const LIVE_RING: f32 = 14.0;
const LIVE_DOT: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeelDpi {
    Unknown,
    Known(u16),
    Set(u16),
}

#[derive(Clone, Copy, Debug)]
pub struct Feel {
    pub dpi: FeelDpi,
    pub previous_dpi: Option<u16>,
    pub pointer: Option<(f32, f32)>,
}

pub fn view(
    mouse_name: &str,
    feel: Feel,
    is_large: bool,
    on_stroke: impl Fn(Stroke) -> Message + 'static,
) -> Element<Message> {
    let spoken = match feel.dpi {
        FeelDpi::Unknown => words::pointing_dpi_feel_spoken_unknown(mouse_name),

        FeelDpi::Known(current) => match feel.previous_dpi.filter(|&prev| prev != current) {
            Some(previous) => words::pointing_dpi_feel_spoken_compared(
                said::dpi_number(current),
                mouse_name,
                said::dpi_number(previous),
                said::ratio_text(current, previous),
            ),

            None => words::pointing_dpi_feel_spoken(said::dpi_number(current), mouse_name),
        },

        FeelDpi::Set(current) => match feel.previous_dpi.filter(|&prev| prev != current) {
            Some(previous) => words::pointing_dpi_feel_spoken_compared_set(
                said::dpi_number(current),
                mouse_name,
                said::dpi_number(previous),
                said::ratio_text(current, previous),
            ),

            None => words::pointing_dpi_feel_spoken_set(said::dpi_number(current), mouse_name),
        },
    };

    Element::Drawn(Drawn {
        wide: None,
        tall: if is_large {
            PAD_HEIGHT_LARGE
        } else {
            PAD_HEIGHT
        },
        draw: Rc::new(move |rect, on| draw_pad(feel, rect, on)),
    })
    .stroked(on_stroke)
    .called(spoken)
}

fn draw_pad(feel: Feel, rect: Rect, on: &mut Sketch<'_>) {
    let wear = *on.wear;
    let radius = on.of(PAD_RADIUS);
    let thin = on.thin();

    on.fill(rect, wear.ground, radius);
    on.border(rect, wear.line, radius, thin);

    let saved_clip = on.clip_within(rect.inset(thin));

    draw_reference_ticks(rect, on);

    let margin = on.of(MARGIN_X);
    let hint = match feel.dpi {
        FeelDpi::Unknown => words::pointing_dpi_feel_unknown(),
        FeelDpi::Known(_) | FeelDpi::Set(_) => words::pointing_dpi_feel_hint(),
    };
    let hint_height = on.measure.small.height.max(on.of(16.0));

    let hint_rect = Rect::new(
        rect.x + margin,
        rect.y + on.of(HINT_TOP),
        (rect.width - margin * 2.0).max(0.0),
        hint_height,
    );
    let hint_ink = Ink::of(wear.faint, wear.ground).sized(Size::Small);

    on.right(hint_rect, hint, hint_ink);

    let usable_top = hint_rect.bottom() + on.of(4.0);
    let usable_height = (rect.bottom() - on.of(8.0) - usable_top).max(on.of(24.0));

    let (current_dpi, is_set) = match feel.dpi {
        FeelDpi::Unknown => {
            let inset = on.of(12.0);
            let dash_rect = Rect::new(
                rect.x + margin + inset,
                usable_top,
                (rect.width - margin * 2.0 - inset).max(0.0),
                usable_height,
            );
            let dash_ink = Ink::of(wear.faint, wear.ground).sized(Size::Large).bold();

            on.left(dash_rect, words::pointing_dpi_unknown(), dash_ink);

            if let Some((across, down)) = feel.pointer {
                draw_pointer((across, down), rect, on);
            }

            on.clip_to(saved_clip);
            return;
        }

        FeelDpi::Known(dpi) => (dpi, false),
        FeelDpi::Set(dpi) => (dpi, true),
    };

    let previous = feel.previous_dpi.filter(|&prev| prev != current_dpi);
    let current_text = match (previous, is_set) {
        (Some(prev), false) => words::pointing_dpi_feel_compared(
            said::dpi_number(current_dpi),
            said::ratio_text(current_dpi, prev),
        ),

        (Some(prev), true) => words::pointing_dpi_feel_compared_set(
            said::dpi_number(current_dpi),
            said::ratio_text(current_dpi, prev),
        ),

        (None, false) => said::dpi_label(current_dpi),
        (None, true) => said::dpi_label_set(current_dpi),
    };
    let previous_text =
        previous.map(|prev| words::pointing_dpi_feel_previous(said::dpi_number(prev)));

    let current_label_wide = on.measure.width_of(&current_text).ceil() + on.of(LABEL_GAP);
    let previous_label_wide = previous_text.as_deref().map_or(0.0, |text| {
        on.measure.width_of(text).ceil() + on.of(LABEL_GAP)
    });

    let label_room = current_label_wide.max(previous_label_wide);
    let start_x = rect.x + margin;
    let max_bar = (rect.width - margin * 2.0 - label_room).max(on.of(MIN_BAR));

    let max_dpi = f32::from(
        previous
            .map_or(current_dpi, |prev| current_dpi.max(prev))
            .max(1),
    );
    let current_bar = (max_bar * (f32::from(current_dpi) / max_dpi)).max(on.of(MIN_BAR));

    let active_y = if previous.is_some() {
        usable_top + usable_height * 0.30
    } else {
        usable_top + usable_height * 0.50
    };

    draw_active_track(
        (start_x, active_y),
        current_bar,
        rect.right() - margin,
        &current_text,
        on,
    );

    if let (Some(prev), Some(prev_text)) = (previous, previous_text) {
        let prev_bar = (max_bar * (f32::from(prev) / max_dpi)).max(on.of(MIN_BAR));
        let prev_y = usable_top + usable_height * 0.78;

        draw_previous_track(
            (start_x, prev_y),
            prev_bar,
            rect.right() - margin,
            &prev_text,
            on,
        );
    }

    if let Some((across, down)) = feel.pointer {
        draw_pointer((across, down), rect, on);
    }

    on.clip_to(saved_clip);
}

fn draw_reference_ticks(rect: Rect, on: &mut Sketch<'_>) {
    const DIVISIONS: usize = 6;

    let wear = *on.wear;
    let margin = on.of(MARGIN_X);
    let inner_wide = (rect.width - margin * 2.0).max(0.0);
    let top = rect.y + on.of(14.0);
    let height = (rect.height - on.of(24.0)).max(0.0);
    let thin = on.thin();

    for index in 0..=DIVISIONS {
        let share = index as f32 / DIVISIONS as f32;
        let x = (rect.x + margin + inner_wide * share).round();

        on.faded(Rect::new(x, top, thin, height), wear.line, 0.5, 0.0);
    }
}

fn draw_active_track(
    (start_x, center_y): (f32, f32),
    length: f32,
    right_edge: f32,
    label: &str,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let thick = on.of(BAR_THICKNESS);
    let dot = on.of(DOT_SIDE);
    let bar = Rect::new(start_x, (center_y - thick / 2.0).round(), length, thick);

    on.fill(bar, wear.accent, thick / 2.0);
    on.dot(
        Rect::new(start_x - dot / 2.0, center_y - dot / 2.0, dot, dot),
        dot,
        wear.accent,
    );

    let tip_x = start_x + length;

    on.dot(
        Rect::new(tip_x - dot / 2.0, center_y - dot / 2.0, dot, dot),
        dot,
        wear.accent,
    );

    let label_x = tip_x + on.of(LABEL_GAP);
    let label_wide = (right_edge - label_x).max(0.0);
    let label_tall = on.measure.small.height.max(on.of(16.0));

    let label_rect = Rect::new(label_x, center_y - label_tall / 2.0, label_wide, label_tall);
    let ink = Ink::of(wear.accent_ink, wear.ground)
        .sized(Size::Small)
        .bold();

    on.left(label_rect, label, ink);
}

fn draw_previous_track(
    (start_x, center_y): (f32, f32),
    length: f32,
    right_edge: f32,
    label: &str,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let thick = on.of(REF_THICKNESS);
    let dash = on.of(DASH_LEN);
    let step = dash + on.of(DASH_GAP);
    let y = (center_y - thick / 2.0).round();
    let end_x = start_x + length;
    let mut x = start_x;

    while x < end_x {
        let width = dash.min(end_x - x);

        on.fill(Rect::new(x, y, width, thick), wear.faint, thick / 2.0);
        x += step;
    }

    let dot = on.of(REF_DOT_SIDE);

    on.dot(
        Rect::new(end_x - dot / 2.0, center_y - dot / 2.0, dot, dot),
        dot,
        wear.faint,
    );

    let label_x = end_x + on.of(LABEL_GAP);
    let label_wide = (right_edge - label_x).max(0.0);
    let label_tall = on.measure.small.height.max(on.of(16.0));

    let label_rect = Rect::new(label_x, center_y - label_tall / 2.0, label_wide, label_tall);
    let ink = Ink::of(wear.faint, wear.ground).sized(Size::Small);

    on.left(label_rect, label, ink);
}

fn draw_pointer((across, down): (f32, f32), rect: Rect, on: &mut Sketch<'_>) {
    let wear = *on.wear;
    let x = rect.x + rect.width * across.clamp(0.0, 1.0);
    let y = rect.y + rect.height * down.clamp(0.0, 1.0);
    let ring = on.of(LIVE_RING);
    let dot = on.of(LIVE_DOT);

    on.faded(
        Rect::new(x - ring / 2.0, y - ring / 2.0, ring, ring),
        wear.accent,
        0.24,
        ring / 2.0,
    );
    on.dot(
        Rect::new(x - dot / 2.0, y - dot / 2.0, dot, dot),
        dot,
        wear.accent_ink,
    );
}
