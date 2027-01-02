use vde_core::Rgb;
use vde_widgets::{Ink, Rect, Shape, Size, mixed};

use super::{BEFORE_THE_TEXT, Pen, line_height};
use crate::{
    album::{Album, HEAD, LaidAlbum},
    element::Photo,
    heard::Label,
};

const ROUND: f32 = 6.0;
const WHITE: Rgb = Rgb::new(255, 255, 255);
const BLACK: Rgb = Rgb::new(0, 0, 0);

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_days(&mut self, album: &Album, laid: &LaidAlbum, rect: Rect) {
        const BEFORE_THE_COUNT: f32 = 8.0;

        let wear = *self.on.wear;
        let tall = self.on.of(HEAD).max(self.on.measure.small.height);

        for (day, top) in &laid.heads {
            let day = &album.days[*day];
            let head = Rect {
                y: (rect.y + top).round(),
                height: tall,
                ..rect
            };

            if !self.is_seen(head) {
                continue;
            }

            let written = self.on.left(
                head,
                &day.name,
                Ink::of(wear.text, self.behind).small().bold(),
            );
            let before = written + self.on.of(BEFORE_THE_COUNT);

            self.on.left(
                Rect {
                    x: head.x + before,
                    width: (head.width - before).max(0.0),
                    ..head
                },
                &day.count.to_string(),
                Ink::of(wear.faint, self.behind).small(),
            );
        }
    }

    pub(super) fn draw_a_photo(&mut self, photo: &Photo<M>, rect: Rect, who: u64) {
        let deed = self.deed_of(None, photo.menu.as_ref());

        let is_in_flight = photo
            .flies
            .as_ref()
            .is_some_and(|flies| self.lands_as_a_tile(flies, rect));

        if self.is_seen(rect) && !is_in_flight {
            self.draw_what_a_photo_shows(photo, rect);
            self.ring(who, rect);
        }

        self.call(who, || {
            Label::named(photo.name.clone())
                .about(photo.about.clone())
                .chosen(photo.is_chosen)
        });
        self.target(who, rect, deed, photo.menu.clone());
    }

    fn draw_what_a_photo_shows(&mut self, photo: &Photo<M>, rect: Rect) {
        const SIGN: f32 = 48.0;
        const PAST_THE_CORNERS: f32 = 4.0;
        const POINTED: f32 = 0.07;

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let past = self.on.of(PAST_THE_CORNERS);
        let strength = self.strength(photo.is_chosen);
        let is_pointed = self.is_pointed(rect);

        let ground = if photo.is_chosen && photo.picture.is_none() {
            self.chosen_colour()
        } else {
            wear.raised
        };

        self.on.fill(rect, ground, radius);

        if let Some(picture) = &photo.picture {
            let wide = picture.size.width.max(1) as f32;
            let tall = picture.size.height.max(1) as f32;

            let scale = (rect.width / wide).max(rect.height / tall);
            let outer = self.on.clip_within(rect);

            self.on.shapes.push(Shape::Picture {
                rect: rect.centered((wide * scale).round(), (tall * scale).round()),
                picture: picture.clone(),
                opacity: strength,
            });
            self.on
                .border(rect.inset(-past), self.behind, radius + past, past);
            self.on.clip_to(outer);
        } else {
            let words = self.tall_of_the_words();
            let above = Rect {
                height: (rect.height - words).max(1.0),
                ..rect
            };
            let side = self
                .on
                .of(SIGN)
                .min(above.height * 0.8)
                .min(rect.width * 0.8);

            match &photo.stands_for {
                Some(sign) => self.draw_faded(above, side, sign, strength),

                None => {
                    let ink = mixed(ground, wear.accent_ink, strength);

                    self.on
                        .icon_within(above, SIGN * 0.6, photo.icon, ink, ground);
                }
            }

            if is_pointed {
                self.on.faded(rect, wear.text, POINTED, radius);
            }
        }

        if photo.is_chosen {
            self.draw_around_a_chosen_photo(rect, radius);
        }

        if photo.picture.is_none() || photo.is_always_named {
            let ink = mixed(ground, self.colour_of(photo.tone), strength);

            self.write_on_a_photo(photo, rect, (ink, ground));
        } else if is_pointed {
            self.darken_below(rect, radius);
            self.write_on_a_photo(photo, rect, (WHITE, BLACK));
        }
    }

    fn draw_around_a_chosen_photo(&mut self, rect: Rect, radius: f32) {
        const THICK: f32 = 2.0;
        const APART: f32 = 2.0;

        let (thick, apart) = (self.on.of(THICK), self.on.of(APART));

        let whole = thick + apart;
        let accent = self.on.wear.accent;

        self.on
            .border(rect.inset(-whole), accent, radius + whole, thick);
    }

    fn tall_of_the_words(&self) -> f32 {
        line_height(Size::Small, self.on.measure) + 2.0 * self.on.of(BEFORE_THE_TEXT)
    }

    fn darken_below(&mut self, rect: Rect, radius: f32) {
        const STEPS: usize = 12;
        const TALL: f32 = 2.0;
        const DARKEST: f32 = 0.62;

        let tall = (self.tall_of_the_words() * TALL).min(rect.height);
        let step = (tall / STEPS as f32).ceil();
        let outer = self.on.clip_within(Rect {
            y: rect.bottom() - tall,
            height: tall,
            ..rect
        });

        for place in 0..STEPS {
            let share = (place + 1) as f32 / STEPS as f32;
            let before = place as f32 / STEPS as f32;

            let adds = (share - before) * DARKEST / (1.0 - before * DARKEST);
            let top = rect.bottom() - tall + place as f32 * step;

            self.on.faded(
                Rect {
                    y: top - radius,
                    height: (rect.bottom() - top + radius).max(1.0),
                    ..rect
                },
                BLACK,
                adds,
                radius,
            );
        }

        self.on.clip_to(outer);
    }

    fn write_on_a_photo(&mut self, photo: &Photo<M>, rect: Rect, (ink, behind): (Rgb, Rgb)) {
        const BESIDE: f32 = 9.0;
        const BETWEEN: f32 = 10.0;

        let (beside, between) = (self.on.of(BESIDE), self.on.of(BETWEEN));
        let tall = self.tall_of_the_words();

        let words = Rect {
            x: rect.x + beside,
            y: rect.bottom() - tall,
            width: (rect.width - 2.0 * beside).max(0.0),
            height: tall,
        };
        let ink = Ink::of(ink, behind).small();
        let about = self.on.measure.width_in(Size::Small, &photo.about).ceil();

        let has_room = !photo.about.is_empty()
            && self.on.measure.width_in(Size::Small, &photo.name) + between + about <= words.width;
        let name = Rect {
            width: if has_room {
                words.width - about - between
            } else {
                words.width
            },
            ..words
        };

        if has_room {
            self.on.left(name, &photo.name, ink);
            self.on.right(words, &photo.about, ink);
        } else if photo.picture.is_none() {
            self.on.middle(name, &photo.name, ink);
        } else {
            self.on.left(name, &photo.name, ink);
        }
    }
}
