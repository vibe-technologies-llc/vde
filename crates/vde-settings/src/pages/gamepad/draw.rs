use std::{cell::RefCell, f32::consts::PI, rc::Rc};

use vde_config::GamepadButton;
use vde_core::{Picture, Pixels, Rgb, Size};
use vde_pads::{FaceGlyph, FaceLabels, Kind, PadState, StickPoint};
use vde_theme::{Wear, mixed};
use vde_toolkit::widgets::{Ink, Rect, Size as TextSize, Sketch};

use super::said::{bumper_labels, face_glyph_short, trigger_labels};

#[derive(Clone, Debug, PartialEq)]
pub struct PadLook {
    pub kind: Kind,
    pub face_labels: FaceLabels,
    pub buttons: Vec<GamepadButton>,
    pub marked: Option<GamepadButton>,
    pub left_stick: StickPoint,
    pub left_stick_raw: StickPoint,
    pub right_stick: StickPoint,
    pub right_stick_raw: StickPoint,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub compact: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct PadCacheKey {
    look: PadLook,
    width: i32,
    height: i32,
    ground: Rgb,
    raised: Rgb,
    lifted: Rgb,
    line: Rgb,
    text: Rgb,
    faint: Rgb,
    accent: Rgb,
    on_accent: Rgb,
}

#[derive(Clone, Default)]
pub struct KeptPad(Rc<RefCell<Option<(PadCacheKey, Picture)>>>);

#[derive(Clone, Debug, PartialEq)]
pub struct StickPlotLook {
    pub raw: StickPoint,
    pub calibrated: StickPoint,
    pub inner_dead_zone: f32,
    pub outer_dead_zone: f32,
    pub trail: Vec<StickPoint>,
}

#[derive(Clone, Debug, PartialEq)]
struct StickCacheKey {
    look: StickPlotLook,
    width: i32,
    height: i32,
    ground: Rgb,
    raised: Rgb,
    line: Rgb,
    faint: Rgb,
    accent: Rgb,
    accent_ink: Rgb,
}

#[derive(Clone, Default)]
pub struct KeptStick(Rc<RefCell<Option<(StickCacheKey, Picture)>>>);

impl PadLook {
    pub fn from_state(
        kind: Kind,
        face_labels: FaceLabels,
        state: &PadState,
        marked: Option<GamepadButton>,
        compact: bool,
    ) -> Self {
        Self {
            kind,
            face_labels,
            buttons: state.buttons.iter().copied().collect(),
            marked,
            left_stick: state.left_stick.calibrated,
            left_stick_raw: state.left_stick.raw,
            right_stick: state.right_stick.calibrated,
            right_stick_raw: state.right_stick.raw,
            left_trigger: state.left_trigger.calibrated,
            right_trigger: state.right_trigger.calibrated,
            compact,
        }
    }

    fn is_lit(&self, button: GamepadButton) -> bool {
        self.buttons.contains(&button) || self.marked == Some(button)
    }
}

pub fn draw_pad(look: &PadLook, rect: Rect, kept: &KeptPad, on: &mut Sketch<'_>) {
    let island = on.island_within(rect);
    let (width, height) = (rect.width.round() as i32, rect.height.round() as i32);

    if width > 4 && height > 4 {
        let key = PadCacheKey {
            look: look.clone(),
            width,
            height,
            ground: on.wear.ground,
            raised: on.wear.raised,
            lifted: on.wear.lifted,
            line: on.wear.line,
            text: on.wear.text,
            faint: on.wear.faint,
            accent: on.wear.accent,
            on_accent: on.wear.on_accent,
        };
        let picture = kept.picture(key, *on.wear);

        on.picture(rect, &picture);
        draw_pad_labels(look, rect, on);
    }

    on.island_to(island);
}

impl KeptPad {
    fn picture(&self, key: PadCacheKey, wear: Wear) -> Picture {
        let mut slot = self.0.borrow_mut();

        if let Some((cached, picture)) = &*slot
            && *cached == key
        {
            return picture.clone();
        }

        let pixels = rasterize_pad(&key.look, key.width, key.height, wear);
        let picture = Picture::from(pixels);

        *slot = Some((key, picture.clone()));
        picture
    }
}

struct PadLayout {
    cx: f32,
    cy: f32,
    unit: f32,
    left_stick: (f32, f32),
    right_stick: (f32, f32),
    dpad: (f32, f32),
    face: (f32, f32),
    left_bumper: (f32, f32),
    right_bumper: (f32, f32),
    left_trigger_bar: Rect,
    right_trigger_bar: Rect,
    guide: (f32, f32),
    back: (f32, f32),
    start: (f32, f32),
    share: Option<(f32, f32)>,
    touchpad: Option<Rect>,
}

impl PadLayout {
    fn of(kind: Kind, rect: Rect, compact: bool) -> Self {
        let top_space = if compact { 0.14 } else { 0.18 };
        let body_h = rect.height * (1.0 - top_space);
        let unit = (rect.width / 3.45).min(body_h / 2.05);
        let cx = rect.x + rect.width * 0.5;

        let cy = rect.y + rect.height * top_space + body_h * 0.48;

        let (left_stick, dpad, right_stick) = match kind {
            Kind::PlayStation => (
                (cx - unit * 0.42, cy + unit * 0.24),
                (cx - unit * 0.86, cy - unit * 0.16),
                (cx + unit * 0.42, cy + unit * 0.24),
            ),
            Kind::Xbox | Kind::Nintendo | Kind::Other => (
                (cx - unit * 0.82, cy - unit * 0.16),
                (cx - unit * 0.44, cy + unit * 0.26),
                (cx + unit * 0.44, cy + unit * 0.24),
            ),
        };
        let face = (cx + unit * 0.84, cy - unit * 0.16);
        let left_bumper = (cx - unit * 0.82, cy - unit * 0.78);
        let right_bumper = (cx + unit * 0.82, cy - unit * 0.78);

        let bar_w = unit * 0.58;
        let bar_h = (unit * 0.10).max(5.0);
        let bar_y = cy - unit * 1.12 - bar_h * 0.5;
        let center_half_gap = if compact { unit * 0.24 } else { unit * 0.56 };

        let left_trigger_bar = Rect::new(cx - center_half_gap - bar_w, bar_y, bar_w, bar_h);
        let right_trigger_bar = Rect::new(cx + center_half_gap, bar_y, bar_w, bar_h);

        let (guide, back, start, share, touchpad) = match kind {
            Kind::PlayStation => (
                (cx, cy + unit * 0.24),
                (cx - unit * 0.52, cy - unit * 0.42),
                (cx + unit * 0.52, cy - unit * 0.42),
                None,
                Some(Rect::new(
                    cx - unit * 0.36,
                    cy - unit * 0.52,
                    unit * 0.72,
                    unit * 0.42,
                )),
            ),
            Kind::Xbox => (
                (cx, cy - unit * 0.42),
                (cx - unit * 0.22, cy - unit * 0.16),
                (cx + unit * 0.22, cy - unit * 0.16),
                Some((cx, cy - unit * 0.04)),
                None,
            ),
            Kind::Nintendo => (
                (cx + unit * 0.18, cy - unit * 0.04),
                (cx - unit * 0.24, cy - unit * 0.26),
                (cx + unit * 0.24, cy - unit * 0.26),
                Some((cx - unit * 0.18, cy - unit * 0.04)),
                None,
            ),
            Kind::Other => (
                (cx, cy - unit * 0.36),
                (cx - unit * 0.24, cy - unit * 0.12),
                (cx + unit * 0.24, cy - unit * 0.12),
                None,
                None,
            ),
        };

        Self {
            cx,
            cy,
            unit,
            left_stick,
            right_stick,
            dpad,
            face,
            left_bumper,
            right_bumper,
            left_trigger_bar,
            right_trigger_bar,
            guide,
            back,
            start,
            share,
            touchpad,
        }
    }

    fn face_positions(&self) -> [(GamepadButton, (f32, f32)); 4] {
        let spread = self.unit * 0.23;
        let (fx, fy) = self.face;

        [
            (GamepadButton::South, (fx, fy + spread)),
            (GamepadButton::East, (fx + spread, fy)),
            (GamepadButton::North, (fx, fy - spread)),
            (GamepadButton::West, (fx - spread, fy)),
        ]
    }
}

fn draw_pad_labels(look: &PadLook, rect: Rect, on: &mut Sketch<'_>) {
    let layout = PadLayout::of(look.kind, rect, look.compact);
    let (lt_name, rt_name) = trigger_labels(look.kind);
    let (lb_name, rb_name) = bumper_labels(look.kind);

    let lt_pct = format!("{} %", (look.left_trigger * 100.0).round() as u32);
    let rt_pct = format!("{} %", (look.right_trigger * 100.0).round() as u32);
    let label_h = on.of(16.0);
    let gap = on.of(6.0);
    let bar_mid_y =
        layout.left_trigger_bar.y + layout.left_trigger_bar.height * 0.5 - label_h * 0.5;

    let lt_ink = Ink::of(
        if look.left_trigger > 0.02 || look.is_lit(GamepadButton::LeftTrigger) {
            on.wear.accent_ink
        } else {
            on.wear.faint
        },
        on.wear.raised,
    )
    .small()
    .bold();
    let rt_ink = Ink::of(
        if look.right_trigger > 0.02 || look.is_lit(GamepadButton::RightTrigger) {
            on.wear.accent_ink
        } else {
            on.wear.faint
        },
        on.wear.raised,
    )
    .small()
    .bold();

    let name_w = on.of(34.0);
    let pct_w = on.of(48.0);

    on.right(
        Rect::new(
            layout.left_trigger_bar.x - gap - name_w,
            bar_mid_y,
            name_w,
            label_h,
        ),
        lt_name,
        lt_ink,
    );
    on.left(
        Rect::new(
            layout.right_trigger_bar.right() + gap,
            bar_mid_y,
            name_w,
            label_h,
        ),
        rt_name,
        rt_ink,
    );

    if !look.compact {
        let faint_ink = Ink::of(on.wear.faint, on.wear.raised).small();

        on.left(
            Rect::new(
                layout.left_trigger_bar.right() + gap,
                bar_mid_y,
                pct_w,
                label_h,
            ),
            &lt_pct,
            faint_ink,
        );
        on.right(
            Rect::new(
                layout.right_trigger_bar.x - gap - pct_w,
                bar_mid_y,
                pct_w,
                label_h,
            ),
            &rt_pct,
            faint_ink,
        );
    }

    let bumper_w = layout.unit * 0.56;
    let bumper_h = layout.unit * 0.18;
    let do_names_fit = on.of(9.0) <= bumper_h;

    for (button, center, label) in [
        (GamepadButton::LeftBumper, layout.left_bumper, lb_name),
        (GamepadButton::RightBumper, layout.right_bumper, rb_name),
    ]
    .into_iter()
    .filter(|_| do_names_fit)
    {
        let lit = look.is_lit(button);
        let ink = Ink::of(
            if lit {
                on.wear.on_accent
            } else {
                on.wear.faint
            },
            if lit { on.wear.accent } else { on.wear.lifted },
        )
        .small()
        .bold();

        on.middle(
            Rect::new(
                center.0 - bumper_w * 0.5,
                center.1 - bumper_h * 0.5,
                bumper_w,
                bumper_h,
            ),
            label,
            ink,
        );
    }

    if look.kind != Kind::PlayStation {
        let btn_r = layout.unit * 0.115;

        for (button, pos) in layout.face_positions() {
            let glyph = match button {
                GamepadButton::South => look.face_labels.south,
                GamepadButton::East => look.face_labels.east,
                GamepadButton::North => look.face_labels.north,
                GamepadButton::West => look.face_labels.west,
                _ => continue,
            };
            let lit = look.is_lit(button);
            let ink = Ink::of(
                if lit { on.wear.on_accent } else { on.wear.text },
                if lit { on.wear.accent } else { on.wear.lifted },
            )
            .small()
            .bold();

            on.middle(
                Rect::new(pos.0 - btn_r, pos.1 - btn_r, btn_r * 2.0, btn_r * 2.0),
                face_glyph_short(glyph),
                ink,
            );
        }
    }
}

fn rasterize_pad(look: &PadLook, width: i32, height: i32, wear: Wear) -> Pixels {
    let mut canvas = Canvas::new(width as usize, height as usize);
    let rect = Rect::new(0.0, 0.0, width as f32, height as f32);
    let layout = PadLayout::of(look.kind, rect, look.compact);
    let u = layout.unit;

    let body_fill = mixed(wear.ground, wear.raised, 0.55);
    let body_stroke = wear.line;
    let well_fill = wear.ground;
    let cap_fill = wear.lifted;
    let cap_stroke = mixed(wear.line, wear.faint, 0.45);
    let accent_soft = mixed(wear.raised, wear.accent, 0.25);

    draw_trigger_bar(
        &mut canvas,
        layout.left_trigger_bar,
        look.left_trigger,
        look.is_lit(GamepadButton::LeftTrigger),
        wear,
    );
    draw_trigger_bar(
        &mut canvas,
        layout.right_trigger_bar,
        look.right_trigger,
        look.is_lit(GamepadButton::RightTrigger),
        wear,
    );

    for (button, center) in [
        (GamepadButton::LeftBumper, layout.left_bumper),
        (GamepadButton::RightBumper, layout.right_bumper),
    ] {
        let lit = look.is_lit(button);
        let fill = if lit { wear.accent } else { wear.lifted };
        let bw = u * 0.62;
        let bh = u * 0.19;

        let r = Rect::new(center.0 - bw * 0.5, center.1 - bh * 0.5, bw, bh);

        canvas.rounded_rect_fill(r, bh * 0.48, fill, 1.0);

        if !lit {
            canvas.rounded_rect_stroke(r, bh * 0.48, 1.2, body_stroke, 1.0);
        }
    }

    canvas.controller_body(layout.cx, layout.cy, u, body_fill, body_stroke);

    if let Some(tp) = layout.touchpad {
        let lit = look.is_lit(GamepadButton::Touchpad);
        let fill = if lit { wear.accent } else { well_fill };
        let stroke = if lit { wear.accent } else { body_stroke };

        canvas.rounded_rect_fill(tp, u * 0.08, fill, 1.0);
        canvas.rounded_rect_stroke(tp, u * 0.08, 1.2, stroke, 1.0);
    }

    draw_dpad(&mut canvas, layout.dpad, u, look, wear);

    draw_stick(
        &mut canvas,
        layout.left_stick,
        u,
        StickLook {
            shown: look.left_stick,
            raw: look.left_stick_raw,
            is_clicked: look.is_lit(GamepadButton::LeftStick),
        },
        wear,
    );
    draw_stick(
        &mut canvas,
        layout.right_stick,
        u,
        StickLook {
            shown: look.right_stick,
            raw: look.right_stick_raw,
            is_clicked: look.is_lit(GamepadButton::RightStick),
        },
        wear,
    );

    let btn_r = u * 0.115;

    for (button, (bx, by)) in layout.face_positions() {
        let lit = look.is_lit(button);
        let fill = if lit { wear.accent } else { cap_fill };
        let stroke = if lit { wear.accent } else { cap_stroke };

        canvas.circle_fill(bx, by, btn_r, fill, 1.0);
        canvas.circle_stroke(bx, by, btn_r, 1.2, stroke, 1.0);

        if look.kind == Kind::PlayStation {
            let glyph = match button {
                GamepadButton::South => FaceGlyph::Cross,
                GamepadButton::East => FaceGlyph::Circle,
                GamepadButton::North => FaceGlyph::Triangle,
                GamepadButton::West => FaceGlyph::Square,
                _ => continue,
            };
            let glyph_ink = if lit { wear.on_accent } else { wear.text };

            draw_ps_glyph(&mut canvas, bx, by, btn_r * 0.5, glyph, glyph_ink);
        }
    }

    let guide_r = u * 0.095;
    let guide_lit = look.is_lit(GamepadButton::Guide);

    canvas.circle_fill(
        layout.guide.0,
        layout.guide.1,
        guide_r,
        if guide_lit { wear.accent } else { well_fill },
        1.0,
    );
    canvas.circle_stroke(
        layout.guide.0,
        layout.guide.1,
        guide_r,
        1.4,
        if guide_lit { wear.accent } else { cap_stroke },
        1.0,
    );

    for (button, pos) in [
        (GamepadButton::Back, layout.back),
        (GamepadButton::Start, layout.start),
    ] {
        let lit = look.is_lit(button);
        let r = u * 0.062;

        canvas.circle_fill(
            pos.0,
            pos.1,
            r,
            if lit { wear.accent } else { cap_fill },
            1.0,
        );
        canvas.circle_stroke(
            pos.0,
            pos.1,
            r,
            1.1,
            if lit { wear.accent } else { cap_stroke },
            1.0,
        );
    }

    if let Some(share_pos) = layout.share {
        let lit = look.is_lit(GamepadButton::Share);
        let sw = u * 0.14;
        let sh = u * 0.085;

        let sr = Rect::new(share_pos.0 - sw * 0.5, share_pos.1 - sh * 0.5, sw, sh);

        canvas.rounded_rect_fill(
            sr,
            sh * 0.48,
            if lit { wear.accent } else { accent_soft },
            1.0,
        );
        canvas.rounded_rect_stroke(
            sr,
            sh * 0.48,
            1.1,
            if lit { wear.accent } else { cap_stroke },
            1.0,
        );
    }

    canvas.into_pixels()
}

fn draw_trigger_bar(canvas: &mut Canvas, rect: Rect, value: f32, lit: bool, wear: Wear) {
    let radius = rect.height * 0.5;

    canvas.rounded_rect_fill(rect, radius, wear.ground, 1.0);
    canvas.rounded_rect_stroke(rect, radius, 1.1, wear.line, 1.0);

    let fill_share = if lit { value.max(0.35) } else { value }.clamp(0.0, 1.0);

    if fill_share > 0.01 {
        let fill_w = (rect.width * fill_share).max(rect.height);
        let fill_rect = Rect::new(rect.x, rect.y, fill_w.min(rect.width), rect.height);

        canvas.rounded_rect_fill(fill_rect, radius, wear.accent, 1.0);
    }
}

fn draw_dpad(canvas: &mut Canvas, (dx, dy): (f32, f32), u: f32, look: &PadLook, wear: Wear) {
    let arm_len = u * 0.24;
    let arm_thick = u * 0.135;
    let half_t = arm_thick * 0.5;
    let base = wear.lifted;
    let stroke = mixed(wear.line, wear.faint, 0.35);

    let horiz = Rect::new(dx - arm_len, dy - half_t, arm_len * 2.0, arm_thick);
    let vert = Rect::new(dx - half_t, dy - arm_len, arm_thick, arm_len * 2.0);

    canvas.rounded_rect_fill(horiz, u * 0.03, base, 1.0);
    canvas.rounded_rect_fill(vert, u * 0.03, base, 1.0);
    canvas.rounded_rect_stroke(horiz, u * 0.03, 1.0, stroke, 0.8);
    canvas.rounded_rect_stroke(vert, u * 0.03, 1.0, stroke, 0.8);

    let arms = [
        (
            GamepadButton::DpadUp,
            Rect::new(
                dx - half_t + 1.0,
                dy - arm_len + 1.0,
                arm_thick - 2.0,
                arm_len - half_t,
            ),
        ),
        (
            GamepadButton::DpadDown,
            Rect::new(
                dx - half_t + 1.0,
                dy + half_t - 1.0,
                arm_thick - 2.0,
                arm_len - half_t,
            ),
        ),
        (
            GamepadButton::DpadLeft,
            Rect::new(
                dx - arm_len + 1.0,
                dy - half_t + 1.0,
                arm_len - half_t,
                arm_thick - 2.0,
            ),
        ),
        (
            GamepadButton::DpadRight,
            Rect::new(
                dx + half_t - 1.0,
                dy - half_t + 1.0,
                arm_len - half_t,
                arm_thick - 2.0,
            ),
        ),
    ];

    for (button, rect) in arms {
        if look.is_lit(button) {
            canvas.rounded_rect_fill(rect, u * 0.025, wear.accent, 1.0);
        }
    }

    canvas.circle_fill(dx, dy, u * 0.04, wear.ground, 0.55);
}

#[derive(Clone, Copy)]
struct StickLook {
    shown: StickPoint,
    raw: StickPoint,
    is_clicked: bool,
}

fn draw_stick(
    canvas: &mut Canvas,
    (sx, sy): (f32, f32),
    u: f32,
    StickLook {
        shown: pos,
        raw,
        is_clicked: clicked,
    }: StickLook,
    wear: Wear,
) {
    let well_fill = wear.ground;
    let cap_fill = wear.lifted;
    let cap_stroke = mixed(wear.line, wear.faint, 0.45);
    let well_r = u * 0.255;
    let cap_r = u * 0.165;

    let travel = well_r - cap_r * 0.55;

    canvas.circle_fill(sx, sy, well_r, well_fill, 1.0);
    canvas.circle_stroke(sx, sy, well_r, 1.2, wear.line, 1.0);

    let moved = pos.x.hypot(pos.y) > 0.02 || clicked;
    let raw_differs = (pos.x - raw.x).hypot(pos.y - raw.y) > 0.06;

    if raw_differs {
        let rx = sx + raw.x.clamp(-1.0, 1.0) * travel;
        let ry = sy + raw.y.clamp(-1.0, 1.0) * travel;

        canvas.circle_stroke(rx, ry, cap_r * 0.6, 1.1, wear.faint, 0.5);
    }

    let kx = sx + pos.x.clamp(-1.0, 1.0) * travel;
    let ky = sy + pos.y.clamp(-1.0, 1.0) * travel;
    let fill = if clicked {
        wear.accent
    } else if moved {
        mixed(cap_fill, wear.accent, 0.28)
    } else {
        cap_fill
    };
    let ring = if clicked || moved {
        wear.accent
    } else {
        cap_stroke
    };

    canvas.circle_fill(kx, ky, cap_r, fill, 1.0);
    canvas.circle_stroke(kx, ky, cap_r, if moved { 1.8 } else { 1.2 }, ring, 1.0);
    canvas.circle_stroke(
        kx,
        ky,
        cap_r * 0.58,
        1.0,
        if clicked { wear.on_accent } else { wear.line },
        0.7,
    );
}

fn draw_ps_glyph(canvas: &mut Canvas, cx: f32, cy: f32, r: f32, glyph: FaceGlyph, ink: Rgb) {
    let thick = (r * 0.28).max(1.3);

    match glyph {
        FaceGlyph::Cross => {
            let d = r * 0.78;

            canvas.segment((cx - d, cy - d), (cx + d, cy + d), thick, ink, 1.0);
            canvas.segment((cx + d, cy - d), (cx - d, cy + d), thick, ink, 1.0);
        }

        FaceGlyph::Circle => {
            canvas.circle_stroke(cx, cy, r * 0.85, thick, ink, 1.0);
        }

        FaceGlyph::Square => {
            let d = r * 0.76;

            canvas.rounded_rect_stroke(
                Rect::new(cx - d, cy - d, d * 2.0, d * 2.0),
                1.0,
                thick,
                ink,
                1.0,
            );
        }

        FaceGlyph::Triangle => {
            let top = (cx, cy - r * 0.88);
            let bl = (cx - r * 0.84, cy + r * 0.68);
            let br = (cx + r * 0.84, cy + r * 0.68);

            canvas.segment(top, bl, thick, ink, 1.0);
            canvas.segment(bl, br, thick, ink, 1.0);
            canvas.segment(br, top, thick, ink, 1.0);
        }

        _ => {}
    }
}

pub fn draw_stick_plot(look: &StickPlotLook, rect: Rect, kept: &KeptStick, on: &mut Sketch<'_>) {
    let island = on.island_within(rect);
    let (width, height) = (rect.width.round() as i32, rect.height.round() as i32);

    if width > 8 && height > 8 {
        let key = StickCacheKey {
            look: look.clone(),
            width,
            height,
            ground: on.wear.ground,
            raised: on.wear.raised,
            line: on.wear.line,
            faint: on.wear.faint,
            accent: on.wear.accent,
            accent_ink: on.wear.accent_ink,
        };
        let picture = kept.picture(key, *on.wear);

        on.picture(rect, &picture);

        let ink = Ink::of(on.wear.faint, on.wear.ground).sized(TextSize::Small);
        let pad = on.of(4.0);
        let tag_w = on.of(32.0);
        let tag_h = on.of(18.0);

        on.middle(
            Rect::new(
                rect.x + rect.width * 0.5 - tag_w * 0.5,
                rect.y + pad,
                tag_w,
                tag_h,
            ),
            "-Y",
            ink,
        );
        on.middle(
            Rect::new(
                rect.x + rect.width * 0.5 - tag_w * 0.5,
                rect.bottom() - pad - tag_h,
                tag_w,
                tag_h,
            ),
            "+Y",
            ink,
        );
        on.left(
            Rect::new(
                rect.x + pad,
                rect.y + rect.height * 0.5 - tag_h * 0.5,
                tag_w,
                tag_h,
            ),
            "-X",
            ink,
        );
        on.right(
            Rect::new(
                rect.right() - pad - tag_w,
                rect.y + rect.height * 0.5 - tag_h * 0.5,
                tag_w,
                tag_h,
            ),
            "+X",
            ink,
        );
    }

    on.island_to(island);
}

impl KeptStick {
    fn picture(&self, key: StickCacheKey, wear: Wear) -> Picture {
        let mut slot = self.0.borrow_mut();

        if let Some((cached, picture)) = &*slot
            && *cached == key
        {
            return picture.clone();
        }

        let pixels = rasterize_stick_plot(&key.look, key.width, key.height, wear);
        let picture = Picture::from(pixels);

        *slot = Some((key, picture.clone()));
        picture
    }
}

fn rasterize_stick_plot(look: &StickPlotLook, width: i32, height: i32, wear: Wear) -> Pixels {
    let mut canvas = Canvas::new(width as usize, height as usize);
    let w = width as f32;
    let h = height as f32;

    let full = Rect::new(0.5, 0.5, w - 1.0, h - 1.0);

    canvas.rounded_rect_fill(full, 10.0, wear.ground, 1.0);
    canvas.rounded_rect_stroke(full, 10.0, 1.0, wear.line, 1.0);

    let cx = w * 0.5;
    let cy = h * 0.5;
    let radius = (w.min(h) * 0.5 - 30.0).max(16.0);

    canvas.segment((cx - radius, cy), (cx + radius, cy), 1.0, wear.line, 0.7);
    canvas.segment((cx, cy - radius), (cx, cy + radius), 1.0, wear.line, 0.7);
    canvas.circle_stroke(cx, cy, radius, 1.2, wear.line, 0.9);

    let outer_r = radius * (1.0 - look.outer_dead_zone).clamp(0.1, 1.0);

    canvas.dashed_circle(cx, cy, outer_r, 1.3, wear.faint, 0.8);

    let inner_r = radius * look.inner_dead_zone.clamp(0.0, 0.95);

    if inner_r > 1.0 {
        canvas.circle_fill(cx, cy, inner_r, wear.accent, 0.14);
        canvas.circle_stroke(cx, cy, inner_r, 1.2, wear.accent, 0.55);
    }

    if look.trail.len() >= 2 {
        for pair in look.trail.windows(2) {
            let a = (
                cx + pair[0].x.clamp(-1.0, 1.0) * radius,
                cy + pair[0].y.clamp(-1.0, 1.0) * radius,
            );
            let b = (
                cx + pair[1].x.clamp(-1.0, 1.0) * radius,
                cy + pair[1].y.clamp(-1.0, 1.0) * radius,
            );

            canvas.segment(a, b, 1.6, wear.accent, 0.45);
        }
    }

    let raw_pt = (
        cx + look.raw.x.clamp(-1.0, 1.0) * radius,
        cy + look.raw.y.clamp(-1.0, 1.0) * radius,
    );
    let cal_pt = (
        cx + look.calibrated.x.clamp(-1.0, 1.0) * radius,
        cy + look.calibrated.y.clamp(-1.0, 1.0) * radius,
    );

    canvas.circle_stroke(raw_pt.0, raw_pt.1, 5.0, 1.5, wear.faint, 0.9);
    canvas.segment((cx, cy), cal_pt, 2.0, wear.accent, 0.9);
    canvas.circle_fill(cal_pt.0, cal_pt.1, 5.5, wear.accent, 1.0);
    canvas.circle_stroke(cal_pt.0, cal_pt.1, 8.5, 1.3, wear.accent, 0.45);

    canvas.into_pixels()
}

pub fn draw_trigger_gauge(
    raw: f32,
    calibrated: f32,
    inner: f32,
    outer: f32,
    rect: Rect,
    on: &mut Sketch<'_>,
) {
    let island = on.island_within(rect);
    let rail_h = on.of(8.0);
    let raw_h = on.of(4.0);
    let gap = on.of(4.0);

    let top_y = rect.y + (rect.height - (rail_h + gap + raw_h)) * 0.5;

    let cal_rect = Rect::new(rect.x, top_y, rect.width, rail_h);
    let raw_rect = Rect::new(rect.x, top_y + rail_h + gap, rect.width, raw_h);

    on.fill(cal_rect, on.wear.ground, rail_h * 0.5);
    on.border(cal_rect, on.wear.line, rail_h * 0.5, on.thin());

    let cal_w = (rect.width * calibrated.clamp(0.0, 1.0)).round();

    if cal_w > 0.5 {
        on.fill(
            Rect::new(
                cal_rect.x,
                cal_rect.y,
                cal_w.max(rail_h).min(rect.width),
                rail_h,
            ),
            on.wear.accent,
            rail_h * 0.5,
        );
    }

    on.fill(raw_rect, on.wear.ground, raw_h * 0.5);

    let raw_w = (rect.width * raw.clamp(0.0, 1.0)).round();

    if raw_w > 0.5 {
        on.fill(
            Rect::new(
                raw_rect.x,
                raw_rect.y,
                raw_w.max(raw_h).min(rect.width),
                raw_h,
            ),
            on.wear.faint,
            raw_h * 0.5,
        );
    }

    let mark_w = on.of(1.5).max(1.0);
    let mark_h = rail_h + gap + raw_h + on.of(4.0);
    let mark_y = top_y - on.of(2.0);

    if inner > 0.005 {
        let mx = rect.x + rect.width * inner.clamp(0.0, 0.95);

        on.faded(
            Rect::new(mx - mark_w * 0.5, mark_y, mark_w, mark_h),
            on.wear.accent_ink,
            0.7,
            0.0,
        );
    }

    if outer > 0.005 {
        let mx = rect.x + rect.width * (1.0 - outer).clamp(0.05, 1.0);

        on.faded(
            Rect::new(mx - mark_w * 0.5, mark_y, mark_w, mark_h),
            on.wear.accent_ink,
            0.7,
            0.0,
        );
    }

    on.island_to(island);
}

struct Canvas {
    width: usize,
    height: usize,
    bytes: Vec<u8>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            bytes: vec![0; width * height * 4],
        }
    }

    fn into_pixels(self) -> Pixels {
        Pixels {
            size: Size {
                width: self.width as i32,
                height: self.height as i32,
            },
            bytes: self.bytes,
        }
    }

    fn blend(&mut self, x: usize, y: usize, colour: Rgb, alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);

        if a <= 0.001 || x >= self.width || y >= self.height {
            return;
        }

        let idx = (y * self.width + x) * 4;
        let dst_a = f32::from(self.bytes[idx + 3]) / 255.0;
        let out_a = a + dst_a * (1.0 - a);

        if out_a <= 0.0001 {
            return;
        }

        let mix_ch = |src: u8, dst_pm: u8| -> u8 {
            let s = f32::from(src) * a;
            let d = f32::from(dst_pm) * (1.0 - a);

            (s + d).round().clamp(0.0, 255.0) as u8
        };

        self.bytes[idx] = mix_ch(colour.blue, self.bytes[idx]);
        self.bytes[idx + 1] = mix_ch(colour.green, self.bytes[idx + 1]);
        self.bytes[idx + 2] = mix_ch(colour.red, self.bytes[idx + 2]);
        self.bytes[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    fn circle_fill(&mut self, cx: f32, cy: f32, r: f32, colour: Rgb, opacity: f32) {
        let x0 = (cx - r - 1.5).floor().max(0.0) as usize;
        let x1 = (cx + r + 1.5).ceil().min(self.width as f32) as usize;
        let y0 = (cy - r - 1.5).floor().max(0.0) as usize;
        let y1 = (cy + r + 1.5).ceil().min(self.height as f32) as usize;

        for y in y0..y1 {
            let py = y as f32 + 0.5 - cy;

            for x in x0..x1 {
                let px = x as f32 + 0.5 - cx;
                let d = px.hypot(py) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);

                if cov > 0.0 {
                    self.blend(x, y, colour, cov * opacity);
                }
            }
        }
    }

    fn circle_stroke(&mut self, cx: f32, cy: f32, r: f32, width: f32, colour: Rgb, opacity: f32) {
        let half = width * 0.5;
        let reach = r + half + 1.5;
        let x0 = (cx - reach).floor().max(0.0) as usize;
        let x1 = (cx + reach).ceil().min(self.width as f32) as usize;
        let y0 = (cy - reach).floor().max(0.0) as usize;
        let y1 = (cy + reach).ceil().min(self.height as f32) as usize;

        for y in y0..y1 {
            let py = y as f32 + 0.5 - cy;

            for x in x0..x1 {
                let px = x as f32 + 0.5 - cx;
                let d = (px.hypot(py) - r).abs() - half;
                let cov = (0.5 - d).clamp(0.0, 1.0);

                if cov > 0.0 {
                    self.blend(x, y, colour, cov * opacity);
                }
            }
        }
    }

    fn dashed_circle(&mut self, cx: f32, cy: f32, r: f32, width: f32, colour: Rgb, opacity: f32) {
        let dashes = ((2.0 * PI * r) / 8.0).round().max(12.0);
        let half = width * 0.5;
        let reach = r + half + 1.5;
        let x0 = (cx - reach).floor().max(0.0) as usize;
        let x1 = (cx + reach).ceil().min(self.width as f32) as usize;
        let y0 = (cy - reach).floor().max(0.0) as usize;
        let y1 = (cy + reach).ceil().min(self.height as f32) as usize;

        for y in y0..y1 {
            let py = y as f32 + 0.5 - cy;

            for x in x0..x1 {
                let px = x as f32 + 0.5 - cx;
                let d = (px.hypot(py) - r).abs() - half;
                let cov = (0.5 - d).clamp(0.0, 1.0);

                if cov > 0.0 {
                    let angle = (py.atan2(px) + PI) / (2.0 * PI);
                    let phase = (angle * dashes).fract();

                    if phase < 0.55 {
                        self.blend(x, y, colour, cov * opacity);
                    }
                }
            }
        }
    }

    fn rounded_rect_fill(&mut self, rect: Rect, radius: f32, colour: Rgb, opacity: f32) {
        let r = radius.min(rect.width * 0.5).min(rect.height * 0.5).max(0.0);
        let cx = rect.x + rect.width * 0.5;
        let cy = rect.y + rect.height * 0.5;
        let hx = rect.width * 0.5 - r;
        let hy = rect.height * 0.5 - r;

        let x0 = (rect.x - 1.5).floor().max(0.0) as usize;
        let x1 = (rect.right() + 1.5).ceil().min(self.width as f32) as usize;
        let y0 = (rect.y - 1.5).floor().max(0.0) as usize;
        let y1 = (rect.bottom() + 1.5).ceil().min(self.height as f32) as usize;

        for y in y0..y1 {
            let py = (y as f32 + 0.5 - cy).abs() - hy;

            for x in x0..x1 {
                let px = (x as f32 + 0.5 - cx).abs() - hx;
                let d = px.max(0.0).hypot(py.max(0.0)) + px.max(py).min(0.0) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);

                if cov > 0.0 {
                    self.blend(x, y, colour, cov * opacity);
                }
            }
        }
    }

    fn rounded_rect_stroke(
        &mut self,
        rect: Rect,
        radius: f32,
        width: f32,
        colour: Rgb,
        opacity: f32,
    ) {
        let r = radius.min(rect.width * 0.5).min(rect.height * 0.5).max(0.0);
        let half = width * 0.5;
        let cx = rect.x + rect.width * 0.5;
        let cy = rect.y + rect.height * 0.5;
        let hx = rect.width * 0.5 - r;
        let hy = rect.height * 0.5 - r;

        let x0 = (rect.x - half - 1.5).floor().max(0.0) as usize;
        let x1 = (rect.right() + half + 1.5).ceil().min(self.width as f32) as usize;
        let y0 = (rect.y - half - 1.5).floor().max(0.0) as usize;
        let y1 = (rect.bottom() + half + 1.5).ceil().min(self.height as f32) as usize;

        for y in y0..y1 {
            let py = (y as f32 + 0.5 - cy).abs() - hy;

            for x in x0..x1 {
                let px = (x as f32 + 0.5 - cx).abs() - hx;
                let d = (px.max(0.0).hypot(py.max(0.0)) + px.max(py).min(0.0) - r).abs() - half;
                let cov = (0.5 - d).clamp(0.0, 1.0);

                if cov > 0.0 {
                    self.blend(x, y, colour, cov * opacity);
                }
            }
        }
    }

    fn segment(&mut self, a: (f32, f32), b: (f32, f32), width: f32, colour: Rgb, opacity: f32) {
        let half = width * 0.5;
        let reach = half + 1.5;
        let x0 = (a.0.min(b.0) - reach).floor().max(0.0) as usize;
        let x1 = (a.0.max(b.0) + reach).ceil().min(self.width as f32) as usize;
        let y0 = (a.1.min(b.1) - reach).floor().max(0.0) as usize;
        let y1 = (a.1.max(b.1) + reach).ceil().min(self.height as f32) as usize;

        let vx = b.0 - a.0;
        let vy = b.1 - a.1;

        let len_sq = vx * vx + vy * vy;

        for y in y0..y1 {
            let py = y as f32 + 0.5 - a.1;

            for x in x0..x1 {
                let px = x as f32 + 0.5 - a.0;
                let t = if len_sq > 1e-6 {
                    ((px * vx + py * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                let d = (px - t * vx).hypot(py - t * vy) - half;
                let cov = (0.5 - d).clamp(0.0, 1.0);

                if cov > 0.0 {
                    self.blend(x, y, colour, cov * opacity);
                }
            }
        }
    }

    fn controller_body(&mut self, cx: f32, cy: f32, u: f32, fill: Rgb, stroke: Rgb) {
        let x0 = (cx - u * 1.65).floor().max(0.0) as usize;
        let x1 = (cx + u * 1.65).ceil().min(self.width as f32) as usize;
        let y0 = (cy - u * 0.85).floor().max(0.0) as usize;
        let y1 = (cy + u * 1.15).ceil().min(self.height as f32) as usize;

        for y in y0..y1 {
            let ny = (y as f32 + 0.5 - cy) / u;

            for x in x0..x1 {
                let nx = (x as f32 + 0.5 - cx).abs() / u;
                let d = sdf_controller(nx, ny) * u;
                let fill_cov = (0.5 - d).clamp(0.0, 1.0);

                if fill_cov > 0.0 {
                    self.blend(x, y, fill, fill_cov);
                }

                let stroke_cov = (0.5 - (d.abs() - 0.8)).clamp(0.0, 1.0);

                if stroke_cov > 0.0 {
                    self.blend(x, y, stroke, stroke_cov);
                }
            }
        }
    }
}

fn sdf_controller(nx: f32, ny: f32) -> f32 {
    let center_box = sdf_rounded_box(nx, ny + 0.14, 0.92, 0.44, 0.28);
    let shoulder = ((nx - 0.84).hypot(ny + 0.14)) - 0.54;
    let grip = sdf_capsule(nx, ny, (0.94, 0.08), (1.18, 0.68), 0.30);

    let body = smooth_min(smooth_min(center_box, shoulder, 0.16), grip, 0.20);
    let bottom_cut = -((nx).hypot(ny - 0.96) - 0.52);

    smooth_max(body, bottom_cut, 0.12)
}

fn sdf_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);

    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn sdf_capsule(px: f32, py: f32, a: (f32, f32), b: (f32, f32), r: f32) -> f32 {
    let pax = px - a.0;
    let pay = py - a.1;
    let bax = b.0 - a.0;
    let bay = b.1 - a.1;

    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);

    (pax - bax * h).hypot(pay - bay * h) - r
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;

    a.min(b) - h * h * k * 0.25
}

fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    -smooth_min(-a, -b, k)
}
