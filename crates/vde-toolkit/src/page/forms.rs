use vde_aloud::{Node, Role, State};
use vde_widgets::{Icon, Ink, Measure, Rect, Size, mixed, named, options_in};
use vde_words::common;

use super::{ASIDE, CHOSEN_SHARE, Deed, Pen, RADIUS, Touch};
use crate::{
    element::{Choice, DropDown, Element, FieldEnd, Keyword, SecretTyping, Typing},
    heard::Label,
    words,
};

pub const FIELD: f32 = 32.0;
pub const TILE: f32 = 32.0;
pub const DROP_DOWN: f32 = 30.0;
pub const KEYWORD: f32 = 24.0;

const BETWEEN_TILES: f32 = 6.0;
const SIGN_OF_A_FIELD: f32 = 16.0;
const EYE: f32 = 26.0;
const BESIDE_A_KEYWORD: f32 = 8.0;
const BESIDE_THE_SIGN_OF_A_KEYWORD: f32 = 5.0;
const SIGN_OF_A_KEYWORD: f32 = 12.0;
const ROUND_A_KEYWORD: f32 = 5.0;
const HALF_WAY: f32 = 0.5;

enum Written<'a, M> {
    Plain(&'a Typing<M>),
    Secret(&'a SecretTyping<M>),
}

impl<'a, M> Written<'a, M> {
    fn of(element: &'a Element<M>) -> Option<Self> {
        match element.bare() {
            Element::Typing(typing) => Some(Self::Plain(typing)),
            Element::Secret(typing) => Some(Self::Secret(typing)),
            _ => None,
        }
    }

    fn key(&self) -> &str {
        match self {
            Self::Plain(typing) => &typing.key,
            Self::Secret(typing) => &typing.key,
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_field_with_an_end(
        &mut self,
        end: &FieldEnd<M>,
        inner: &Element<M>,
        rect: Rect,
        who: u64,
    ) {
        let Some(written) = Written::of(inner) else {
            self.draw(inner, rect, who);
            return;
        };
        let wear = *self.on.wear;
        let who_types = named(("typing", written.key()));
        let is_focused = self.look.focused == Some(who_types);
        let icon = match &written {
            Written::Plain(typing) => typing.icon,
            Written::Secret(typing) => typing.icon,
        };

        let mut field = self.draw_field_frame((who_types, rect), icon, is_focused);
        let ground = self.ground_of_a_field();
        let aside = self.on.of(ASIDE);

        if matches!(end, FieldEnd::Wrong) && !is_focused {
            let (radius, thin) = (self.on.of(RADIUS), self.on.thin());

            self.on.border(rect, wear.danger, radius, thin);
        }

        let taken = match end {
            FieldEnd::Told(text) => self.on.measure.width_of(text).ceil(),

            FieldEnd::Shows(_) | FieldEnd::Clears(_) | FieldEnd::Right | FieldEnd::Wrong => {
                self.on.of(SIGN_OF_A_FIELD)
            }
        };
        let at = Rect {
            x: field.right() - taken,
            width: taken,
            ..field
        };

        field.width = (field.width - taken - aside).max(0.0);

        let island = self.on.island_within(field);

        match &written {
            Written::Plain(typing) => {
                self.write_in(typing, field, is_focused);
                self.on.island_to(island);
                self.take_what_is_typed(typing, rect, field);
            }

            Written::Secret(typing) => {
                self.write_secret_in(typing, field, is_focused);
                self.on.island_to(island);
                self.take_what_is_secret(typing, rect, field);
            }
        }

        match end {
            FieldEnd::Told(text) => {
                self.on.right(at, text, Ink::of(wear.faint, ground));
            }

            FieldEnd::Shows(means) => {
                let is_hidden = matches!(&written, Written::Secret(typing) if typing.is_hidden);

                let sign = if is_hidden {
                    (Icon::Eye, words::show_the_password())
                } else {
                    (Icon::EyeShut, words::hide_the_password())
                };

                self.draw_a_sign_at_the_end(at, sign, means, named((who, "eye")));
            }

            FieldEnd::Clears(means) => {
                let sign = (Icon::Close, common::clear());

                self.draw_a_sign_at_the_end(at, sign, means, named((who, "clears")));
            }

            FieldEnd::Right => {
                self.on
                    .icon_within(at, SIGN_OF_A_FIELD, Icon::Check, wear.success, ground);
            }

            FieldEnd::Wrong => {
                self.on
                    .icon_within(at, SIGN_OF_A_FIELD, Icon::Close, wear.danger, ground);

                if let Some(hearing) = &mut self.hearing {
                    hearing.labels.entry(who_types).or_default().is_invalid = true;
                }
            }
        }
    }

    fn draw_a_sign_at_the_end(
        &mut self,
        at: Rect,
        (icon, told): (Icon, &'static str),
        means: &M,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let side = self.on.of(EYE);
        let pressed = at.centered(side, side);

        let ground = self.ground_of_a_field();
        let over = mixed(ground, wear.text, 0.1);

        let radius = self.on.of(ROUND_A_KEYWORD);

        let behind = self.light(who, pressed, (ground, over), radius, true);

        self.on
            .icon_within(at, SIGN_OF_A_FIELD, icon, wear.faint, behind);
        self.call(who, || Label::named(told));
        self.target(who, pressed, Deed::Say(means.clone()), None);
        self.told(told);
        self.ring(who, pressed);
    }

    pub(super) fn draw_the_tiles(
        &mut self,
        choices: &[Choice<M>],
        chosen: Option<usize>,
        rect: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let ground = self.ground_of_a_field();
        let tint = mixed(self.behind, wear.accent, CHOSEN_SHARE);

        let gap = self.on.of(BETWEEN_TILES);
        let around = Rect {
            x: rect.x - gap / 2.0,
            width: rect.width + gap,
            ..rect
        };

        let parts: Vec<Rect> = options_in(choices.len(), around)
            .into_iter()
            .map(|part| {
                let left = (part.x + gap / 2.0).round();

                Rect {
                    x: left,
                    width: ((part.right() - gap / 2.0).round() - left).max(0.0),
                    ..part
                }
            })
            .collect();

        for (place, (choice, &part)) in choices.iter().zip(&parts).enumerate() {
            let is_chosen = chosen == Some(place);
            let over = mixed(ground, wear.text, 0.07);
            let touch = if is_chosen {
                Touch::Rest
            } else {
                self.touch_of_a_part(who, part)
            };

            self.on.fill(part, ground, radius);

            let behind = self.light_a_part((who, place), part, (ground, over), radius, touch);

            self.on
                .glow(("chosen tile", who, place), part, tint, radius, is_chosen);

            let ink = if is_chosen {
                Ink::of(wear.accent_ink, tint).bold()
            } else {
                Ink::of(self.colour_of(choice.tone), behind)
            };

            self.on.middle(part, &choice.text, ink);
        }

        let any_cut = choices
            .iter()
            .zip(&parts)
            .enumerate()
            .any(|(place, (choice, part))| {
                self.on
                    .measure
                    .width_as(Size::Plain, chosen == Some(place), &choice.text)
                    > part.width
            });

        self.call(who, || {
            Label::default().of_choices(choices.iter().map(|choice| choice.text.as_str()))
        });
        self.target(
            who,
            rect,
            Deed::Choose {
                means: choices.iter().map(|choice| choice.means.clone()).collect(),
                chosen,
                parts,
            },
            None,
        );

        if any_cut
            && let Some(target) = self.targets.last_mut()
            && target.told.is_none()
        {
            let names: Vec<&str> = choices.iter().map(|choice| choice.text.as_str()).collect();

            target.told = Some(names.join(" · "));
        }

        self.ring(who, rect);
    }

    pub(super) fn draw_a_named_drop_down(&mut self, drop: &DropDown<M>, rect: Rect, who: u64) {
        self.draw_the_drop_down(&drop.offers, rect, who);
        self.call(who, || Label::named(drop.name.as_str()));
        self.target(who, rect, Deed::Offer(drop.offers.clone()), None);
        self.ring(who, rect);
    }

    pub(super) fn draw_what_is_off(&mut self, inner: &Element<M>, rect: Rect, who: u64) {
        let targets = self.targets.len();
        let hearing = self.hearing.take();
        let behind = self.behind;

        self.draw(inner, rect, who);

        for target in self.targets.drain(targets..) {
            if let Some(told) = target.told {
                self.hints.push(super::Hint {
                    who: target.who,
                    place: target.rect,
                    region: target.region,
                    words: told,
                });
            }
        }

        self.hearing = hearing;

        let (veiled, role, name, about) = match inner.bare() {
            Element::Setting {
                name,
                about,
                control,
                before,
            } => (
                self.room_of_the_control((who, control), (name, before.is_some()), rect),
                Role::Switch,
                name.as_str(),
                about.as_str(),
            ),
            Element::Button(button) => (rect, Role::Button, button.text.as_str(), ""),
            _ => (rect, Role::Switch, "", ""),
        };

        self.on.faded(veiled, behind, HALF_WAY, self.on.of(RADIUS));

        if !name.is_empty() {
            self.note(rect, || {
                let mut node = Node::of(named((who, "off")), role)
                    .named(name)
                    .described(about);

                node.states = node
                    .states
                    .without(State::Enabled)
                    .without(State::Sensitive);
                node
            });
        }
    }

    pub(super) fn draw_a_keyword(&mut self, word: &Keyword<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let (radius, thin) = (self.on.of(ROUND_A_KEYWORD), self.on.thin());

        let rest = if word.is_hollow {
            self.behind
        } else {
            wear.lifted
        };
        let over = mixed(rest, wear.text, 0.1);

        let ink = if word.is_hollow {
            wear.faint
        } else {
            wear.text
        };

        if !word.is_hollow {
            self.on.fill(rect, rest, radius);
        }

        let under = self.light(who, rect, (rest, over), radius, true);

        if word.is_hollow {
            self.on.border(rect, wear.line, radius, thin);
        }

        let side = self.on.of(SIGN_OF_A_KEYWORD);
        let between = self.on.of(BESIDE_THE_SIGN_OF_A_KEYWORD);
        let mut left = rect.x + self.on.of(BESIDE_A_KEYWORD);

        if let Some(icon) = word.before {
            let at = Rect {
                x: left,
                width: side,
                ..rect
            };

            self.on
                .icon_within(at, SIGN_OF_A_KEYWORD, icon, wear.faint, under);
            left += side + between;
        }

        let wide = self.on.measure.width_in(Size::Small, &word.text).ceil();
        let room = rect.right() - left - word.after.map_or(0.0, |_| side + between);

        self.on.left(
            Rect {
                x: left,
                width: wide.min(room).max(0.0),
                ..rect
            },
            &word.text,
            Ink::of(ink, under).small(),
        );

        if let Some(icon) = word.after {
            let at = Rect {
                x: rect.right() - between - side,
                width: side,
                ..rect
            };

            self.on
                .icon_within(at, SIGN_OF_A_KEYWORD, icon, wear.faint, under);
        }

        let least = self.on.of(super::CONTROL);

        self.call(who, || Label::named(word.told.as_str()));
        self.target(
            who,
            rect.centered(rect.width, rect.height.max(least)),
            Deed::Say(word.means.clone()),
            None,
        );

        if word.told != word.text {
            self.told(&word.told);
        }

        self.ring(who, rect);
    }

    pub(super) fn draw_a_sign_alone(&mut self, icon: Icon, side: f32, rect: Rect) {
        let faint = self.on.wear.faint;

        self.on.icon_within(rect, side, icon, faint, self.behind);
    }
}

pub fn wide_of_a_keyword<M>(word: &Keyword<M>, measure: &Measure) -> f32 {
    let sign = measure.of(SIGN_OF_A_KEYWORD + BESIDE_THE_SIGN_OF_A_KEYWORD);
    let at_the_end = match word.after {
        Some(_) => sign + measure.of(BESIDE_THE_SIGN_OF_A_KEYWORD),
        None => measure.of(BESIDE_A_KEYWORD),
    };

    measure.of(BESIDE_A_KEYWORD)
        + word.before.map_or(0.0, |_| sign)
        + measure.width_in(Size::Small, &word.text).ceil()
        + at_the_end
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vde_core::Secret;
    use vde_widgets::{Icon, Rect};

    use crate::{
        element::{
            Choice, DropDown, Element, FieldEnd, Keyword, Offer, Offers, SecretTyping, Setting,
            Tone,
        },
        page::{Deed, Page, tests::page_within},
    };

    fn drawn(root: &Element<u8>) -> Page<u8> {
        page_within(root, Rect::new(0.0, 0.0, 480.0, 400.0), 0.0)
    }

    #[test]
    fn tiles_are_alike_lie_apart_and_reach_both_sides() {
        let names = ["ZIP", "7z", "tar.zst", "tar.xz", "tar.gz", "tar"];
        let choices = (0..)
            .zip(names)
            .map(|(means, text)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means,
            })
            .collect();
        let page = drawn(&Element::Tiles(choices, Some(0)));
        let Deed::Choose { parts, chosen, .. } = &page.targets[0].deed else {
            panic!("tiles are chosen from");
        };

        assert_eq!((parts.len(), *chosen), (6, Some(0)));
        assert_eq!((parts[0].x, parts[5].right()), (0.0, 480.0));
        assert!(parts.iter().all(|part| (part.width - 75.0).abs() <= 1.0));
        assert!(
            parts
                .windows(2)
                .all(|two| (two[1].x - two[0].right() - 6.0).abs() <= 1.0)
        );
    }

    #[test]
    fn what_is_off_is_neither_pressed_nor_reached() {
        let switch = || {
            Element::setting(
                "Hide file names",
                "ZIP cannot",
                Setting::Switch {
                    is_on: false,
                    turned: 1,
                },
                None,
            )
        };

        assert_eq!(drawn(&switch()).targets.len(), 1);
        assert!(drawn(&Element::Off(Box::new(switch()))).targets.is_empty());
    }

    #[test]
    fn a_field_keeps_its_end_free_of_what_is_typed_and_its_eye_is_pressed_apart() {
        let secret = Element::Secret(SecretTyping {
            key: "secret".to_owned(),
            text: Secret::default(),
            unless_typed: String::new(),
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            is_hidden: true,
            typed: Rc::new(|_| 0),
            entered: None,
        });
        let page = drawn(&Element::stacked(vec![secret.ended(FieldEnd::Shows(7))]));
        let [field, eye] = page.targets.as_slice() else {
            panic!("a field and its eye");
        };
        let Deed::Type { field: written, .. } = &field.deed else {
            panic!("a field is typed into");
        };

        assert_eq!(field.rect.height, 32.0);
        assert!(written.right() <= eye.rect.x);
        assert!(matches!(eye.deed, Deed::Say(7)));
        assert_eq!(eye.told.as_deref(), Some("Show password"));
    }

    #[test]
    fn a_keyword_is_pressed_within_a_reach_of_28_and_a_drop_down_is_as_wide_as_said() {
        let word = Element::Keyword(Keyword {
            text: "*.tmp".to_owned(),
            before: None,
            after: Some(Icon::Close),
            is_hollow: false,
            told: "Remove *.tmp".to_owned(),
            means: 1,
        });
        let drop = Element::DropDown(DropDown {
            name: "Save to".to_owned(),
            wide: 200.0,
            offers: Offers {
                all: vec![Offer {
                    text: "Here".to_owned(),
                    picture: None,
                    means: 2,
                }],
                chosen: Some(0),
                unless_chosen: String::new(),
            },
        });

        let page = drawn(&Element::row(vec![word, Element::Spread, drop]));

        assert_eq!(page.targets[0].rect.height, 28.0);
        assert_eq!(
            (page.targets[1].rect.width, page.targets[1].rect.height),
            (200.0, 30.0)
        );
        assert_eq!(page.targets[1].rect.right(), 480.0);
    }
}
