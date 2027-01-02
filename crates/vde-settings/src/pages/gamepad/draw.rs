use std::{cell::RefCell, f32::consts::PI, rc::Rc};

use vde_config::GamepadButton;
use vde_core::{Picture, Pixels, Rgb, Size};
use vde_pads::{FaceGlyph, FaceLabels, Kind, PadState, StickPoint, TriggerState};
use vde_picture::decoded;
use vde_theme::Wear;
use vde_toolkit::widgets::{Ink, Measure, Rect, Size as TextSize, Sketch};

use super::{
    said::{bumper_labels, face_glyph_short, trigger_labels},
    taken_apart::{Laid, Names, Seen, Shades},
};

const APART: f32 = 7.0;
const CAPITAL_BY_A_FACE: f32 = 0.45;

#[derive(Clone, Debug, PartialEq)]
pub struct PadLook {
    pub kind: Kind,
    pub face_labels: FaceLabels,
    pub lit: Vec<GamepadButton>,
    pub left_stick: StickPoint,
    pub right_stick: StickPoint,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub is_small: bool,
}

struct DrawnPad {
    seen: Seen,
    picture: Option<Picture>,
}

#[derive(Clone, Default)]
pub struct KeptPad(Rc<RefCell<Option<DrawnPad>>>);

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
        is_small: bool,
    ) -> Self {
        let pulled = |trigger: TriggerState, button: GamepadButton| {
            let is_only_a_button = state.buttons.contains(&button) && trigger.raw == 0.0;

            if marked == Some(button) || is_only_a_button {
                1.0
            } else {
                trigger.calibrated
            }
        };

        Self {
            kind,
            face_labels,
            lit: GamepadButton::ALL
                .into_iter()
                .filter(|&button| is_drawn(button, kind))
                .filter(|button| state.buttons.contains(button) || marked == Some(*button))
                .collect(),
            left_stick: state.left_stick.calibrated,
            right_stick: state.right_stick.calibrated,
            left_trigger: pulled(state.left_trigger, GamepadButton::LeftTrigger),
            right_trigger: pulled(state.right_trigger, GamepadButton::RightTrigger),
            is_small,
        }
    }

    fn is_lit(&self, button: GamepadButton) -> bool {
        self.lit.contains(&button)
    }

    fn laid(&self, rect: Rect, measure: &Measure) -> Laid {
        const TALL: f32 = 24.0;
        const UNDER_THE_LETTERS: f32 = 8.0;

        let names = (!self.is_small).then(|| {
            let (left, right) = trigger_labels(self.kind);
            let wide = |name: &str| measure.width_as(TextSize::Small, true, name);

            Names {
                wide: wide(left).max(wide(right))
                    + measure.of(APART)
                    + measure.width_as(TextSize::Small, false, "100 %"),
                tall: measure
                    .of(TALL)
                    .max(measure.letters(TextSize::Small).height + measure.of(UNDER_THE_LETTERS)),
            }
        });

        Laid::of(self.kind, names, rect, measure.scale)
    }

    fn seen(&self, laid: Laid, wear: &Wear) -> Seen {
        Seen {
            kind: self.kind,
            face_labels: self.face_labels,
            laid,
            shades: Shades::of(wear),
            lit: self.lit.clone(),
            sticks: [self.left_stick, self.right_stick].map(|stick| laid.pushed(stick)),
            pulled: [self.left_trigger, self.right_trigger].map(|share| laid.pulled(share)),
        }
    }
}

impl KeptPad {
    fn picture(&self, seen: Seen) -> Option<Picture> {
        let mut slot = self.0.borrow_mut();

        if let Some(kept) = &*slot
            && kept.seen == seen
        {
            return kept.picture.clone();
        }

        let side = seen
            .laid
            .size
            .width
            .max(seen.laid.size.height)
            .unsigned_abs();
        let picture = decoded(seen.drawn().as_bytes(), side)
            .map(Picture::from)
            .inspect_err(|error| {
                eprintln!("vde-settings: the picture of a gamepad was not drawn: {error}");
            })
            .ok();

        *slot = Some(DrawnPad {
            seen,
            picture: picture.clone(),
        });
        picture
    }
}

pub fn draw_pad(look: &PadLook, rect: Rect, kept: &KeptPad, on: &mut Sketch<'_>) {
    let laid = look.laid(rect, on.measure);

    if laid.size.width < 4 || laid.size.height < 4 {
        return;
    }

    let island = on.island_within(rect);
    let drawn = laid.within(rect);

    if let Some(picture) = kept.picture(look.seen(laid, on.wear)) {
        on.picture(drawn, &picture);
    }

    write_on_the_faces(look, &laid, drawn, on);

    if !look.is_small {
        name_the_triggers(look, &laid, drawn, on);
        name_the_bumpers(look, &laid, drawn, on);
    }

    on.island_to(island);
}

const fn is_drawn(button: GamepadButton, kind: Kind) -> bool {
    match button {
        GamepadButton::LeftTrigger
        | GamepadButton::RightTrigger
        | GamepadButton::Paddle1
        | GamepadButton::Paddle2
        | GamepadButton::Paddle3
        | GamepadButton::Paddle4 => false,
        GamepadButton::Touchpad => matches!(kind, Kind::PlayStation),
        GamepadButton::Share => !matches!(kind, Kind::PlayStation),
        _ => true,
    }
}

fn write_on_the_faces(look: &PadLook, laid: &Laid, drawn: Rect, on: &mut Sketch<'_>) {
    let shades = Shades::of(on.wear);

    for (button, face) in laid.faces(drawn) {
        let glyph = match button {
            GamepadButton::North => look.face_labels.north,
            GamepadButton::East => look.face_labels.east,
            GamepadButton::West => look.face_labels.west,
            _ => look.face_labels.south,
        };
        let is_a_sign = matches!(
            glyph,
            FaceGlyph::Cross | FaceGlyph::Circle | FaceGlyph::Square | FaceGlyph::Triangle
        );

        if is_a_sign {
            continue;
        }

        let is_lit = look.is_lit(button);
        let ink = Ink::of(shades.on_a_button(is_lit), shades.of_a_button(is_lit))
            .sized(nearest_size(face.height * CAPITAL_BY_A_FACE, on.measure))
            .bold();

        on.middle(face, face_glyph_short(glyph), ink);
    }
}

fn name_the_triggers(look: &PadLook, laid: &Laid, drawn: Rect, on: &mut Sketch<'_>) {
    const IN_SIGHT: f32 = 0.01;

    let (left, right) = trigger_labels(look.kind);
    let [left_trigger, right_trigger] = laid.triggers(drawn);

    for (name, share, trigger) in [
        (left, look.left_trigger, left_trigger),
        (right, look.right_trigger, right_trigger),
    ] {
        let percent = format!("{} %", (share * 100.0).round());
        let (colour, colour_of_the_percent) = if share > IN_SIGHT {
            (on.wear.accent_ink, on.wear.text)
        } else {
            (on.wear.faint, on.wear.faint)
        };

        let ink = Ink::of(colour, on.wear.raised).small().bold();
        let ink_of_the_percent = Ink::of(colour_of_the_percent, on.wear.raised).small();

        let (wide, apart) = (on.measure.width_as(ink.size, true, name), on.of(APART));

        let whole = wide + apart + on.measure.width_as(ink.size, false, &percent);
        let line = Rect::new(
            trigger.x + (trigger.width - whole) / 2.0,
            laid.above(trigger),
            whole.ceil(),
            on.measure.letters(TextSize::Small).height,
        );

        on.left(line, name, ink);
        on.left(
            Rect::new(line.x + wide + apart, line.y, whole, line.height),
            &percent,
            ink_of_the_percent,
        );
    }
}

fn name_the_bumpers(look: &PadLook, laid: &Laid, drawn: Rect, on: &mut Sketch<'_>) {
    const MOST_BY_ITS_HEIGHT: f32 = 0.5;

    let usual = on.measure.letters(TextSize::Small).capital;

    let shades = Shades::of(on.wear);

    let (left, right) = bumper_labels(look.kind);
    let [left_bumper, right_bumper] = laid.bumpers(drawn);

    for (button, name, bumper) in [
        (GamepadButton::LeftBumper, left, left_bumper),
        (GamepadButton::RightBumper, right, right_bumper),
    ] {
        let is_lit = look.is_lit(button);
        let capital = usual.min(bumper.height * MOST_BY_ITS_HEIGHT);

        let ink = Ink::of(shades.on_a_button(is_lit), shades.of_a_bumper(is_lit))
            .sized(nearest_size(capital, on.measure))
            .bold();

        on.middle(bumper, name, ink);
    }
}

fn nearest_size(capital: f32, measure: &Measure) -> TextSize {
    const SIZES: [TextSize; 7] = [
        TextSize::OfASmallPicture,
        TextSize::OfAPicture,
        TextSize::Small,
        TextSize::Plain,
        TextSize::Heading,
        TextSize::Title,
        TextSize::Large,
    ];

    let away = |size: TextSize| (measure.letters(size).capital - capital).abs();

    SIZES
        .into_iter()
        .min_by(|one, other| away(*one).total_cmp(&away(*other)))
        .unwrap_or_default()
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
}

#[cfg(test)]
mod tests {
    use vde_config::Text;
    use vde_pads::StickState;
    use vde_theme::{Appearance, Theme};
    use vde_toolkit::widgets::Shape;

    use super::*;

    const PLACE: Rect = Rect::new(0.0, 0.0, 700.0, 224.0);
    const SMALL_PLACE: Rect = Rect::new(0.0, 0.0, 278.0, 132.0);
    const KINDS: [Kind; 4] = [Kind::PlayStation, Kind::Xbox, Kind::Nintendo, Kind::Other];

    struct Lit {
        size: Size,
        spots: Vec<(i32, i32)>,
    }

    impl Lit {
        fn middle(&self) -> (f32, f32) {
            let count = self.spots.len() as f32;
            let (x, y) = self.spots.iter().fold((0.0, 0.0), |(x, y), spot| {
                (x + spot.0 as f32, y + spot.1 as f32)
            });

            (x / count, y / count)
        }

        fn rows(&self) -> (i32, i32) {
            let rows = self.spots.iter().map(|(_, y)| *y);

            (rows.clone().min().unwrap(), rows.max().unwrap())
        }
    }

    fn measure() -> Measure {
        Measure::like(1.0, 8.0, 17.0)
    }

    fn wear(appearance: Appearance) -> Wear {
        Wear::of(Theme::of(appearance))
    }

    fn pressed(button: GamepadButton) -> PadState {
        PadState {
            buttons: [button].into(),
            ..PadState::default()
        }
    }

    fn pulled(share: f32) -> PadState {
        PadState {
            right_trigger: TriggerState {
                raw: share,
                calibrated: share,
                ..TriggerState::default()
            },
            ..PadState::default()
        }
    }

    fn pushed(x: f32, y: f32) -> PadState {
        PadState {
            left_stick: StickState {
                calibrated: StickPoint { x, y },
                ..StickState::default()
            },
            ..PadState::default()
        }
    }

    fn look_of(kind: Kind, state: &PadState) -> PadLook {
        PadLook::from_state(kind, kind.face_labels(), state, None, false)
    }

    fn shapes_of(look: &PadLook, place: Rect, kept: &KeptPad, wear: &Wear) -> Vec<Shape> {
        let measure = measure();
        let mut on = Sketch::new(wear, &measure);

        draw_pad(look, place, kept, &mut on);
        on.shapes
    }

    fn picture_of(look: &PadLook, place: Rect, kept: &KeptPad, wear: &Wear) -> Picture {
        shapes_of(look, place, kept, wear)
            .into_iter()
            .find_map(|shape| match shape {
                Shape::Picture { picture, .. } => Some(picture),
                _ => None,
            })
            .unwrap()
    }

    fn words_of(look: &PadLook, place: Rect) -> Vec<String> {
        shapes_of(look, place, &KeptPad::default(), &wear(Appearance::Dark))
            .into_iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn lit_in(look: &PadLook, place: Rect, appearance: Appearance) -> Lit {
        let wear = wear(appearance);

        let laid = look.laid(place, &measure());
        let drawn = look.seen(laid, &wear).drawn();

        let side = laid.size.width.max(laid.size.height).unsigned_abs();
        let pixels = decoded(drawn.as_bytes(), side).unwrap();

        assert_eq!(pixels.size, laid.size);

        let accent = [wear.accent.blue, wear.accent.green, wear.accent.red, 255];
        let wide = pixels.size.width;

        let spots = (0..)
            .zip(pixels.bytes.as_chunks::<4>().0)
            .filter(|(_, pixel)| **pixel == accent)
            .map(|(place, _)| (place % wide, place / wide))
            .collect();

        Lit {
            size: pixels.size,
            spots,
        }
    }

    #[test]
    fn every_button_lights_a_place_of_its_own_on_every_controller() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for kind in KINDS {
                let rest = lit_in(&look_of(kind, &PadState::default()), PLACE, appearance);

                assert!(rest.spots.is_empty(), "{kind:?}");

                let mut places: Vec<(GamepadButton, (f32, f32))> = Vec::new();

                for button in GamepadButton::ALL {
                    let is_a_trigger = matches!(
                        button,
                        GamepadButton::LeftTrigger | GamepadButton::RightTrigger
                    );

                    if !is_drawn(button, kind) && !is_a_trigger {
                        continue;
                    }

                    let lit = lit_in(&look_of(kind, &pressed(button)), PLACE, appearance);

                    assert!(lit.spots.len() > 10, "{kind:?} {button:?}");

                    let (x, y) = lit.middle();

                    for (other, (other_x, other_y)) in &places {
                        assert!(
                            (x - other_x).hypot(y - other_y) > 10.0,
                            "{kind:?}: {button:?} and {other:?}"
                        );
                    }

                    places.push((button, (x, y)));
                }

                assert!(places.len() >= 18, "{kind:?}");
            }
        }
    }

    #[test]
    fn a_pulled_trigger_fills_from_below_as_far_as_it_is_pulled() {
        for kind in KINDS {
            let (top, bottom) =
                lit_in(&look_of(kind, &pulled(1.0)), PLACE, Appearance::Dark).rows();

            for share in [0.1, 0.25, 0.6, 0.9] {
                let lit = lit_in(&look_of(kind, &pulled(share)), PLACE, Appearance::Dark);
                let (from, to) = lit.rows();

                let filled = (to - from) as f32 / (bottom - top) as f32;

                assert_eq!(to, bottom, "{kind:?} {share}");
                assert!((filled - share).abs() < 0.04, "{kind:?} {share}: {filled}");
                assert!(lit.middle().0 > lit.size.width as f32 / 2.0);
            }
        }
    }

    #[test]
    fn a_trigger_that_is_only_a_button_or_is_being_set_is_full() {
        let whole = lit_in(
            &look_of(Kind::Nintendo, &pulled(1.0)),
            PLACE,
            Appearance::Dark,
        );
        let as_a_button = lit_in(
            &look_of(Kind::Nintendo, &pressed(GamepadButton::RightTrigger)),
            PLACE,
            Appearance::Dark,
        );
        let marked = PadLook::from_state(
            Kind::Nintendo,
            Kind::Nintendo.face_labels(),
            &PadState::default(),
            Some(GamepadButton::RightTrigger),
            false,
        );

        assert_eq!(as_a_button.spots, whole.spots);
        assert_eq!(lit_in(&marked, PLACE, Appearance::Dark).spots, whole.spots);

        let barely = PadState {
            buttons: [GamepadButton::RightTrigger].into(),
            ..pulled(0.1)
        };
        let barely = lit_in(
            &look_of(Kind::PlayStation, &barely),
            PLACE,
            Appearance::Dark,
        );

        assert!(barely.spots.len() < whole.spots.len() / 4);
    }

    #[test]
    fn a_stick_goes_five_units_the_way_it_is_pushed_and_no_farther_in_a_corner() {
        for kind in KINDS {
            let laid = look_of(kind, &PadState::default()).laid(PLACE, &measure());
            let still = lit_in(
                &look_of(kind, &pressed(GamepadButton::LeftStick)),
                PLACE,
                Appearance::Dark,
            )
            .middle();
            let moved = |x: f32, y: f32| {
                let state = PadState {
                    buttons: [GamepadButton::LeftStick].into(),
                    ..pushed(x, y)
                };
                let lit = lit_in(&look_of(kind, &state), PLACE, Appearance::Dark).middle();

                (lit.0 - still.0, lit.1 - still.1)
            };
            let farthest = 5.0 * laid.scale;

            for (pushed, wanted) in [
                ((1.0, 0.0), (farthest, 0.0)),
                ((-0.5, 0.0), (-farthest / 2.0, 0.0)),
                ((0.0, 1.0), (0.0, farthest)),
                (
                    (1.0, -1.0),
                    (farthest / 2.0_f32.sqrt(), -farthest / 2.0_f32.sqrt()),
                ),
            ] {
                let went = moved(pushed.0, pushed.1);

                assert!(
                    (went.0 - wanted.0).hypot(went.1 - wanted.1) < 0.5,
                    "{kind:?} {pushed:?}: {went:?}, not {wanted:?}"
                );
            }
        }
    }

    #[test]
    fn a_new_picture_is_made_only_when_something_in_it_changes() {
        let (dark, light) = (wear(Appearance::Dark), wear(Appearance::Light));
        let kept = KeptPad::default();
        let drawn = |state: &PadState, wear: &Wear| {
            picture_of(&look_of(Kind::Xbox, state), PLACE, &kept, wear)
        };

        let rest = drawn(&PadState::default(), &dark);

        for unseen in [
            PadState::default(),
            pressed(GamepadButton::Paddle1),
            pressed(GamepadButton::Touchpad),
            pushed(0.004, -0.004),
            pulled(0.005),
        ] {
            assert_eq!(drawn(&unseen, &dark), rest, "{unseen:?}");
        }

        for seen in [
            pressed(GamepadButton::South),
            pushed(0.1, 0.0),
            pulled(0.1),
            pulled(0.12),
        ] {
            let before = drawn(&PadState::default(), &dark);

            assert_ne!(drawn(&seen, &dark), before, "{seen:?}");
        }

        let before = drawn(&PadState::default(), &dark);

        assert_ne!(drawn(&PadState::default(), &light), before);
    }

    #[test]
    fn the_names_and_letters_are_those_of_the_controller() {
        for (kind, letters, names) in [
            (
                Kind::PlayStation,
                "",
                ["L2", "0 %", "R2", "60 %", "L1", "R1"],
            ),
            (Kind::Xbox, "YBAX", ["LT", "0 %", "RT", "60 %", "LB", "RB"]),
            (
                Kind::Nintendo,
                "XABY",
                ["ZL", "0 %", "ZR", "60 %", "L", "R"],
            ),
            (Kind::Other, "NESW", ["LT", "0 %", "RT", "60 %", "LB", "RB"]),
        ] {
            let look = look_of(kind, &pulled(0.6));
            let small = PadLook {
                is_small: true,
                ..look.clone()
            };
            let letters: Vec<String> = letters.chars().map(String::from).collect();
            let names = names.map(str::to_owned);

            assert_eq!(words_of(&look, PLACE), [&letters[..], &names].concat());
            assert_eq!(words_of(&small, SMALL_PLACE), letters);
        }
    }

    #[test]
    fn a_controller_and_its_names_stay_within_any_place_they_are_given() {
        for kind in KINDS {
            for (is_small, wide, tall) in [
                (false, 700.0, 224.0),
                (false, 440.0, 160.0),
                (false, 340.0, 160.0),
                (true, 278.0, 132.0),
                (true, 200.0, 132.0),
            ] {
                let place = Rect::new(7.0, 9.0, wide, tall);
                let look = PadLook {
                    is_small,
                    ..look_of(kind, &pulled(1.0))
                };

                let drawn = look.laid(place, &measure()).within(place);

                assert!(drawn.x >= place.x - 1.0, "{kind:?} {wide}");
                assert!(drawn.y >= place.y - 1.0, "{kind:?} {tall}");
                assert!(drawn.right() <= place.right() + 1.0, "{kind:?} {wide}");
                assert!(drawn.bottom() <= place.bottom() + 1.0, "{kind:?} {tall}");

                let wear = wear(Appearance::Dark);

                for shape in shapes_of(&look, place, &KeptPad::default(), &wear) {
                    let Shape::Text {
                        x,
                        text,
                        size,
                        is_bold,
                        ..
                    } = shape
                    else {
                        continue;
                    };

                    let right = x + measure().width_as(size, is_bold, &text);

                    assert!(x >= place.x - 1.0, "{kind:?} {wide}: {text:?}");
                    assert!(right <= place.right() + 1.0, "{kind:?} {wide}: {text:?}");
                }
            }
        }
    }

    #[test]
    fn letters_fit_on_their_buttons_however_large_the_text_is() {
        for text in [1.0, 1.5, Text::LARGEST as f32] {
            let measure = Measure::like(1.0, 8.0 * text, 17.0 * text);

            for face in [16.0, 21.0, 27.0] {
                let size = nearest_size(face * CAPITAL_BY_A_FACE, &measure);

                assert!(
                    measure.letters(size).capital <= face * 0.7,
                    "{text} {face}: {size:?}"
                );
            }
        }
    }

    #[test]
    fn a_place_too_small_for_a_controller_is_left_empty() {
        let look = look_of(Kind::Xbox, &PadState::default());

        for place in [
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(0.0, 0.0, 30.0, 224.0),
            Rect::new(0.0, 0.0, 700.0, 1.0),
        ] {
            let shapes = shapes_of(&look, place, &KeptPad::default(), &wear(Appearance::Dark));

            assert!(
                !shapes
                    .iter()
                    .any(|shape| matches!(shape, Shape::Picture { .. })),
                "{place:?}"
            );
        }
    }
}
