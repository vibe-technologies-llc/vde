use vde_config::GamepadButton;
use vde_core::{Rgb, Size};
use vde_pads::{FaceGlyph, FaceLabels, Kind, StickPoint};
use vde_theme::{Wear, luminance, mixed};
use vde_toolkit::widgets::Rect;

const AROUND: f32 = 0.6;
const FACE: f32 = 6.2;
const NAMES: f32 = 6.0;
const ARM_HALF: f32 = 4.5;
const ARM_LONG: f32 = 13.0;
const ARM_BEND: f32 = 1.8;
const QUARTERS: f32 = 4.0;
const DPAD: [GamepadButton; 4] = [
    GamepadButton::DpadUp,
    GamepadButton::DpadRight,
    GamepadButton::DpadDown,
    GamepadButton::DpadLeft,
];

const PLAYSTATION: Front = Front {
    wide: 160.0,
    tall: 106.0,
    top: 4.0,
    bends: &[
        [(14.0, 4.0), (26.0, 4.0), (33.0, 3.6)],
        [(38.0, 3.2), (40.0, 0.4), (46.0, 0.2)],
        [(50.0, 0.0), (54.0, 0.2), (58.0, 0.8)],
        [(67.0, 2.0), (71.0, 7.5), (72.6, 16.0)],
        [(75.4, 31.0), (80.0, 55.0), (80.0, 77.0)],
        [(80.0, 96.0), (76.4, 106.0), (66.4, 106.0)],
        [(57.0, 106.0), (52.6, 99.0), (48.6, 90.4)],
        [(43.4, 79.0), (41.0, 69.6), (29.0, 69.0)],
        [(20.0, 68.6), (10.0, 68.6), (0.0, 68.6)],
    ],
    left_stick: (-26.5, 50.6),
    right_stick: (26.5, 50.6),
    dpad: (-53.5, 28.0),
    face: (53.5, 28.0),
    guide: (0.0, 50.6),
    guide_reach: 4.0,
    back: (-36.0, 12.4),
    start: (36.0, 12.4),
    touchpad: Some(
        "M-27.5 6.4H27.5A3.2 3.2 0 0 1 30.7 10L28.6 28.4A4 4 0 0 1 24.6 32H-24.6A4 4 0 0 1 -28.6 28.4L-30.7 10A3.2 3.2 0 0 1 -27.5 6.4Z",
    ),
    share: None,
};

const XBOX: Front = Front {
    wide: 153.0,
    tall: 102.0,
    top: 3.4,
    bends: &[
        [(12.0, 3.4), (22.0, 0.8), (34.0, 0.4)],
        [(40.0, 0.2), (46.0, 0.2), (50.0, 1.0)],
        [(59.6, 2.8), (64.8, 8.0), (67.2, 16.0)],
        [(71.4, 31.0), (76.5, 55.0), (76.5, 76.0)],
        [(76.5, 92.4), (72.4, 102.0), (63.0, 102.0)],
        [(54.6, 102.0), (50.0, 95.4), (45.4, 87.6)],
        [(39.4, 77.4), (35.0, 71.8), (24.0, 71.4)],
        [(16.0, 71.1), (8.0, 71.1), (0.0, 71.1)],
    ],
    left_stick: (-43.5, 30.0),
    right_stick: (20.6, 53.2),
    dpad: (-20.6, 53.2),
    face: (44.0, 30.0),
    guide: (0.0, 14.6),
    guide_reach: 5.6,
    back: (-10.5, 31.0),
    start: (10.5, 31.0),
    touchpad: None,
    share: Some((0.0, 39.6)),
};

type Spot = (f32, f32);

#[derive(Debug, PartialEq)]
struct Front {
    wide: f32,
    tall: f32,
    top: f32,
    bends: &'static [[Spot; 3]],
    left_stick: Spot,
    right_stick: Spot,
    dpad: Spot,
    face: Spot,
    guide: Spot,
    guide_reach: f32,
    back: Spot,
    start: Spot,
    touchpad: Option<&'static str>,
    share: Option<Spot>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shoulder {
    wide: f32,
    from_the_body: f32,
    top: f32,
    trigger: f32,
    between: f32,
    bumper: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Names {
    pub wide: f32,
    pub tall: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    front: &'static Front,
    shoulder: Shoulder,
    pub scale: f32,
    one: f32,
    pub size: Size,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shades {
    body: Rgb,
    well: Rgb,
    button: Rgb,
    cap: Rgb,
    dent: Rgb,
    sign: Rgb,
    lit: Rgb,
    lit_dent: Rgb,
    lit_sign: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pushed {
    quarters: (i16, i16),
    is_pushed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub kind: Kind,
    pub face_labels: FaceLabels,
    pub laid: Laid,
    pub shades: Shades,
    pub lit: Vec<GamepadButton>,
    pub sticks: [Pushed; 2],
    pub pulled: [i32; 2],
}

impl Front {
    const fn of(kind: Kind) -> &'static Self {
        match kind {
            Kind::PlayStation => &PLAYSTATION,
            Kind::Xbox | Kind::Nintendo | Kind::Other => &XBOX,
        }
    }

    fn face_spots(&self) -> [(GamepadButton, Spot); 4] {
        const AWAY: f32 = 11.8;

        let (x, y) = self.face;

        [
            (GamepadButton::North, (x, y - AWAY)),
            (GamepadButton::East, (x + AWAY, y)),
            (GamepadButton::South, (x, y + AWAY)),
            (GamepadButton::West, (x - AWAY, y)),
        ]
    }

    fn outline(&self) -> String {
        let right: Vec<Spot> = self.bends.iter().flatten().copied().collect();
        let back = right
            .iter()
            .rev()
            .skip(1)
            .map(|&(x, y)| (-x, y))
            .chain([(0.0, self.top)]);

        let right: Vec<String> = right.iter().map(|&spot| said(spot)).collect();
        let back: Vec<String> = back.map(said).collect();

        format!(
            "M{}C{}C{}Z",
            said((0.0, self.top)),
            right.join(" "),
            back.join(" ")
        )
    }
}

impl Laid {
    pub fn of(kind: Kind, names: Option<Names>, rect: Rect, one: f32) -> Self {
        let front = Front::of(kind);
        let by_height = rect.height / (front.tall + 2.0 * AROUND);

        let (shoulder, scale) = match names {
            Some(names) => Self::with_names(front, names, (rect.width, by_height), one),

            None => {
                let shoulder = Shoulder {
                    wide: 23.0,
                    from_the_body: 9.0,
                    top: 8.0,
                    trigger: 28.0,
                    between: 3.0,
                    bumper: 10.0,
                };
                let by_width =
                    rect.width / (front.wide + 2.0 * (shoulder.wide + shoulder.from_the_body));

                (shoulder, by_height.min(by_width))
            }
        };

        let wide = front.wide + 2.0 * (shoulder.wide + shoulder.from_the_body);
        let tall = front.tall + 2.0 * AROUND;
        let pixels = |length: f32| (length * scale - 0.01).ceil() as i32;

        Self {
            front,
            shoulder,
            scale,
            one,
            size: Size {
                width: pixels(wide),
                height: pixels(tall),
            },
        }
    }

    fn with_names(
        front: &Front,
        names: Names,
        (width, by_height): (f32, f32),
        one: f32,
    ) -> (Shoulder, f32) {
        const WIDE: f32 = 31.0;
        const BESIDE_THE_BODY: f32 = 30.0;
        const LEAST_BESIDE_THE_BODY: f32 = 16.0;
        const UNDER_THE_TRIGGER: f32 = 6.0;

        let taken = |scale: f32| (front.wide + WIDE) * scale + names.wide.max(WIDE * scale);
        let beside = ((width - taken(by_height)) / 2.0)
            .clamp(LEAST_BESIDE_THE_BODY * one, BESIDE_THE_BODY * one);

        let left = width - 2.0 * beside;
        let scale = by_height
            .min(left / (front.wide + 2.0 * WIDE))
            .min((left - names.wide) / (front.wide + WIDE))
            .max(f32::EPSILON);

        let shoulder = Shoulder {
            wide: WIDE,
            from_the_body: beside / scale,
            top: NAMES + names.tall / scale,
            trigger: 37.0,
            between: UNDER_THE_TRIGGER * one / scale,
            bumper: 13.0,
        };

        (shoulder, scale)
    }

    pub fn within(&self, rect: Rect) -> Rect {
        let (width, height) = (self.size.width as f32, self.size.height as f32);

        Rect::new(
            (rect.x + (rect.width - width) / 2.0).round(),
            (rect.y + (rect.height - height) / 2.0).round(),
            width,
            height,
        )
    }

    pub fn faces(&self, drawn: Rect) -> [(GamepadButton, Rect); 4] {
        self.front.face_spots().map(|(button, (x, y))| {
            (
                button,
                self.placed(Rect::new(x - FACE, y - FACE, 2.0 * FACE, 2.0 * FACE), drawn),
            )
        })
    }

    pub fn triggers(&self, drawn: Rect) -> [Rect; 2] {
        self.on_both_sides(self.shoulder.top, self.shoulder.trigger, drawn)
    }

    pub fn above(&self, trigger: Rect) -> f32 {
        trigger.y - (self.shoulder.top - NAMES) * self.scale
    }

    pub fn bumpers(&self, drawn: Rect) -> [Rect; 2] {
        let top = self.shoulder.top + self.shoulder.trigger + self.shoulder.between;

        self.on_both_sides(top, self.shoulder.bumper, drawn)
    }

    fn on_both_sides(&self, top: f32, tall: f32, drawn: Rect) -> [Rect; 2] {
        let wide = self.shoulder.wide;
        let inner = self.front.wide / 2.0 + self.shoulder.from_the_body;

        [-inner - wide, inner].map(|left| self.placed(Rect::new(left, top, wide, tall), drawn))
    }

    fn placed(&self, part: Rect, drawn: Rect) -> Rect {
        Rect::new(
            drawn.x + drawn.width / 2.0 + part.x * self.scale,
            drawn.y + (part.y + AROUND) * self.scale,
            part.width * self.scale,
            part.height * self.scale,
        )
    }

    pub fn pulled(&self, share: f32) -> i32 {
        const IN_SIGHT: f32 = 0.01;

        if share > IN_SIGHT {
            let tall = self.shoulder.trigger * self.scale;

            (share.min(1.0) * tall).round().max(1.0) as i32
        } else {
            0
        }
    }

    pub fn pushed(&self, stick: StickPoint) -> Pushed {
        const FARTHEST: f32 = 5.0;
        const IN_SIGHT: f32 = 0.05;

        let away = stick.x.hypot(stick.y);
        let within = FARTHEST * self.scale * QUARTERS / away.max(1.0);
        let quarters = |along: f32| (along * within).round() as i16;

        Pushed {
            quarters: (quarters(stick.x), quarters(stick.y)),
            is_pushed: away > IN_SIGHT,
        }
    }

    fn pixels(&self, length: f32) -> f32 {
        length * self.one / self.scale
    }
}

impl Shades {
    pub fn of(wear: &Wear) -> Self {
        let over = |share: f32| mixed(wear.raised, wear.text, share);
        let toward_text = |share: f32| mixed(wear.ground, wear.text, share);
        let is_dark = luminance(wear.text) > luminance(wear.ground);

        let rest = if is_dark {
            [
                over(0.17),
                toward_text(0.02),
                toward_text(0.055),
                over(0.38),
                over(0.28),
            ]
        } else {
            [
                wear.ground,
                toward_text(0.17),
                toward_text(0.13),
                toward_text(0.46),
                toward_text(0.54),
            ]
        };
        let [body, well, button, cap, dent] = rest;

        Self {
            body,
            well,
            button,
            cap,
            dent,
            sign: wear.text,
            lit: wear.accent,
            lit_dent: mixed(wear.accent, wear.on_accent, 0.26),
            lit_sign: wear.on_accent,
        }
    }

    pub const fn of_a_button(&self, is_lit: bool) -> Rgb {
        if is_lit { self.lit } else { self.button }
    }

    pub const fn of_a_bumper(&self, is_lit: bool) -> Rgb {
        if is_lit { self.lit } else { self.body }
    }

    pub const fn on_a_button(&self, is_lit: bool) -> Rgb {
        if is_lit { self.lit_sign } else { self.sign }
    }
}

impl Seen {
    pub fn drawn(&self) -> String {
        let Size { width, height } = self.laid.size;

        let (wide, tall) = (
            width as f32 / self.laid.scale,
            height as f32 / self.laid.scale,
        );
        let parts = [
            self.body(),
            self.dpad(),
            self.faces(),
            self.sticks(),
            self.small_ones(),
            self.shoulders(),
        ];

        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{:.4} {:.4} {wide:.4} {tall:.4}">{}</svg>"#,
            -wide / 2.0,
            -AROUND,
            parts.concat()
        )
    }

    fn is_lit(&self, button: GamepadButton) -> bool {
        self.lit.contains(&button)
    }

    fn body(&self) -> String {
        let front = self.laid.front;
        let touchpad = front.touchpad.map(|outline| {
            path(
                outline,
                self.shades
                    .of_a_button(self.is_lit(GamepadButton::Touchpad)),
            )
        });

        path(&front.outline(), self.shades.body) + &touchpad.unwrap_or_default()
    }

    fn dpad(&self) -> String {
        let at = self.laid.front.dpad;

        if self.kind == Kind::PlayStation {
            return DPAD
                .map(|button| {
                    path(
                        &plate(at, button),
                        self.shades.of_a_button(self.is_lit(button)),
                    )
                })
                .concat();
        }

        let arms = DPAD
            .into_iter()
            .filter(|&button| self.is_lit(button))
            .map(|button| path(&arm(at, button), self.shades.lit));

        path(&cross(at), self.shades.button) + &arms.collect::<String>()
    }

    fn faces(&self) -> String {
        self.laid
            .front
            .face_spots()
            .map(|(button, at)| {
                let is_lit = self.is_lit(button);

                let glyph = match button {
                    GamepadButton::North => self.face_labels.north,
                    GamepadButton::East => self.face_labels.east,
                    GamepadButton::West => self.face_labels.west,
                    _ => self.face_labels.south,
                };
                let pen = self.pen(self.shades.on_a_button(is_lit), 1.5);

                circle(at, FACE, self.shades.of_a_button(is_lit))
                    + &sign(glyph, at, &pen).unwrap_or_default()
            })
            .concat()
    }

    fn sticks(&self) -> String {
        const WELL: f32 = 14.0;
        const CAP: f32 = 10.0;
        const DENT: f32 = 7.0;

        let front = self.laid.front;
        let shades = &self.shades;

        [
            (front.left_stick, self.sticks[0], GamepadButton::LeftStick),
            (front.right_stick, self.sticks[1], GamepadButton::RightStick),
        ]
        .map(|((x, y), pushed, button)| {
            let (right, down) = pushed.quarters;

            let units = |quarters: i16| f32::from(quarters) / QUARTERS / self.laid.scale;
            let here = (x + units(right), y + units(down));

            let (cap, dent) = if self.is_lit(button) {
                (shades.lit, shades.lit)
            } else if pushed.is_pushed {
                (shades.lit, shades.lit_dent)
            } else {
                (shades.cap, shades.dent)
            };

            [
                circle((x, y), WELL, shades.well),
                circle(here, CAP, cap),
                circle(here, DENT, dent),
            ]
            .concat()
        })
        .concat()
    }

    fn small_ones(&self) -> String {
        let front = self.laid.front;
        let fill = |button: GamepadButton| self.shades.of_a_button(self.is_lit(button));

        let guide = circle(front.guide, front.guide_reach, fill(GamepadButton::Guide));

        let beside = [
            (GamepadButton::Back, front.back),
            (GamepadButton::Start, front.start),
        ]
        .map(|(button, at)| {
            if self.kind == Kind::PlayStation {
                return pill(at, (3.4, 7.2), fill(button));
            }

            let pen = self.pen(self.shades.on_a_button(self.is_lit(button)), 1.0);

            circle(at, 3.9, fill(button)) + &line(&small_sign(self.kind, button, at), &pen)
        })
        .concat();

        let share = front
            .share
            .map(|at| pill(at, (6.6, 3.8), fill(GamepadButton::Share)));

        guide + &beside + &share.unwrap_or_default()
    }

    fn shoulders(&self) -> String {
        let Shoulder {
            from_the_body,
            top,
            trigger: tall,
            ..
        } = self.laid.shoulder;
        let away = self.laid.front.wide / 2.0 + from_the_body;

        let (trigger, bumper) = (trigger(self.laid.shoulder), bumper(self.laid.shoulder));

        [
            (-1.0, self.pulled[0], GamepadButton::LeftBumper),
            (1.0, self.pulled[1], GamepadButton::RightBumper),
        ]
        .map(|(side, pulled, button)| {
            let edge = tall - pulled as f32 / self.laid.scale;
            let filled = match pulled {
                0 => path(&trigger, self.shades.body),
                _ if edge <= 0.5 / self.laid.scale => path(&trigger, self.shades.lit),
                _ => self.partly_filled(&trigger, edge, side),
            };
            let bumper = path(&bumper, self.shades.of_a_bumper(self.is_lit(button)));

            format!(
                r#"<g transform="translate({:.3} {top:.3}) scale({side} 1)">{filled}{bumper}</g>"#,
                side * away
            )
        })
        .concat()
    }

    fn partly_filled(&self, trigger: &str, edge: f32, side: f32) -> String {
        let Shades { body, lit, .. } = self.shades;

        let tall = self.laid.shoulder.trigger;
        let soft = 0.5 / self.laid.scale;

        let (above, below) = ((edge - soft) / tall, (edge + soft) / tall);

        format!(
            r##"<linearGradient id="pulled{side}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="{tall}"><stop offset="{above:.5}" stop-color="{body}"/><stop offset="{below:.5}" stop-color="{lit}"/></linearGradient><path d="{trigger}" fill="url(#pulled{side})"/>"##
        )
    }

    fn pen(&self, colour: Rgb, thick: f32) -> String {
        format!(
            r#"fill="none" stroke="{colour}" stroke-width="{:.3}" stroke-linejoin="round" stroke-linecap="round""#,
            self.laid.pixels(thick)
        )
    }
}

fn said((x, y): Spot) -> String {
    format!("{x:.3} {y:.3}")
}

fn path(outline: &str, fill: Rgb) -> String {
    format!(r#"<path d="{outline}" fill="{fill}"/>"#)
}

fn line(outline: &str, pen: &str) -> String {
    format!(r#"<path d="{outline}" {pen}/>"#)
}

fn circle((x, y): Spot, reach: f32, fill: Rgb) -> String {
    format!(r#"<circle cx="{x:.3}" cy="{y:.3}" r="{reach}" fill="{fill}"/>"#)
}

fn pill((x, y): Spot, (wide, tall): (f32, f32), fill: Rgb) -> String {
    format!(
        r#"<rect x="{:.3}" y="{:.3}" width="{wide}" height="{tall}" rx="{:.3}" fill="{fill}"/>"#,
        x - wide / 2.0,
        y - tall / 2.0,
        wide.min(tall) / 2.0
    )
}

fn sign(glyph: FaceGlyph, (x, y): Spot, pen: &str) -> Option<String> {
    let by = |share: f32| FACE * share;

    let drawn = match glyph {
        FaceGlyph::Circle => format!(
            r#"<circle cx="{x:.3}" cy="{y:.3}" r="{:.3}" {pen}/>"#,
            by(0.47)
        ),

        FaceGlyph::Square => format!(
            r#"<rect x="{:.3}" y="{:.3}" width="{side:.3}" height="{side:.3}" rx="{:.3}" {pen}/>"#,
            x - by(0.41),
            y - by(0.41),
            by(0.06),
            side = by(0.82)
        ),

        FaceGlyph::Cross => line(
            &format!(
                "M{}l{side:.3} {side:.3}m0 -{side:.3}l-{side:.3} {side:.3}",
                said((x - by(0.4), y - by(0.4))),
                side = by(0.8)
            ),
            pen,
        ),

        FaceGlyph::Triangle => line(
            &format!(
                "M{}L{}H{:.3}Z",
                said((x, y - by(0.54))),
                said((x + by(0.52), y + by(0.36))),
                x - by(0.52)
            ),
            pen,
        ),

        FaceGlyph::A
        | FaceGlyph::B
        | FaceGlyph::X
        | FaceGlyph::Y
        | FaceGlyph::South
        | FaceGlyph::East
        | FaceGlyph::North
        | FaceGlyph::West => return None,
    };

    Some(drawn)
}

fn small_sign(kind: Kind, button: GamepadButton, (x, y): Spot) -> String {
    match (kind, button) {
        (Kind::Nintendo, GamepadButton::Back) => format!("M{}h3.6", said((x - 1.8, y))),

        (Kind::Nintendo, _) => format!("M{}h3.6m-1.8 -1.8v3.6", said((x - 1.8, y))),

        (_, GamepadButton::Back) => format!(
            "M{}H{:.3}V{:.3}H{:.3}V{:.3}M{}H{:.3}V{:.3}H{:.3}Z",
            said((x - 0.5, y + 1.6)),
            x - 1.7,
            y - 1.7,
            x + 0.9,
            y - 0.8,
            said((x - 0.5, y - 0.6)),
            x + 1.8,
            y + 1.7,
            x - 0.5
        ),

        _ => format!(
            "M{}h3.6m-3.6 1.5h3.6m-3.6 1.5h3.6",
            said((x - 1.8, y - 1.5))
        ),
    }
}

fn toward((x, y): Spot, other: Spot, length: f32) -> Spot {
    let (right, down) = (other.0 - x, other.1 - y);

    let share = length / right.hypot(down);

    (x + right * share, y + down * share)
}

fn rounded<const N: usize>(corners: [(Spot, f32); N], placed: impl Fn(Spot) -> Spot) -> String {
    let sides = (0..N).map(|place| {
        let (corner, bend) = corners[place];
        let (before, _) = corners[(place + N - 1) % N];
        let (after, _) = corners[(place + 1) % N];

        format!(
            "{}{}Q{} {}",
            if place == 0 { 'M' } else { 'L' },
            said(placed(toward(corner, before, bend))),
            said(placed(corner)),
            said(placed(toward(corner, after, bend)))
        )
    });

    sides.collect::<String>() + "Z"
}

fn turned((x, y): Spot, button: GamepadButton, at: Spot) -> Spot {
    let (right, down) = match button {
        GamepadButton::DpadLeft => (-y, x),
        GamepadButton::DpadUp => (-x, -y),
        GamepadButton::DpadRight => (y, -x),
        _ => (x, y),
    };

    (at.0 + right, at.1 + down)
}

fn plate(at: Spot, button: GamepadButton) -> String {
    const NEAR: f32 = 2.6;
    const HALF: f32 = 4.6;
    const FAR: f32 = 15.6;
    const BEND: f32 = 1.6;

    let corners = [
        (0.0, NEAR),
        (HALF, NEAR + HALF),
        (HALF, FAR),
        (-HALF, FAR),
        (-HALF, NEAR + HALF),
    ];

    rounded(corners.map(|corner| (corner, BEND)), |spot| {
        turned(spot, button, at)
    })
}

fn cross(at: Spot) -> String {
    const INNER: f32 = ARM_BEND / 2.0;

    let (half, long) = (ARM_HALF, ARM_LONG);

    let corners = [
        ((half, -long), ARM_BEND),
        ((half, -half), INNER),
        ((long, -half), ARM_BEND),
        ((long, half), ARM_BEND),
        ((half, half), INNER),
        ((half, long), ARM_BEND),
        ((-half, long), ARM_BEND),
        ((-half, half), INNER),
        ((-long, half), ARM_BEND),
        ((-long, -half), ARM_BEND),
        ((-half, -half), INNER),
        ((-half, -long), ARM_BEND),
    ];

    rounded(corners, |(x, y)| (at.0 + x, at.1 + y))
}

fn arm(at: Spot, button: GamepadButton) -> String {
    let (half, long, bend) = (ARM_HALF, ARM_LONG, ARM_BEND);
    let to = |x: f32, y: f32| said(turned((x, y), button, at));

    format!(
        "M{}L{}L{}Q{} {}L{}Q{} {}L{}Z",
        to(0.0, 0.0),
        to(half, half),
        to(half, long - bend),
        to(half, long),
        to(half - bend, long),
        to(bend - half, long),
        to(-half, long),
        to(-half, long - bend),
        to(-half, half)
    )
}

fn trigger(shoulder: Shoulder) -> String {
    let Shoulder {
        wide,
        trigger: tall,
        ..
    } = shoulder;

    let to = |across: f32, down: f32| said((wide * across, tall * down));

    format!(
        "M0 {low:.3}V{:.3}C{} {} {}H{:.3}C{} {} {}C{} {} {}Q{} {}H3A3 3 0 0 1 0 {low:.3}Z",
        tall * 0.2,
        to(0.0, 0.07),
        to(0.08, 0.0),
        to(0.24, 0.0),
        wide * 0.5,
        to(0.74, 0.0),
        to(0.83, 0.13),
        to(0.88, 0.32),
        to(0.93, 0.54),
        to(0.96, 0.74),
        said((wide - 0.1, tall - 3.4)),
        to(1.0, 1.0),
        said((wide - 3.2, tall)),
        low = tall - 3.0
    )
}

fn bumper(shoulder: Shoulder) -> String {
    let Shoulder {
        wide,
        trigger,
        between,
        bumper: tall,
        ..
    } = shoulder;

    let top = trigger + between;
    let bottom = top + tall;
    let bend = tall * 0.62;

    format!(
        "M3 {top:.3}H{:.3}Q{} {}V{:.3}A{bend:.3} {bend:.3} 0 0 1 {}H3A3 3 0 0 1 0 {:.3}V{:.3}A3 3 0 0 1 3 {top:.3}Z",
        wide - 3.0,
        said((wide, top)),
        said((wide, top + 3.0)),
        bottom - bend,
        said((wide - bend, bottom)),
        bottom - 3.0,
        top + 3.0
    )
}
