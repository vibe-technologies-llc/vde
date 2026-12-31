use std::{f32::consts::TAU, ffi::OsString};

use vde_core::Rgb;
use vde_toolkit::{
    theme::{Oklch, Wear, contrast, mixed},
    widgets::{Ink, Rect, Sketch, Tint},
};
use vde_words::sized;

use crate::{count::Node, words};

const REF_DIAMETER: f32 = 396.0;
const CENTER_RADIUS: f32 = 58.0;
const RING1_INNER: f32 = 64.0;
const RING1_OUTER: f32 = 126.0;
const SELECT_INNER: f32 = 60.5;
const SELECT_OUTER: f32 = 63.5;
const RING2_INNER: f32 = 130.0;
const RING2_OUTER: f32 = 174.0;
const GAP_PX: f32 = 2.6;
const MIN_SWEEP_RAD: f32 = 0.024;
const RING1_LABEL_MIN_RAD: f32 = 0.56;
const RING2_LABEL_MIN_RAD: f32 = 0.54;
const TAIL_FOLD_SHARE: f64 = 0.012;
const MAX_DISPLAY_ROWS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneSlot {
    Accent,
    Slate,
    Sage,
    Sand,
    Rose,
    Stone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayRow {
    pub name: Option<OsString>,
    pub shown: String,
    pub bytes: u64,
    pub share: u64,
    pub is_folder: bool,
    pub is_scanning: bool,
    pub folded_count: u64,
    pub tone: ToneSlot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RingWedge {
    pub row: usize,
    pub child: Option<usize>,
    pub name: String,
    pub bytes: u64,
    pub start: f32,
    pub sweep: f32,
    pub inner: f32,
    pub outer: f32,
    pub tone: ToneSlot,
    pub is_folder: bool,
    pub is_scanning: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RingGeometry {
    pub center: (f32, f32),
    pub scale: f32,
    pub center_radius: f32,
    pub ring1: (f32, f32),
    pub ring2: (f32, f32),
    pub select_arc: (f32, f32),
    pub wedges1: Vec<RingWedge>,
    pub wedges2: Vec<RingWedge>,
    pub uncounted: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Center,
    Ring1(usize),
    Ring2 { row: usize, child: usize },
    Uncounted,
}

pub struct DrawContext<'a> {
    pub folder_name: &'a str,
    pub total_bytes: u64,
    pub subtitle: &'a str,
    pub can_go_up: bool,
    pub selected: Option<usize>,
    pub hovered: Option<Hit>,
}

impl ToneSlot {
    const ORDER: [Self; 6] = [
        Self::Accent,
        Self::Slate,
        Self::Sage,
        Self::Sand,
        Self::Rose,
        Self::Stone,
    ];

    pub const fn for_rank(rank: usize) -> Self {
        if rank < Self::ORDER.len() {
            Self::ORDER[rank]
        } else {
            Self::Stone
        }
    }

    pub fn ring1_colour(self, wear: &Wear) -> Rgb {
        let is_dark = contrast(Rgb::new(255, 255, 255), wear.ground)
            > contrast(Rgb::new(0, 0, 0), wear.ground);

        match self {
            Self::Accent => {
                let base = Oklch::from(wear.accent);

                Oklch {
                    light: if is_dark { 0.65 } else { 0.56 },
                    chroma: base.chroma.clamp(0.08, 0.13),
                    hue: base.hue,
                }
                .into()
            }

            Self::Slate => Oklch {
                light: if is_dark { 0.40 } else { 0.69 },
                chroma: if is_dark { 0.040 } else { 0.045 },
                hue: 255.0,
            }
            .into(),

            Self::Sage => Oklch {
                light: if is_dark { 0.42 } else { 0.69 },
                chroma: if is_dark { 0.042 } else { 0.045 },
                hue: 160.0,
            }
            .into(),

            Self::Sand => Oklch {
                light: if is_dark { 0.42 } else { 0.72 },
                chroma: if is_dark { 0.042 } else { 0.050 },
                hue: 74.0,
            }
            .into(),

            Self::Rose => Oklch {
                light: if is_dark { 0.40 } else { 0.69 },
                chroma: if is_dark { 0.042 } else { 0.045 },
                hue: 354.0,
            }
            .into(),

            Self::Stone => mixed(wear.ground, wear.text, if is_dark { 0.21 } else { 0.22 }),
        }
    }

    pub fn ring2_colour(self, wear: &Wear) -> Rgb {
        let primary = self.ring1_colour(wear);
        let is_dark = contrast(Rgb::new(255, 255, 255), wear.ground)
            > contrast(Rgb::new(0, 0, 0), wear.ground);

        mixed(primary, wear.ground, if is_dark { 0.30 } else { 0.34 })
    }
}

impl RingGeometry {
    pub fn build(
        rect: Rect,
        node: &Node,
        rows: &[DisplayRow],
        is_counting: bool,
        max_diameter: f32,
    ) -> Self {
        let diameter = rect.width.min(rect.height).min(max_diameter).max(160.0);
        let scale = diameter / REF_DIAMETER;
        let center = (
            (rect.x + rect.width * 0.5).round(),
            (rect.y + rect.height * 0.5).round(),
        );
        let center_radius = CENTER_RADIUS * scale;
        let ring1 = (RING1_INNER * scale, RING1_OUTER * scale);
        let ring2 = (RING2_INNER * scale, RING2_OUTER * scale);
        let select_arc = (SELECT_INNER * scale, SELECT_OUTER * scale);

        let total: u64 = rows.iter().map(|row| row.bytes).sum();

        if total == 0 {
            let uncounted = is_counting.then_some((0.0, TAU));

            return Self {
                center,
                scale,
                center_radius,
                ring1,
                ring2,
                select_arc,
                wedges1: Vec::new(),
                wedges2: Vec::new(),
                uncounted,
            };
        }

        let used_fraction = if is_counting {
            scanning_fraction(node)
        } else {
            1.0
        };
        let available_angle = TAU * used_fraction;
        let gap1 = GAP_PX * scale / ((ring1.0 + ring1.1) * 0.5);
        let gap2 = GAP_PX * scale / ((ring2.0 + ring2.1) * 0.5);

        let mut wedges1 = Vec::new();
        let mut wedges2 = Vec::new();
        let mut cursor = 0.0_f32;

        for (index, row) in rows.iter().enumerate() {
            let raw_sweep = (row.bytes as f64 / total as f64) as f32 * available_angle;

            if raw_sweep < MIN_SWEEP_RAD {
                cursor += raw_sweep;
                continue;
            }

            let half_gap = (gap1 * 0.5).min(raw_sweep * 0.25);
            let start = cursor + half_gap;
            let sweep = (raw_sweep - half_gap * 2.0).max(0.0);

            wedges1.push(RingWedge {
                row: index,
                child: None,
                name: row.shown.clone(),
                bytes: row.bytes,
                start,
                sweep,
                inner: ring1.0,
                outer: ring1.1,
                tone: row.tone,
                is_folder: row.is_folder,
                is_scanning: row.is_scanning,
            });

            if let Some(child_name) = &row.name
                && let Some(child_node) = node
                    .children
                    .iter()
                    .find(|child| child.is_folder && &child.name == child_name)
                && child_node.bytes > 0
            {
                let children_sum: u64 = child_node.children.iter().map(|grand| grand.bytes).sum();
                let parent_total = child_node.bytes.max(children_sum);
                let mut sub_cursor = cursor;

                for (sub_index, grand) in child_node.children.iter().enumerate() {
                    let grand_raw = (grand.bytes as f64 / parent_total as f64) as f32 * raw_sweep;

                    if grand_raw < MIN_SWEEP_RAD {
                        sub_cursor += grand_raw;
                        continue;
                    }

                    let sub_half_gap = (gap2 * 0.5).min(grand_raw * 0.25);
                    let sub_start = sub_cursor + sub_half_gap;
                    let sub_sweep = (grand_raw - sub_half_gap * 2.0).max(0.0);

                    wedges2.push(RingWedge {
                        row: index,
                        child: Some(sub_index),
                        name: grand.shown.clone(),
                        bytes: grand.bytes,
                        start: sub_start,
                        sweep: sub_sweep,
                        inner: ring2.0,
                        outer: ring2.1,
                        tone: row.tone,
                        is_folder: grand.is_folder,
                        is_scanning: grand.is_scanning,
                    });
                    sub_cursor += grand_raw;
                }
            }

            cursor += raw_sweep;
        }

        let uncounted = (is_counting && available_angle < TAU - 0.05)
            .then_some((available_angle + gap1 * 0.5, TAU - available_angle - gap1));

        Self {
            center,
            scale,
            center_radius,
            ring1,
            ring2,
            select_arc,
            wedges1,
            wedges2,
            uncounted,
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<Hit> {
        let dx = x - self.center.0;
        let dy = y - self.center.1;

        let radius = dx.hypot(dy);

        if radius <= self.center_radius {
            return Some(Hit::Center);
        }

        let angle = dx.atan2(-dy).rem_euclid(TAU);

        if radius >= self.ring1.0 && radius <= self.ring1.1 {
            for wedge in &self.wedges1 {
                if angle_in(angle, wedge.start, wedge.sweep) {
                    return Some(Hit::Ring1(wedge.row));
                }
            }

            if let Some((start, sweep)) = self.uncounted
                && angle_in(angle, start, sweep)
            {
                return Some(Hit::Uncounted);
            }

            return None;
        }

        if radius >= self.ring2.0 && radius <= self.ring2.1 {
            for wedge in &self.wedges2 {
                if let Some(child) = wedge.child
                    && angle_in(angle, wedge.start, wedge.sweep)
                {
                    return Some(Hit::Ring2 {
                        row: wedge.row,
                        child,
                    });
                }
            }
        }

        None
    }

    pub fn draw(&self, context: &DrawContext<'_>, on: &mut Sketch<'_>) {
        let wear = *on.wear;

        for wedge in &self.wedges1 {
            let is_selected = context.selected == Some(wedge.row);
            let is_hovered = context.hovered == Some(Hit::Ring1(wedge.row));
            let mut fill = wedge.tone.ring1_colour(&wear);

            if is_hovered {
                fill = mixed(fill, wear.text, 0.14);
            } else if is_selected && wedge.tone != ToneSlot::Accent {
                fill = mixed(fill, wear.accent, 0.18);
            }

            on.wedge(
                self.center,
                (wedge.inner, wedge.outer),
                (wedge.start, wedge.sweep),
                fill,
            );

            if is_selected {
                on.wedge(
                    self.center,
                    self.select_arc,
                    (wedge.start, wedge.sweep),
                    wear.accent,
                );
            }

            if wedge.sweep >= RING1_LABEL_MIN_RAD {
                draw_ring1_label(self.center, wedge, fill, &wear, on);
            }
        }

        for wedge in &self.wedges2 {
            let is_hovered = matches!(
                context.hovered,
                Some(Hit::Ring2 { row, child }) if row == wedge.row && Some(child) == wedge.child
            );
            let mut fill = wedge.tone.ring2_colour(&wear);

            if is_hovered {
                fill = mixed(fill, wear.text, 0.16);
            }

            on.wedge(
                self.center,
                (wedge.inner, wedge.outer),
                (wedge.start, wedge.sweep),
                fill,
            );

            if wedge.sweep >= RING2_LABEL_MIN_RAD {
                draw_ring2_label(self.center, wedge, fill, &wear, on);
            }
        }

        if let Some((start, sweep)) = self.uncounted
            && sweep > 0.01
        {
            let uncounted_fill = mixed(wear.ground, wear.raised, 0.65);

            on.wedge(self.center, self.ring1, (start, sweep), uncounted_fill);
            on.wedge_styled(
                self.center,
                self.ring1,
                (start, sweep),
                (on.thin(), on.of(4.0)),
                Tint::solid(wear.line),
            );

            if sweep >= RING1_LABEL_MIN_RAD {
                let line_h = on.measure.small.height;
                let box_w = inscribed_width(self.ring1, (start, sweep), line_h, 5.0);

                if box_w >= on.of(36.0) {
                    let mid_angle = start + sweep * 0.5;
                    let mid_r = (self.ring1.0 + self.ring1.1) * 0.5;

                    let label_x = self.center.0 + mid_r * mid_angle.sin();
                    let label_y = self.center.1 - mid_r * mid_angle.cos();

                    let rect =
                        Rect::new(label_x - box_w * 0.5, label_y - line_h * 0.5, box_w, line_h);

                    on.middle(
                        rect,
                        words::counting(),
                        Ink::of(wear.faint, uncounted_fill).small(),
                    );
                }
            }
        }

        let center_hovered = context.can_go_up && context.hovered == Some(Hit::Center);
        let center_fill = if center_hovered {
            wear.lifted
        } else {
            wear.raised
        };

        on.wedge(
            self.center,
            (0.0, self.center_radius),
            (0.0, TAU),
            center_fill,
        );
        draw_center_text(
            self.center,
            self.center_radius,
            context,
            center_fill,
            &wear,
            on,
        );
    }
}

pub fn display_rows(node: &Node) -> Vec<DisplayRow> {
    let total = node.bytes;
    let mut rows = Vec::new();
    let mut tail = node.folded;

    for (index, child) in node.children.iter().enumerate() {
        let share_frac = if total > 0 {
            child.bytes as f64 / total as f64
        } else {
            0.0
        };
        let remaining = node.children.len().saturating_sub(index);

        let should_fold = !child.is_scanning
            && (rows.len() >= MAX_DISPLAY_ROWS
                || (rows.len() >= 5
                    && share_frac < TAIL_FOLD_SHARE
                    && (remaining > 1 || !tail.is_empty())));

        if should_fold {
            tail.add(
                1,
                child.bytes,
                child.items.saturating_add(u64::from(child.is_folder)),
            );
            continue;
        }

        let share = share_percent(child.bytes, total);

        rows.push(DisplayRow {
            name: Some(child.name.clone()),
            shown: child.shown.clone(),
            bytes: child.bytes,
            share,
            is_folder: child.is_folder,
            is_scanning: child.is_scanning,
            folded_count: 0,
            tone: ToneSlot::for_rank(rows.len()),
        });
    }

    if !tail.is_empty() {
        rows.push(DisplayRow {
            name: None,
            shown: words::smaller_items(tail.count),
            bytes: tail.bytes,
            share: share_percent(tail.bytes, total),
            is_folder: false,
            is_scanning: false,
            folded_count: tail.count,
            tone: ToneSlot::Stone,
        });
    }

    rows
}

pub fn share_percent(part: u64, whole: u64) -> u64 {
    if whole == 0 {
        return 0;
    }

    ((part as f64 / whole as f64) * 100.0).round() as u64
}

fn scanning_fraction(node: &Node) -> f32 {
    if node.children.is_empty() {
        return 0.0;
    }

    let total = node.children.len();
    let done = node
        .children
        .iter()
        .filter(|child| !child.is_scanning)
        .count();

    (0.35 + 0.48 * (done as f32 / total as f32)).clamp(0.35, 0.83)
}

fn angle_in(angle: f32, start: f32, sweep: f32) -> bool {
    let delta = (angle - start).rem_euclid(TAU);

    delta <= sweep
}

fn label_ink(fill: Rgb, wear: &Wear) -> Rgb {
    if contrast(wear.text, fill) >= contrast(wear.ground, fill) {
        wear.text
    } else {
        wear.ground
    }
}

fn box_fits_in_wedge(
    (inner, outer): (f32, f32),
    (start, sweep): (f32, f32),
    mid_r: f32,
    mid_angle: f32,
    width: f32,
    height: f32,
    pad: f32,
) -> bool {
    let min_r = inner + pad;
    let max_r = outer - pad;

    if max_r <= min_r {
        return false;
    }

    let ang_pad = pad / mid_r.max(1.0);

    if sweep <= ang_pad * 2.0 {
        return false;
    }

    let cx = mid_r * mid_angle.sin();
    let cy = -mid_r * mid_angle.cos();
    let hw = width * 0.5;
    let hh = height * 0.5;

    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let px = cx + sx * hw;
        let py = cy + sy * hh;

        let r = px.hypot(py);

        if r < min_r || r > max_r {
            return false;
        }

        let angle = px.atan2(-py).rem_euclid(TAU);
        let delta = (angle - start).rem_euclid(TAU);

        if delta < ang_pad || delta > sweep - ang_pad {
            return false;
        }
    }

    true
}

fn inscribed_width(radii: (f32, f32), angles: (f32, f32), text_height: f32, pad: f32) -> f32 {
    let mid_r = (radii.0 + radii.1) * 0.5;
    let mid_angle = angles.0 + angles.1 * 0.5;

    if !box_fits_in_wedge(radii, angles, mid_r, mid_angle, 1.0, text_height, pad) {
        return 0.0;
    }

    let mut low = 0.0_f32;
    let mut high = (radii.1 * 2.0).max(1.0);

    for _ in 0..10 {
        let mid = (low + high) * 0.5;

        if box_fits_in_wedge(radii, angles, mid_r, mid_angle, mid, text_height, pad) {
            low = mid;
        } else {
            high = mid;
        }
    }

    low
}

fn draw_ring1_label(
    center: (f32, f32),
    wedge: &RingWedge,
    fill: Rgb,
    wear: &Wear,
    on: &mut Sketch<'_>,
) {
    let line_h = on.measure.small.height;
    let pad = on.of(2.5);
    let mid_angle = wedge.start + wedge.sweep * 0.5;
    let mid_r = wedge.inner + (wedge.outer - wedge.inner) * 0.52;

    let cx = center.0 + mid_r * mid_angle.sin();
    let cy = center.1 - mid_r * mid_angle.cos();
    let ink_colour = label_ink(fill, wear);
    let secondary = mixed(ink_colour, fill, 0.22);
    let min_w = on
        .measure
        .width_as(vde_toolkit::widgets::Size::Small, true, "WWWW");

    let two_line_w = inscribed_width(
        (wedge.inner, wedge.outer),
        (wedge.start, wedge.sweep),
        line_h * 1.65,
        pad,
    );

    if two_line_w >= min_w {
        on.middle(
            Rect::new(cx - two_line_w * 0.5, cy - line_h, two_line_w, line_h),
            &wedge.name,
            Ink::of(ink_colour, fill).small().bold(),
        );
        on.middle(
            Rect::new(cx - two_line_w * 0.5, cy, two_line_w, line_h),
            &sized(wedge.bytes),
            Ink::of(secondary, fill).small(),
        );
        return;
    }

    let one_line_w = inscribed_width(
        (wedge.inner, wedge.outer),
        (wedge.start, wedge.sweep),
        line_h * 0.85,
        pad,
    );

    if one_line_w >= min_w {
        on.middle(
            Rect::new(cx - one_line_w * 0.5, cy - line_h * 0.5, one_line_w, line_h),
            &wedge.name,
            Ink::of(ink_colour, fill).small().bold(),
        );
    }
}

fn draw_ring2_label(
    center: (f32, f32),
    wedge: &RingWedge,
    fill: Rgb,
    wear: &Wear,
    on: &mut Sketch<'_>,
) {
    let line_h = on.measure.small.height;
    let pad = on.of(3.0);

    let box_w = inscribed_width(
        (wedge.inner, wedge.outer),
        (wedge.start, wedge.sweep),
        line_h * 0.85,
        pad,
    );
    let name_w = on
        .measure
        .width_as(vde_toolkit::widgets::Size::Small, false, &wedge.name);
    let min_w = on
        .measure
        .width_as(vde_toolkit::widgets::Size::Small, false, "WWWW");

    if box_w < min_w || box_w < name_w.min(min_w * 1.4) {
        return;
    }

    let mid_angle = wedge.start + wedge.sweep * 0.5;
    let mid_r = (wedge.inner + wedge.outer) * 0.5;

    let cx = center.0 + mid_r * mid_angle.sin();
    let cy = center.1 - mid_r * mid_angle.cos();
    let ink_colour = label_ink(fill, wear);

    on.middle(
        Rect::new(cx - box_w * 0.5, cy - line_h * 0.5, box_w, line_h),
        &wedge.name,
        Ink::of(ink_colour, fill).small(),
    );
}

fn draw_center_text(
    center: (f32, f32),
    radius: f32,
    context: &DrawContext<'_>,
    fill: Rgb,
    wear: &Wear,
    on: &mut Sketch<'_>,
) {
    let plain_h = on.measure.plain.height;
    let small_h = on.measure.small.height;

    let use_small = plain_h * 2.0 + small_h > radius * 1.48;
    let primary_h = if use_small { small_h } else { plain_h };
    let total_h = primary_h * 2.0 + small_h;
    let top = center.1 - total_h * 0.5;
    let width_at = |offset_y: f32| {
        let dy = offset_y.abs();

        if dy >= radius - 5.0 {
            0.0
        } else {
            ((radius - 6.0).powi(2) - dy * dy).sqrt() * 2.0
        }
    };

    let name_y = top + primary_h * 0.5 - center.1;
    let size_y = top + primary_h * 1.5 - center.1;
    let sub_y = top + primary_h * 2.0 + small_h * 0.5 - center.1;

    let name_w = width_at(name_y);
    let size_w = width_at(size_y);
    let sub_w = width_at(sub_y);

    let primary_ink = if use_small {
        Ink::of(wear.text, fill).small().bold()
    } else {
        Ink::of(wear.text, fill).bold()
    };

    if name_w > 12.0 {
        on.middle(
            Rect::new(center.0 - name_w * 0.5, top, name_w, primary_h),
            context.folder_name,
            primary_ink,
        );
    }

    if size_w > 12.0 {
        on.middle(
            Rect::new(center.0 - size_w * 0.5, top + primary_h, size_w, primary_h),
            &sized(context.total_bytes),
            primary_ink,
        );
    }

    if sub_w > 12.0 && !context.subtitle.is_empty() {
        on.middle(
            Rect::new(
                center.0 - sub_w * 0.5,
                top + primary_h * 2.0,
                sub_w,
                small_h,
            ),
            context.subtitle,
            Ink::of(wear.faint, fill).small(),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use vde_toolkit::{
        theme::{Appearance, Theme, Wear, contrast},
        widgets::Rect,
    };

    use super::{Hit, RingGeometry, ToneSlot, display_rows};
    use crate::count::{Folded, Node};

    fn sample_tree() -> Node {
        Node {
            name: OsString::from("Home"),
            shown: "Home".to_owned(),
            bytes: 1000,
            items: 100,
            is_folder: true,
            is_scanning: false,
            folded: Folded::default(),
            children: vec![
                Node {
                    name: OsString::from("Videos"),
                    shown: "Videos".to_owned(),
                    bytes: 500,
                    items: 50,
                    is_folder: true,
                    is_scanning: false,
                    folded: Folded::default(),
                    children: vec![
                        Node {
                            name: OsString::from("Film"),
                            shown: "Film".to_owned(),
                            bytes: 300,
                            items: 10,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                        Node {
                            name: OsString::from("Clips"),
                            shown: "Clips".to_owned(),
                            bytes: 200,
                            items: 40,
                            is_folder: true,
                            is_scanning: false,
                            folded: Folded::default(),
                            children: Vec::new(),
                        },
                    ],
                },
                Node {
                    name: OsString::from("Projects"),
                    shown: "Projects".to_owned(),
                    bytes: 300,
                    items: 30,
                    is_folder: true,
                    is_scanning: false,
                    folded: Folded::default(),
                    children: Vec::new(),
                },
                Node {
                    name: OsString::from("Games"),
                    shown: "Games".to_owned(),
                    bytes: 200,
                    items: 20,
                    is_folder: true,
                    is_scanning: false,
                    folded: Folded::default(),
                    children: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn hit_testing_identifies_center_ring_one_ring_two_and_outside_by_angle_and_radius() {
        let tree = sample_tree();
        let rows = display_rows(&tree);
        let rect = Rect::new(0.0, 0.0, 400.0, 400.0);

        let geometry = RingGeometry::build(rect, &tree, &rows, false, 396.0);
        let (cx, cy) = geometry.center;

        assert_eq!(geometry.hit_test(cx, cy), Some(Hit::Center));
        assert_eq!(geometry.hit_test(cx + 30.0, cy), Some(Hit::Center));

        assert_eq!(geometry.hit_test(cx + 95.0, cy), Some(Hit::Ring1(0)));

        assert_eq!(
            geometry.hit_test(cx + 150.0, cy - 30.0),
            Some(Hit::Ring2 { row: 0, child: 0 })
        );
        assert_eq!(
            geometry.hit_test(cx + 100.0, cy + 115.0),
            Some(Hit::Ring2 { row: 0, child: 1 })
        );

        assert_eq!(geometry.hit_test(cx - 75.0, cy + 60.0), Some(Hit::Ring1(1)));
        assert_eq!(geometry.hit_test(cx - 70.0, cy - 70.0), Some(Hit::Ring1(2)));

        assert_eq!(geometry.hit_test(cx + 195.0, cy), None);
        assert_eq!(geometry.hit_test(cx + 61.0, cy), None);
    }

    #[test]
    fn hit_testing_distinguishes_the_uncounted_arc_while_scanning() {
        let mut tree = sample_tree();

        tree.is_scanning = true;
        tree.children[2].is_scanning = true;

        let rows = display_rows(&tree);
        let geometry =
            RingGeometry::build(Rect::new(0.0, 0.0, 400.0, 400.0), &tree, &rows, true, 396.0);
        let (cx, cy) = geometry.center;

        assert!(geometry.uncounted.is_some());
        assert_eq!(
            geometry.hit_test(cx - 60.0, cy - 75.0),
            Some(Hit::Uncounted)
        );
    }

    #[test]
    fn small_tail_items_are_folded_into_one_quiet_row() {
        let mut children = Vec::new();

        for i in 0..6 {
            children.push(Node {
                name: OsString::from(format!("Big-{i}")),
                shown: format!("Big-{i}"),
                bytes: 1600,
                items: 10,
                is_folder: true,
                is_scanning: false,
                children: Vec::new(),
                folded: Folded::default(),
            });
        }

        for i in 0..8 {
            children.push(Node {
                name: OsString::from(format!("Tiny-{i}")),
                shown: format!("Tiny-{i}"),
                bytes: 20,
                items: 1,
                is_folder: false,
                is_scanning: false,
                children: Vec::new(),
                folded: Folded::default(),
            });
        }

        let node = Node {
            name: OsString::from("Root"),
            shown: "Root".to_owned(),
            bytes: 6 * 1600 + 8 * 20,
            items: 68,
            is_folder: true,
            is_scanning: false,
            children,
            folded: Folded::default(),
        };
        let rows = display_rows(&node);

        assert_eq!(rows.len(), 7);
        assert_eq!(rows.last().unwrap().folded_count, 8);
        assert_eq!(rows.last().unwrap().bytes, 160);
    }

    #[test]
    fn ring_colours_are_legible_in_dark_and_light_themes() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = Wear::of(Theme::of(appearance));

            for tone in ToneSlot::ORDER {
                let fill = tone.ring1_colour(&wear);
                let ink = super::label_ink(fill, &wear);

                assert!(
                    contrast(ink, fill) >= 3.0,
                    "{appearance:?} {tone:?}: contrast {}",
                    contrast(ink, fill)
                );
            }
        }
    }
}
