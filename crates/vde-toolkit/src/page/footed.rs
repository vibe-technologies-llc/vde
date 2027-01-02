use vde_core::Rgb;
use vde_widgets::{
    Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Tint, mixed, named,
};

use super::{Deed, Pen, ground_of_a_card, natural_width, tall};
use crate::{element::Footed, heard::Label};

const STACKS_UNDER: f32 = 560.0;
const APART: f32 = 10.0;
const EDGE: f32 = 2.0;
const ROUND: f32 = 12.0;
const FOOT: f32 = 52.0;
const BEFORE_THE_SIGN: f32 = 14.0;
const AFTER_THE_FOOT: f32 = 12.0;
const SIGN: f32 = 16.0;
const AFTER_THE_SIGN: f32 = 10.0;
const CHIP: f32 = 24.0;
const CHIP_FROM: (f32, f32) = (10.0, 8.0);
const CHIP_SIGN: f32 = 12.0;
const BEFORE_THE_CHIP_SIGN: f32 = 8.0;
const AFTER_THE_CHIP_SIGN: f32 = 6.0;
const AFTER_THE_CHIP: f32 = 10.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_footed(&mut self, all: &[Footed<M>], rect: Rect, who: u64) {
        let cards = places_of(all, rect, self.on.measure);
        let lit = all.iter().position(|one| one.is_lit);

        let along = if cards.windows(2).any(|pair| pair[0].y != pair[1].y) {
            Along::Down
        } else {
            Along::Across
        };
        let radius = self.on.of(ROUND);
        let edge = self.on.of(EDGE);
        let border = Glider::Of(named((who, "lit")));
        let accent = self.on.wear.accent;

        if let Some(lit) = lit {
            self.on
                .gliding(border, along, cards[lit], self.behind, radius);
        }

        for (place, (one, card)) in all.iter().zip(&cards).enumerate() {
            self.draw_a_footed(one, *card, named((who, place)));
        }

        if lit.is_some() {
            self.on.on_what_glides(border, |on| {
                for card in &cards {
                    on.border(*card, accent, radius, edge);
                }
            });
        }

        self.draw_the_chips(all, &cards, (who, along));
    }

    fn draw_a_footed(&mut self, one: &Footed<M>, card: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let edge = self.on.of(EDGE);
        let thin = self.on.thin();
        let ground = ground_of_a_card(&wear);

        let picture = Rect::new(
            card.x + edge,
            card.y + edge,
            card.width - 2.0 * edge,
            self.on.of(one.tall),
        );
        let drawn = Rect {
            height: picture.height - thin,
            ..picture
        };
        let pressed = Rect {
            height: edge + picture.height,
            ..card
        };
        let foot = Rect {
            y: picture.bottom(),
            height: self.on.of(FOOT),
            ..picture
        };

        self.on.fill(card, ground, radius);
        self.draw_the_picture_of(one, drawn, pressed, who);
        self.on.fill(
            Rect {
                y: drawn.bottom(),
                height: thin,
                ..picture
            },
            wear.line,
            0.0,
        );

        let corner = self.on.of(4.0);

        self.on
            .border(card.inset(-corner), self.behind, radius + corner, corner);
        self.on.border(card, wear.line, radius, edge);

        self.call(who, || {
            let about = one.word.as_deref().or(one.chip.as_deref());

            Label::of(vde_aloud::Role::RadioButton, one.name.as_str())
                .turned(one.is_lit)
                .about(about.unwrap_or_default())
        });
        self.target(who, pressed, Deed::Say(one.means.clone()), None);

        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            self.on.ring(Glider::Ring, pressed, radius);
        }

        let outer = std::mem::replace(&mut self.behind, ground);

        self.draw_the_foot_of(one, foot, who);
        self.behind = outer;
    }

    fn draw_the_picture_of(&mut self, one: &Footed<M>, drawn: Rect, pressed: Rect, who: u64) {
        const DIMMED: f32 = 0.22;

        let outer = self.on.clip_within(drawn);
        let is_pointed = self.is_pointed(pressed);
        let ink = self.on.wear.text;
        let black = Rgb::new(0, 0, 0);

        (one.picture)(drawn, self.on);
        self.on.moving(Moving::Glow {
            who: named((who, "dimmed")),
            rect: drawn,
            tint: Tint::solid(black).faded(DIMMED),
            radius: 0.0,
            is_on: is_pointed && one.word.is_some(),
        });
        self.light_a_picture(
            who,
            (drawn, pressed),
            (ink, 0.0),
            one.word.is_none() || self.look.held == Some(who),
        );

        if let Some(word) = one.word.as_deref().filter(|_| is_pointed) {
            self.draw_the_word_over(one.icon, word, drawn, who);
        }

        self.on.clip_to(outer);
    }

    fn draw_the_word_over(&mut self, icon: Icon, word: &str, picture: Rect, who: u64) {
        const TALL: f32 = 30.0;
        const BESIDE: f32 = 14.0;
        const SIGN: f32 = 14.0;
        const BETWEEN: f32 = 8.0;
        const SHADE: f32 = 18.0;

        let wear = *self.on.wear;
        let (tall, beside) = (self.on.of(TALL), self.on.of(BESIDE));
        let (side, between) = (self.on.of(SIGN), self.on.of(BETWEEN));
        let written = self.on.measure.width_as(Size::Plain, true, word).ceil();

        let pill = picture.centered(
            (2.0 * beside + side + between + written).min(picture.width),
            tall,
        );
        let sign = Rect {
            x: pill.x + beside,
            width: side,
            ..pill
        };

        let text = Rect {
            x: sign.right() + between,
            width: (pill.right() - beside - sign.right() - between).max(0.0),
            ..pill
        };

        self.on
            .come(Coming::from(Entrance::Of(named((who, "word"))), (0.0, 0.0)));
        self.on.shade(pill, self.on.of(SHADE), 0.35);
        self.on.fill(pill, wear.ground, tall / 2.0);
        self.on
            .icon_within(sign, SIGN, icon, wear.text, wear.ground);
        self.on
            .left(text, word, Ink::of(wear.text, wear.ground).bold());
        self.on.entered();
    }

    fn draw_the_foot_of(&mut self, one: &Footed<M>, foot: Rect, who: u64) {
        let wear = *self.on.wear;
        let side = self.on.of(SIGN);
        let (before, after) = (self.on.of(BEFORE_THE_SIGN), self.on.of(AFTER_THE_FOOT));
        let between = self.on.of(AFTER_THE_SIGN);

        let sign = Rect {
            x: foot.x + before,
            width: side,
            ..foot
        };
        let ink = if one.is_lit {
            wear.accent_ink
        } else {
            wear.faint
        };

        let name = Rect {
            x: sign.right() + between,
            width: (foot.right() - after - sign.right() - between).max(0.0),
            ..foot
        };

        self.on.icon_within(sign, SIGN, one.icon, ink, self.behind);

        let written = self
            .on
            .left(name, &one.name, Ink::of(wear.text, self.behind).bold());

        if self.on.measure.width_as(Size::Plain, true, &one.name) > name.width {
            self.target(named((who, "foot-name")), name, Deed::Nothing, None);

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(one.name.clone());
                target.is_passed_by_keys = true;
            }
        }

        let room = (name.width - written - between).max(0.0);

        let Some(end) = &one.foot else {
            self.draw_the_tick(one, foot, who);
            return;
        };

        let wide = natural_width(end, 0.0, self.on.measure).min(room);
        let height = tall(end, wide, self.on.measure).min(foot.height);

        let at = Rect::new(
            (foot.right() - after - wide).round(),
            (foot.y + (foot.height - height) / 2.0).round(),
            wide,
            height,
        );

        self.draw(end, at, named((who, "foot")));
    }

    fn draw_the_tick(&mut self, one: &Footed<M>, foot: Rect, who: u64) {
        const SIDE: f32 = 22.0;
        const SIGN: f32 = 13.0;
        const POINTED: f32 = 0.1;

        let wear = *self.on.wear;
        let side = self.on.of(SIDE);
        let who = named((who, "tick"));
        let at = Rect::new(
            (foot.right() - self.on.of(AFTER_THE_FOOT) - side).round(),
            (foot.y + (foot.height - side) / 2.0).round(),
            side,
            side,
        );

        if one.is_lit {
            self.on.fill(at, wear.accent, side / 2.0);
            self.on
                .icon_within(at, SIGN, Icon::Check, wear.on_accent, wear.accent);
        } else {
            let thick = self.on.of(EDGE);
            let over = mixed(self.behind, wear.text, POINTED);

            self.light(who, at, (self.behind, over), side / 2.0, true);
            self.on.border(at, wear.off, side / 2.0, thick);
        }

        self.call(who, || Label::default().untold_unless(false));
        self.target(who, at, Deed::Say(one.means.clone()), None);

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
    }

    fn draw_the_chips(&mut self, all: &[Footed<M>], cards: &[Rect], (who, along): (u64, Along)) {
        let Some((lit, word)) = all
            .iter()
            .enumerate()
            .find_map(|(place, one)| Some((place, one.chip.as_deref()?)))
        else {
            return;
        };
        let wear = *self.on.wear;
        let tall = self.on.of(CHIP);
        let written = self.on.measure.width_as(Size::Small, true, word).ceil();
        let wide = self
            .on
            .of(BEFORE_THE_CHIP_SIGN + CHIP_SIGN + AFTER_THE_CHIP_SIGN)
            + written
            + self.on.of(AFTER_THE_CHIP);
        let edge = self.on.of(EDGE);

        let chips: Vec<Rect> = cards
            .iter()
            .map(|card| {
                Rect::new(
                    card.x + edge + self.on.of(CHIP_FROM.0),
                    card.y + edge + self.on.of(CHIP_FROM.1),
                    wide.min(card.width),
                    tall,
                )
            })
            .collect();
        let chip = Glider::Of(named((who, "chip")));
        let icons: Vec<Icon> = all.iter().map(|one| one.icon).collect();

        self.on
            .gliding(chip, along, chips[lit], wear.accent, tall / 2.0);
        self.on.on_what_glides(chip, |on| {
            for (rect, icon) in chips.iter().zip(icons) {
                let side = on.of(CHIP_SIGN);
                let sign = Rect {
                    x: rect.x + on.of(BEFORE_THE_CHIP_SIGN),
                    width: side,
                    ..*rect
                };
                let text = Rect {
                    x: sign.right() + on.of(AFTER_THE_CHIP_SIGN),
                    width: written,
                    ..*rect
                };

                on.icon_within(sign, CHIP_SIGN, icon, wear.on_accent, wear.accent);
                on.left(
                    text,
                    word,
                    Ink::of(wear.on_accent, wear.accent).small().bold(),
                );
            }
        });
    }
}

pub fn tall_of_the_footed<M>(all: &[Footed<M>], width: f32, measure: &Measure) -> f32 {
    places_of(all, Rect::new(0.0, 0.0, width, 0.0), measure)
        .iter()
        .map(Rect::bottom)
        .fold(0.0, f32::max)
}

fn places_of<M>(all: &[Footed<M>], within: Rect, measure: &Measure) -> Vec<Rect> {
    let apart = measure.of(APART);
    let is_stacked = within.width < measure.of(STACKS_UNDER);
    let columns = if is_stacked { 1 } else { all.len().max(1) };

    let wide = ((within.width - apart * (columns - 1) as f32) / columns as f32).floor();
    let mut top = within.y;

    all.iter()
        .enumerate()
        .map(|(place, one)| {
            let tall = measure.of(EDGE) * 2.0 + measure.of(one.tall) + measure.of(FOOT);
            let column = place % columns;

            let card = Rect::new(within.x + (wide + apart) * column as f32, top, wide, tall);

            if column + 1 == columns {
                top += tall + apart;
            }

            card
        })
        .collect()
}
