use vde_core::Rgb;
use vde_widgets::{Along, Glider, Icon, Ink, Measure, Rect, Size, Touch, mixed, named, options_in};

use super::{ASIDE, Deed, LANE, Pen, RADIUS, line_height};
use crate::{
    element::{Choice, DropDown, Offers, Said, Setting},
    heard::Label,
};

pub const SWITCHER: f32 = 30.0;
pub const DROP_DOWN: f32 = 196.0;
pub const TALL_DROP_DOWN: f32 = 34.0;

const AROUND_THE_TABS: f32 = 2.0;
const SEEN_BY: f32 = 0.45;
const BETWEEN_TABS: f32 = 2.0;
const ROUND_A_TAB: f32 = 6.0;
const ROUND_THE_TABS: f32 = 8.0;
const CHOSEN_SHARE: f32 = 0.2;
const PICTURE: f32 = 18.0;
const AFTER_THE_PICTURE: f32 = 8.0;
const CHEVRON: f32 = 13.0;
const WORD_CHEVRON: f32 = 11.0;
const AFTER_A_WORD: f32 = 4.0;
const ORBIT: f32 = 14.0;
const AFTER_THE_ORBIT: f32 = 8.0;
const BUTTON: f32 = 28.0;
const BUTTON_SIGN: f32 = 16.0;
const BEFORE_THE_BUTTON: f32 = 10.0;
const SAID_SHARE: f32 = 0.65;

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_the_switcher(
        &mut self,
        choices: &[Choice<M>],
        chosen: Option<usize>,
        rect: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let track = if self.behind == wear.raised {
            wear.ground
        } else {
            mixed(self.behind, wear.lifted, SEEN_BY)
        };

        let tint = mixed(track, wear.accent, CHOSEN_SHARE);

        let within = rect.inset(self.on.of(AROUND_THE_TABS));
        let radius = self.on.of(ROUND_A_TAB);
        let apart = self.on.of(BETWEEN_TABS) / 2.0;

        self.on.fill(rect, track, self.on.of(ROUND_THE_TABS));

        let parts: Vec<Rect> = options_in(choices.len(), within)
            .into_iter()
            .map(|part| Rect {
                x: part.x + apart,
                width: (part.width - 2.0 * apart).max(0.0),
                ..part
            })
            .collect();

        for (place, (choice, &shown)) in choices.iter().zip(&parts).enumerate() {
            let touch = if chosen == Some(place) {
                Touch::Rest
            } else {
                self.touch_of_a_part(who, shown)
            };
            let behind =
                self.light_a_part((who, place), shown, (track, wear.lifted), radius, touch);
            let ink = Ink::of(mixed(wear.text, wear.faint, SAID_SHARE), behind);

            self.on.middle(shown, &choice.text, ink);
        }

        if let Some(chosen) = chosen {
            let marked = Glider::Of(who);

            self.on
                .gliding(marked, Along::Across, parts[chosen], tint, radius);
            self.on.on_what_glides(marked, |on| {
                for (choice, part) in choices.iter().zip(parts) {
                    on.middle(part, &choice.text, Ink::of(wear.accent_ink, tint).bold());
                }
            });
        }

        self.call(who, || {
            Label::default().of_choices(choices.iter().map(|choice| choice.text.as_str()))
        });

        let deed = Deed::Choose {
            means: choices.iter().map(|choice| choice.means.clone()).collect(),
            chosen,
            parts: options_in(choices.len(), within),
        };

        self.target(who, rect, deed, None);
        self.ring(who, rect);
    }

    pub(super) fn draw_the_drop_down(&mut self, offers: &Offers<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS + 1.0);
        let aside = self.on.of(ASIDE + 1.0);
        let side = self.on.of(CHEVRON);
        let is_open = self.opened == Some(who);
        let is_on_what_is_raised = self.behind == wear.raised;

        let ground = if is_on_what_is_raised {
            wear.ground
        } else {
            wear.lifted
        };
        let lit = mixed(ground, wear.text, 0.07);

        let rest = if is_open { lit } else { ground };

        self.on.fill(rect, rest, radius);

        let behind = self.light(who, rect, (rest, lit), radius, true);

        if is_on_what_is_raised {
            let thin = self.on.thin();

            self.on.border(rect, wear.line, radius, thin);
        }

        let mark = Rect {
            x: rect.right() - aside - side,
            width: side,
            ..rect
        };
        let mut left = rect.x + aside;

        self.on
            .icon_within(mark, CHEVRON, Icon::Down, wear.faint, behind);

        if let Some(picture) = offers.chosen().and_then(|offer| offer.picture.as_ref()) {
            let side = self.on.of(PICTURE);
            let within = Rect {
                x: left,
                width: side,
                ..rect
            };

            self.on.picture_amid(within, side, picture);
            left += side + self.on.of(AFTER_THE_PICTURE);
        }

        let ink = if offers.chosen().is_some() {
            wear.text
        } else {
            wear.faint
        };

        self.on.left(
            Rect {
                x: left,
                width: (mark.x - left - self.on.of(AFTER_THE_PICTURE)).max(0.0),
                ..rect
            },
            offers.text(),
            Ink::of(ink, behind),
        );
    }

    pub(super) fn draw_the_word(&mut self, offers: &Offers<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let apart = self.on.of(AFTER_A_WORD);
        let side = self.on.of(WORD_CHEVRON);

        let room = (rect.width - side - apart).max(0.0);
        let width = self
            .on
            .measure
            .width_in(Size::Small, offers.text())
            .min(room);
        let around = Rect {
            x: rect.x - apart,
            width: width.ceil() + side + 3.0 * apart,
            ..rect
        };
        let radius = self.on.of(ROUND_A_TAB);
        let is_open = self.opened == Some(who);

        let rest = if is_open { wear.lifted } else { self.behind };
        let ink = mixed(wear.text, wear.faint, 0.4);

        if is_open {
            self.on.fill(around, wear.lifted, radius);
        }

        let behind = self.light(who, around, (rest, wear.lifted), radius, true);

        self.on.left(
            Rect {
                width: width.ceil(),
                ..rect
            },
            offers.text(),
            Ink::of(ink, behind).small(),
        );
        self.on.icon_within(
            Rect {
                x: rect.x + width.ceil() + apart,
                width: side,
                ..rect
            },
            WORD_CHEVRON,
            Icon::Down,
            wear.faint,
            behind,
        );
        self.target(who, around, Deed::Offer(offers.clone()), None);
        self.ring(who, around);
    }

    fn draw_what_is_said_sideways(
        &mut self,
        text: &str,
        width: f32,
        view: Rect,
        ink: Ink,
        who: u64,
    ) {
        let key = format!("said {}", named((who, text)));
        let lane = Rect {
            y: view.bottom() - self.on.of(LANE) / 2.0,
            height: self.on.of(LANE),
            ..view
        };

        self.draw_sideways(&key, (width, view, lane), |pen, whole| {
            if whole.x < view.x {
                pen.on.left(whole, text, ink);
            } else {
                let fitted = pen
                    .on
                    .measure
                    .fitted_at_both_ends(text, view.width, ink.is_bold);

                pen.on.right(view, &fitted, ink);
            }
        });
    }

    pub(super) fn draw_what_is_said(&mut self, said: &Said<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let size = if said.is_code {
            Size::Code
        } else {
            Size::Plain
        };
        let ink = if self.tells_facts {
            wear.text
        } else {
            mixed(wear.text, wear.faint, SAID_SHARE)
        };
        let mut right = rect.right();

        if let Some((icon, means)) = &said.beside {
            let who = named((who, "beside"));
            let sign = self.on.of(BUTTON_SIGN);
            let around = self.on.of(BUTTON);
            let at = Rect {
                x: right - sign,
                width: sign,
                ..rect
            };

            let button = at.centered(around, around);
            let is_held = self.touch_of(who, button) == Touch::Held;
            let radius = self.on.of(RADIUS);

            let behind = self.light(who, button, (self.behind, wear.lifted), radius, true);

            self.draw_a_sign_that_answers(
                who,
                at,
                (*icon, BUTTON_SIGN),
                (wear.faint, behind),
                is_held,
            );
            self.target(who, button, Deed::Say(means.clone()), None);
            self.ring(who, button);
            right = at.x - self.on.of(BEFORE_THE_BUTTON);
        }

        let room = (right - rect.x - self.orbit_room(said)).max(0.0);
        let width = self.on.measure.width_as(size, false, &said.text);
        let ink = Ink::of(ink, self.behind).sized(size);

        let written = if width > room && !said.is_working {
            self.draw_what_is_said_sideways(
                &said.text,
                width,
                Rect {
                    x: right - room,
                    width: room,
                    ..rect
                },
                ink,
                who,
            );
            room
        } else {
            let text = if width > room {
                self.on.measure.fitted_at_both_ends(&said.text, room, false)
            } else {
                said.text.clone()
            };

            self.on.right(
                Rect {
                    width: (right - rect.x).max(0.0),
                    ..rect
                },
                &text,
                ink,
            )
        };

        if said.is_working {
            let side = self.on.of(ORBIT);
            let at = Rect {
                x: right - written - self.on.of(AFTER_THE_ORBIT) - side,
                width: side,
                ..rect
            };

            self.on.moving(vde_widgets::Moving::Orbit {
                rect: at.centered(side, side),
                tint: tint_of(wear.accent),
            });
        }
    }

    fn orbit_room(&self, said: &Said<M>) -> f32 {
        if said.is_working {
            self.on.of(ORBIT + AFTER_THE_ORBIT)
        } else {
            0.0
        }
    }

    pub(super) fn draw_offering(
        &mut self,
        name: &str,
        about: &Offers<M>,
        control: &Setting<M>,
        rect: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let half = (rect.height / 2.0).round();
        let nearer = self.on.of(3.0);
        let at = self.room_of_the_control((who, control), ("", ""), false, rect);

        self.on.left(
            Rect {
                y: rect.y + nearer,
                width: (at.x - rect.x - self.on.of(ASIDE)).max(0.0),
                height: half,
                ..rect
            },
            name,
            Ink::of(wear.text, self.behind),
        );

        let tall = line_height(Size::Small, self.on.measure);
        let below = Rect {
            y: (rect.y + half - nearer + (half - tall) / 2.0).round(),
            width: (at.x - rect.x - self.on.of(ASIDE)).max(0.0),
            height: tall,
            ..rect
        };

        self.draw_the_word(about, below, named((who, "offering")));
        self.draw_the_control((name, control), at, rect, who);
    }
}

pub fn tall_of_the_switcher(measure: &Measure) -> f32 {
    measure.of(SWITCHER).max(measure.plain.height)
}

pub fn wide_of_said<M>(said: &Said<M>, measure: &Measure) -> f32 {
    let size = if said.is_code {
        Size::Code
    } else {
        Size::Plain
    };
    let orbit = if said.is_working {
        measure.of(ORBIT + AFTER_THE_ORBIT)
    } else {
        0.0
    };
    let button = said
        .beside
        .as_ref()
        .map_or(0.0, |_| measure.of(BUTTON_SIGN + BEFORE_THE_BUTTON));

    (measure.width_as(size, false, &said.text) + orbit + button).ceil()
}

const fn tint_of(colour: Rgb) -> vde_widgets::Tint {
    vde_widgets::Tint::solid(colour)
}

pub fn wide_of_a_named_one<M>(drop: &DropDown<M>, measure: &Measure) -> f32 {
    const AT_MOST: f32 = 1.5;

    let picture = drop
        .offers
        .chosen()
        .and_then(|offer| offer.picture.as_ref())
        .map_or(0.0, |_| measure.of(PICTURE + AFTER_THE_PICTURE));
    let text = measure.width_of(drop.offers.text()).ceil();
    let around = measure.of(2.0 * (ASIDE + 1.0) + CHEVRON + AFTER_THE_PICTURE);

    (picture + text + around).clamp(measure.of(drop.wide), measure.of(drop.wide * AT_MOST))
}
