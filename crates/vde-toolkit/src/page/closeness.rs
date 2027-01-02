use vde_widgets::{Icon, Ink, Measure, Number, Rect, Size, named};
use vde_words::numbers;

use super::{Deed, Easel, Pen};
use crate::{
    element::{Closeness, Nearness},
    heard::Label,
    words,
};

pub const FITTED: f32 = 0.3;
pub const PIXEL_BY_PIXEL: f32 = 0.64;
const SIGN: f32 = 16.0;
const CARET: f32 = 10.0;
const SIDE: f32 = 30.0;
const TALL: f32 = 28.0;
const TRACK: f32 = 112.0;
const APART: f32 = 6.0;
const ROOM_FOR_THE_WORD: f32 = 74.0;
const BESIDE_THE_WORD: f32 = 8.0;
const BEFORE_THE_CARET: f32 = 7.0;
const ROUND: f32 = 7.0;

pub fn wide_of_a_closeness<M>(closeness: &Closeness<M>, measure: &Measure) -> f32 {
    let word = measure
        .of(ROOM_FOR_THE_WORD)
        .max(measure.width_of(&words::percent(numbers().whole(800))) + around_the_word(measure));

    if closeness.is_small {
        measure.of(SIDE) + word
    } else {
        measure.of(2.0 * SIDE + TRACK + 3.0 * APART) + word
    }
}

fn around_the_word(measure: &Measure) -> f32 {
    measure.of(2.0 * BESIDE_THE_WORD + BEFORE_THE_CARET + CARET)
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_closeness(&mut self, closeness: &Closeness<M>, rect: Rect, who: u64) {
        let easel = self
            .easels
            .iter()
            .find(|(_, easel)| easel.key == closeness.canvas)
            .map(|(_, easel)| easel.clone());
        let nearness = match &easel {
            _ if closeness.is_out => Nearness::Out,
            Some(easel) => easel.nearness(),
            None => Nearness::Fitted,
        };
        let along = self.where_the_knob_is(closeness, easel.as_ref());
        let side = self.on.of(SIDE).round();
        let tall = self.on.of(TALL).max(self.on.measure.plain.height).round();
        let row = rect.centered(rect.width, tall);

        let out = Rect { width: side, ..row };

        let back = (closeness.slid)(f64::from(FITTED));
        let leaves = if closeness.is_out {
            back
        } else {
            closeness.leaves.clone()
        };

        self.draw_an_end_of_a_closeness(
            (named((who, "out")), out),
            (Icon::Grid, closeness.out_told.clone()),
            closeness.is_out,
            leaves,
        );

        if !closeness.is_small {
            let apart = self.on.of(APART).round();
            let track = Rect {
                x: out.right() + apart,
                width: self.on.of(TRACK).round(),
                ..row
            };

            let whole = Rect {
                x: track.right() + apart,
                ..out
            };
            let actual = easel
                .as_ref()
                .map_or(PIXEL_BY_PIXEL, Easel::stop_of_the_pixels);

            self.draw_the_track_of_a_closeness(
                closeness,
                (track, along),
                easel.as_ref().is_none_or(Easel::is_smaller_when_fitted),
                named((who, "track")),
            );
            self.draw_an_end_of_a_closeness(
                (named((who, "whole")), whole),
                (Icon::Image, closeness.whole_told.clone()),
                false,
                (closeness.slid)(f64::from(actual)),
            );
        }

        self.draw_the_word_of_a_closeness(closeness, nearness, row, named((who, "word")));
    }

    fn where_the_knob_is(&self, closeness: &Closeness<M>, easel: Option<&Easel>) -> f32 {
        let flown = self.look.flight.map(|flying| flying.share);

        match (closeness.is_out, easel) {
            (true, _) => flown.map_or(0.0, |share| FITTED * (1.0 - share)),
            (false, Some(easel)) => easel.along() * flown.unwrap_or(1.0),
            (false, None) => FITTED,
        }
    }

    fn draw_an_end_of_a_closeness(
        &mut self,
        (who, rect): (u64, Rect),
        (icon, told): (Icon, String),
        is_chosen: bool,
        means: M,
    ) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let (rest, ink) = if is_chosen {
            (self.chosen_colour(), wear.accent_ink)
        } else {
            (self.behind, wear.text)
        };

        if is_chosen {
            self.on.fill(rect, rest, radius);
        }

        let behind = self.light(who, rect, (rest, wear.lifted), radius, true);

        self.on.icon_within(rect, SIGN, icon, ink, behind);
        self.ring(who, rect);
        self.call(who, || Label::named(told.clone()).chosen(is_chosen));
        self.target(who, rect, Deed::Say(means), None);

        if let Some(target) = self.targets.last_mut() {
            target.told = Some(told);
        }
    }

    fn draw_the_track_of_a_closeness(
        &mut self,
        closeness: &Closeness<M>,
        (rect, along): (Rect, f32),
        has_a_stop_for_the_pixels: bool,
        who: u64,
    ) {
        const THICK: f32 = 4.0;
        const STOP: (f32, f32) = (2.0, 8.0);
        const KNOB: f32 = 14.0;
        const RIM: f32 = 2.5;
        const STEP: f64 = 0.02;

        let wear = *self.on.wear;
        let line = rect.centered(rect.width, self.on.of(THICK).round());
        let stop = vde_widgets::mixed(wear.ground, wear.text, 0.34);

        self.on.fill(line, wear.lifted, line.height / 2.0);

        let stops = [
            Some(FITTED),
            has_a_stop_for_the_pixels.then_some(PIXEL_BY_PIXEL),
        ];

        for share in stops.into_iter().flatten() {
            let (wide, tall) = (self.on.of(STOP.0).round(), self.on.of(STOP.1).round());
            let middle = line.y + line.height / 2.0;

            self.on.fill(
                Rect::new(
                    (line.x + share * line.width - wide / 2.0).round(),
                    (middle - tall / 2.0).round(),
                    wide,
                    tall,
                ),
                stop,
                wide / 2.0,
            );
        }

        let side = self.on.of(KNOB).round();
        let knob = Rect::new(
            line.x + along * line.width - side / 2.0,
            (line.y + line.height / 2.0 - side / 2.0).round(),
            side,
            side,
        );
        let around = self.touch_while_slid(who, rect);
        let rim = self.on.of(RIM);

        vde_widgets::light_around_a_knob(&who.to_string(), knob, wear.accent, around, self.on);
        self.on.fill(knob, wear.accent, side / 2.0);
        self.on.fill(knob.inset(rim), wear.ground, side / 2.0 - rim);
        self.ring(who, rect);
        self.call(who, || Label::named(words::zoom().to_owned()));
        self.target(
            who,
            rect,
            Deed::Slide {
                number: Number {
                    value: f64::from(along),
                    least: 0.0,
                    most: 1.0,
                    step: STEP,
                    unit: "",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                track: line,
                slid: closeness.slid.clone(),
            },
            None,
        );
    }

    fn draw_the_word_of_a_closeness(
        &mut self,
        closeness: &Closeness<M>,
        nearness: Nearness,
        row: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let (word, menu) = (closeness.told)(nearness);
        let wide = (self.on.measure.width_as(Size::Plain, false, &word)
            + around_the_word(self.on.measure))
        .ceil();
        let rect = Rect {
            x: row.right() - wide,
            width: wide,
            ..row
        };

        let behind = self.light(who, rect, (self.behind, wear.lifted), radius, true);
        let (beside, caret) = (self.on.of(BESIDE_THE_WORD), self.on.of(CARET));

        self.on.left(
            Rect {
                x: rect.x + beside,
                width: rect.width - beside,
                ..rect
            },
            &word,
            Ink::of(wear.text, behind),
        );
        self.on.icon_within(
            Rect {
                x: rect.right() - beside - caret,
                width: caret,
                ..rect
            },
            CARET,
            Icon::Down,
            wear.faint,
            behind,
        );
        self.ring(who, rect);
        self.call(who, || Label::named(word.clone()));
        self.target(who, rect, Deed::OpenTheMenu, Some(menu));
    }
}
