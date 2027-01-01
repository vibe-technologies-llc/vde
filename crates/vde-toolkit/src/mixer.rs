use std::{cell::RefCell, rc::Rc};

use vde_core::{Picture, Pixels, Rgb, Size};
use vde_widgets::{Rect, Sketch};
use vde_words::numbers;

use crate::{
    element::{Drawn, Element, Pad, Stroke, Turned, Typing},
    words,
};

const WHITE: Rgb = Rgb::new(255, 255, 255);
const BLACK: Rgb = Rgb::new(0, 0, 0);
const LAST_HUE: f32 = 0.999;
const FIELD_RADIUS: f32 = 9.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mixing {
    pub hue: f32,
    pub strong: f32,
    pub bright: f32,
}

#[derive(Clone, Default)]
struct Painted(Rc<RefCell<Option<(Size, f32, Picture)>>>);

#[derive(Default)]
pub struct Mixer {
    mixing: Mixing,
    typed: Option<String>,
    field: Painted,
    rainbow: Painted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerPart {
    Field,
    Rainbow,
}

impl From<Mixing> for Rgb {
    fn from(
        Mixing {
            hue,
            strong,
            bright,
        }: Mixing,
    ) -> Self {
        let part = |place: f32| {
            let along = (place + hue * 6.0).rem_euclid(6.0);
            let share = (along - 3.0).abs() - 1.0;
            let whole = 1.0 + (share.clamp(0.0, 1.0) - 1.0) * strong;

            (whole * bright * 255.0).round() as u8
        };

        Self::new(part(0.0), part(4.0), part(2.0))
    }
}

impl From<Rgb> for Mixing {
    fn from(colour: Rgb) -> Self {
        let [red, green, blue] =
            [colour.red, colour.green, colour.blue].map(|part| f32::from(part) / 255.0);

        let bright = red.max(green).max(blue);
        let apart = bright - red.min(green).min(blue);

        let hue = if apart == 0.0 {
            0.0
        } else if bright == red {
            (green - blue) / apart
        } else if bright == green {
            (blue - red) / apart + 2.0
        } else {
            (red - green) / apart + 4.0
        };

        Self {
            hue: (hue / 6.0).rem_euclid(1.0),
            strong: if bright == 0.0 { 0.0 } else { apart / bright },
            bright,
        }
    }
}

impl Painted {
    fn of(&self, within: Rect, radius: f32, hue: f32, colour: impl Fn(f32, f32) -> Rgb) -> Picture {
        let size = Size {
            width: (within.width as i32).max(1),
            height: (within.height as i32).max(1),
        };
        let mut kept = self.0.borrow_mut();

        if let Some((known, of, picture)) = &*kept
            && *known == size
            && of.to_bits() == hue.to_bits()
        {
            return picture.clone();
        }

        let mut bytes =
            Vec::with_capacity(size.width as usize * size.height as usize * Pixels::BYTES_OF_ONE);
        let share = |at: i32, of: i32| at as f32 / (of - 1).max(1) as f32;

        for y in 0..size.height {
            for x in 0..size.width {
                let Rgb { red, green, blue } = colour(share(x, size.width), share(y, size.height));

                let covered = covered_by_a_rounded_rect((x, y), size, radius);
                let shown = |part: u8| (f32::from(part) * covered).round() as u8;

                bytes.extend([blue, green, red, u8::MAX].map(shown));
            }
        }

        let picture = Picture::from(Pixels { size, bytes });

        *kept = Some((size, hue, picture.clone()));
        picture
    }
}

impl Mixer {
    pub fn open(&mut self, colour: Rgb) {
        self.take(colour);
        self.typed = None;
    }

    pub fn colour(&self) -> Rgb {
        self.mixing.into()
    }

    pub const fn mixing(&self) -> Mixing {
        self.mixing
    }

    fn take(&mut self, colour: Rgb) {
        let hue = self.mixing.hue;

        self.mixing = colour.into();

        if self.mixing.strong == 0.0 {
            self.mixing.hue = hue;
        }
    }

    pub fn stroke(&mut self, part: MixerPart, stroke: Stroke) -> bool {
        let (Stroke::Begins { across, down } | Stroke::Goes { across, down }) = stroke else {
            return false;
        };

        let (across, down) = (across.clamp(0.0, 1.0), down.clamp(0.0, 1.0));

        match part {
            MixerPart::Rainbow => self.mixing.hue = across * LAST_HUE,

            MixerPart::Field => {
                self.mixing.strong = across;
                self.mixing.bright = 1.0 - down;
            }
        }

        self.typed = None;
        true
    }

    pub fn write(&mut self, text: String) -> bool {
        let whole = format!("#{}", text.trim().trim_start_matches('#'));
        let written = whole.parse::<Rgb>();
        let is_whole = written.is_ok();

        if let Ok(colour) = written {
            self.take(colour);
        }

        self.typed = Some(text);
        is_whole
    }

    pub fn view<M: Clone + 'static>(
        &self,
        key: &str,
        example: &str,
        stroked: Turned<M, (MixerPart, Stroke)>,
        typed: impl Fn(String) -> M + 'static,
    ) -> Element<M> {
        const FIELD: f32 = 190.0;
        const RAINBOW: f32 = 22.0;
        const SWATCH: f32 = 28.0;

        let mixing = self.mixing;
        let (field_painted, rainbow_painted) = (self.field.clone(), self.rainbow.clone());
        let text = self
            .typed
            .clone()
            .unwrap_or_else(|| self.colour().to_string());
        let share = |part: f32| numbers().whole((part * 100.0).round() as u64);
        let of_a_part = |part: MixerPart| {
            let stroked = Rc::clone(&stroked);

            Rc::new(move |stroke| stroked((part, stroke))) as Turned<M, Stroke>
        };

        let field = Element::Pad(Pad {
            name: words::colour().to_owned(),
            told: words::strength_and_brightness(share(mixing.bright), share(mixing.strong)),
            at: (mixing.strong, 1.0 - mixing.bright),
            is_a_line: false,
            tall: FIELD,
            radius: FIELD_RADIUS,
            draw: Rc::new(move |within, on| draw_the_field(mixing, &field_painted, within, on)),
            said: of_a_part(MixerPart::Field),
        });
        let rainbow = Element::Pad(Pad {
            name: words::hue().to_owned(),
            told: numbers().whole((mixing.hue * 360.0).round() as u64),
            at: (mixing.hue / LAST_HUE, 0.5),
            is_a_line: true,
            tall: RAINBOW,
            radius: RAINBOW / 2.0,
            draw: Rc::new(move |within, on| draw_the_rainbow(mixing, &rainbow_painted, within, on)),
            said: of_a_part(MixerPart::Rainbow),
        });
        let swatch = Element::Drawn(Drawn {
            wide: Some(SWATCH),
            tall: SWATCH,
            draw: Rc::new(move |within, on| {
                on.fill(within, mixing.into(), within.width / 2.0);
            }),
        });
        let written = Element::Typing(Typing {
            key: key.to_owned(),
            text,
            unless_typed: example.to_owned(),
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(typed),
            entered: None,
        });

        Element::column(vec![field, rainbow, Element::row(vec![swatch, written])])
    }
}

fn draw_the_field(mixing: Mixing, painted: &Painted, within: Rect, on: &mut Sketch<'_>) {
    let picture = painted.of(within, on.of(FIELD_RADIUS), mixing.hue, |across, down| {
        Mixing {
            strong: across,
            bright: 1.0 - down,
            ..mixing
        }
        .into()
    });

    on.picture(within, &picture);
    draw_a_handle(
        (
            within.x + within.width * mixing.strong,
            within.y + within.height * (1.0 - mixing.bright),
        ),
        mixing.into(),
        on,
    );
}

fn draw_the_rainbow(mixing: Mixing, painted: &Painted, within: Rect, on: &mut Sketch<'_>) {
    const TALL: f32 = 12.0;

    let tall = on.of(TALL);
    let track = within.centered(within.width, tall);
    let lively = |hue| Mixing {
        hue,
        strong: 1.0,
        bright: 1.0,
    };

    let picture = painted.of(track, tall / 2.0, 0.0, |across, _| lively(across).into());

    on.picture(track, &picture);
    draw_a_handle(
        (
            track.x + track.width * mixing.hue,
            track.y + track.height / 2.0,
        ),
        lively(mixing.hue).into(),
        on,
    );
}

fn covered_by_a_rounded_rect((x, y): (i32, i32), size: Size, radius: f32) -> f32 {
    let past = |at: i32, of: i32| {
        let centre = at as f32 + 0.5;

        (radius - centre)
            .max(centre - (of as f32 - radius))
            .max(0.0)
    };

    (radius + 0.5 - past(x, size.width).hypot(past(y, size.height))).clamp(0.0, 1.0)
}

fn draw_a_handle((x, y): (f32, f32), colour: Rgb, on: &mut Sketch<'_>) {
    const SIDE: f32 = 20.0;
    const RING: f32 = 3.0;

    let (side, ring) = (on.of(SIDE), on.of(RING));
    let handle = Rect::new(x - side / 2.0, y - side / 2.0, side, side);
    let shade = handle.inset(-on.thin());

    on.faded(shade, BLACK, 0.35, shade.width / 2.0);
    on.fill(handle, WHITE, side / 2.0);

    let inner = handle.inset(ring);

    on.fill(inner, colour, inner.width / 2.0);
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::{Mixer, MixerPart, Mixing};
    use crate::element::Stroke;

    #[test]
    fn a_colour_comes_back_as_it_was() {
        for text in [
            "#000000", "#ffffff", "#ff0000", "#12ab34", "#c4a7e7", "#0b776c",
        ] {
            let colour: Rgb = text.parse().unwrap();

            assert_eq!(Rgb::from(Mixing::from(colour)).to_string(), text);
        }
    }

    #[test]
    fn a_colour_of_ones_own_is_pointed_at_or_written() {
        let mut mixer = Mixer::default();
        let colour = |text: &str| text.parse::<Rgb>().unwrap();

        mixer.open(colour("#c4a7e7"));

        assert!(mixer.write("12ab34".to_owned()));
        assert_eq!(mixer.colour(), colour("#12ab34"));
        assert!(!mixer.write("#12".to_owned()));
        assert_eq!(mixer.colour(), colour("#12ab34"));

        let to = |across, down| Stroke::Goes { across, down };

        assert!(mixer.stroke(MixerPart::Rainbow, to(0.0, 0.0)));
        assert!(mixer.stroke(MixerPart::Field, to(1.4, -0.2)));
        assert_eq!(mixer.colour(), colour("#ff0000"));
        assert!(!mixer.stroke(MixerPart::Field, Stroke::Ends));
    }

    #[test]
    fn a_grey_keeps_the_hue_that_was_pointed_at() {
        let mut mixer = Mixer::default();

        mixer.stroke(
            MixerPart::Rainbow,
            Stroke::Goes {
                across: 0.5,
                down: 0.0,
            },
        );

        assert!(mixer.write("#808080".to_owned()));
        assert!((mixer.mixing().hue - 0.5).abs() < 0.01);
    }
}
