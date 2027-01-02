use vde_aloud::Role;
use vde_widgets::{Entrance, Icon, Ink, Measure, Moving, Rect, Size, Tint, mixed};

use super::{Deed, OVER_THE_MAIN_ONE, Pen, line_height, most_of, named, plates, tall, wide};
use crate::{
    element::{SecretTyping, Tone},
    greeting::{Face, Greeting, Guest, Hangs, Hung, PasswordPill, Tag, Tried, Word},
    heard::Label,
    words,
};

const FROM_THE_EDGE: f32 = 16.0;
const BETWEEN_TAGS: f32 = 8.0;
const TAG: f32 = 32.0;
const IN_A_TAG: f32 = 10.0;
const BETWEEN: f32 = 8.0;
const SIGN: f32 = 16.0;
const CARET: f32 = 12.0;
const WORD: f32 = 20.0;
const SIGN_OF_A_WORD: f32 = 14.0;
const BEFORE_A_WORD: f32 = 6.0;
const GUEST: f32 = 104.0;
const FACE_OF_A_GUEST: f32 = 56.0;
const AROUND_A_GUEST: f32 = 12.0;
const BELOW_THE_FACE: f32 = 6.0;
const STRIP: f32 = 58.0;
const RISES_BY: f32 = 14.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_greeting(&mut self, greeting: &Greeting<M>, rect: Rect, who: u64) {
        match greeting {
            Greeting::Hung(hung) => self.draw_what_hangs(hung, rect, who),
            Greeting::Face(face, _) => self.draw_a_face(face, rect),
            Greeting::Guest(guest) => self.draw_a_guest(guest, rect, who),
            Greeting::Password(password) => self.draw_a_password_pill(password, rect, who),
            Greeting::Tag(tag) => self.draw_a_tag(tag, rect, who),
            Greeting::Word(word) => self.draw_a_word(word, rect),

            Greeting::Refusal(icon, title, text) => {
                self.draw_a_refusal(*icon, title, text, rect);
            }

            Greeting::Arriving(name, inner) => {
                self.on
                    .enter(Entrance::Of(named(("greeting", name))), (0.0, RISES_BY));
                self.draw(inner, rect, who);
                self.on.entered();
            }
        }
    }

    fn draw_what_hangs(&mut self, hung: &Hung<M>, rect: Rect, who: u64) {
        let measure = self.on.measure;
        let mut below = rect.y;

        for (place, (hangs, element)) in hung.column.iter().enumerate() {
            let most = most_of(element, measure).unwrap_or(rect.width);
            let width = wide(element, measure).min(most).min(rect.width).ceil();
            let height = tall(element, width, measure).ceil();
            let top = match hangs {
                Hangs::At(share) => (rect.y + rect.height * share).max(below),
                Hangs::Below(gap) => below + measure.of(*gap),
            };

            let at = Rect::new(
                (rect.x + (rect.width - width) / 2.0).round(),
                top.round(),
                width,
                height,
            );

            self.draw(element, at, named((who, "hung", place)));
            below = at.bottom();
        }

        let from_the_edge = measure.of(FROM_THE_EDGE);
        let mut right = rect.right() - from_the_edge;

        for (place, element) in hung.corner.iter().enumerate().rev() {
            let width = wide(element, measure).min(rect.width).ceil();
            let height = tall(element, width, measure).ceil();

            let at = Rect::new(
                right - width,
                rect.bottom() - from_the_edge - height,
                width,
                height,
            );

            self.draw(element, at, named((who, "corner", place)));
            right = at.x - measure.of(BETWEEN_TAGS);
        }
    }

    fn draw_a_face(&mut self, face: &Face, rect: Rect) {
        let wear = *self.on.wear;
        let ground = mixed(wear.raised, wear.accent, 0.2);
        let radius = rect.height / 2.0;

        match face {
            Face::Picture(picture) => self.on.picture(rect, picture),

            Face::Letter(letter) => {
                let size = if rect.height > self.on.of(FACE_OF_A_GUEST) {
                    Size::Large
                } else {
                    Size::Plain
                };
                let ink = Ink::of(wear.accent_ink, ground).sized(size).bold();

                self.on.fill(rect, ground, radius);
                self.on.middle(rect, &letter.to_string(), ink);
            }
        }
    }

    fn draw_a_guest(&mut self, guest: &Guest<M>, rect: Rect, who: u64) {
        const CORNER: f32 = 12.0;

        let wear = *self.on.wear;
        let radius = self.on.of(CORNER);
        let side = self.on.of(FACE_OF_A_GUEST);
        let chosen = mixed(wear.ground, wear.accent, 0.2);
        let over = mixed(wear.ground, wear.raised, 0.8);

        if guest.is_chosen {
            self.on.fill(rect, chosen, radius);
        }

        let (rest, over) = if guest.is_chosen {
            (chosen, chosen)
        } else {
            (wear.ground, over)
        };

        self.light(who, rect, (rest, over), radius, true);
        self.draw_a_face(
            &guest.face,
            Rect::new(
                (rect.x + (rect.width - side) / 2.0).round(),
                rect.y + self.on.of(AROUND_A_GUEST),
                side,
                side,
            ),
        );

        let named_at = Rect::new(
            rect.x + self.on.of(6.0),
            rect.y + self.on.of(AROUND_A_GUEST) + side + self.on.of(BELOW_THE_FACE),
            rect.width - self.on.of(12.0),
            line_height(Size::Plain, self.on.measure),
        );
        let ground = if guest.is_chosen { chosen } else { over };
        let ink = Ink::of(wear.text, ground).bold_if(guest.is_chosen);

        self.on.middle(named_at, &guest.name, ink);

        if !guest.about.is_empty() {
            let about_at = Rect::new(
                named_at.x,
                named_at.y + named_at.height,
                named_at.width,
                line_height(Size::Small, self.on.measure),
            );
            let quiet = Ink::of(wear.faint, ground).sized(Size::Small);

            self.on.middle(about_at, &guest.about, quiet);
        }

        self.call(who, || {
            Label::named(guest.name.as_str())
                .about(guest.about.as_str())
                .chosen(guest.is_chosen)
        });
        self.target(who, rect, Deed::Say(guest.means.clone()), None);
        self.ring(who, rect);
    }

    fn draw_the_pill(&mut self, rect: Rect, is_focused: bool, tried: Tried) {
        let wear = *self.on.wear;
        let edge = match tried {
            Tried::WasWrong => wear.danger,
            Tried::NotYet if is_focused => mixed(wear.line, wear.accent, 0.5),
            _ => wear.line,
        };
        let (round, thin) = (rect.height / 2.0, self.on.thin());

        self.on.fill(rect, wear.raised, round);
        self.on.border(rect, edge, round, thin);
    }

    fn draw_what_goes_on(
        &mut self,
        pill: Rect,
        entered: Option<M>,
        (is_typed, is_checked): (bool, bool),
        who: u64,
    ) -> Rect {
        const AROUND: f32 = 6.0;
        const ARROW: f32 = 15.0;

        let wear = *self.on.wear;
        let around = self.on.of(AROUND);
        let side = pill.height - 2.0 * around;

        let at = Rect::new(pill.right() - around - side, pill.y + around, side, side);

        if is_checked {
            let turns = self.on.of(ARROW);

            self.on.moving(Moving::Orbit {
                rect: at.centered(turns, turns),
                tint: Tint::solid(wear.accent),
            });
            return at;
        }

        let is_ready = is_typed && entered.is_some();
        let (rest, over) = if is_ready {
            (
                wear.accent,
                mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
            )
        } else {
            (wear.lifted, mixed(wear.lifted, wear.text, 0.08))
        };
        let ink = if is_ready { wear.on_accent } else { wear.faint };

        self.on.fill(at, rest, side / 2.0);

        let go = named((who, "go"));
        let behind = self.light(go, at, (rest, over), side / 2.0, entered.is_some());

        self.on.icon_within(at, ARROW, Icon::Arrow, ink, behind);

        if let Some(entered) = entered {
            let is_reached = self.look.focused == Some(go);

            self.call(go, || {
                Label::named(words::go_on()).untold_unless(is_reached)
            });
            self.target(go, at, Deed::Say(entered), None);
        }

        at
    }

    fn draw_a_password_pill(&mut self, password: &PasswordPill<M>, rect: Rect, who: u64) {
        const ASIDE: f32 = 18.0;
        const EYE: f32 = 16.0;

        let wear = *self.on.wear;
        let PasswordPill {
            typing,
            shows,
            tried,
        } = password;
        let is_focused = self.look.focused == Some(named(("typing", &typing.key)));
        let is_open = !matches!(tried, Tried::IsChecked | Tried::MustWait);

        let entered = typing.entered.clone().filter(|_| is_open);
        let is_typed = !typing.text.is_empty();

        self.draw_the_pill(rect, is_focused, *tried);

        let behind = std::mem::replace(&mut self.behind, wear.bar);
        let field = |until: f32, aside: f32| Rect {
            x: rect.x + aside,
            width: (until - rect.x - aside).max(0.0),
            ..rect
        };
        let aside = self.on.of(ASIDE);
        let taken = SecretTyping {
            entered: entered.clone(),
            ..typing.clone()
        };

        self.take_what_is_secret(&taken, rect, field(rect.right() - rect.height * 2.0, aside));

        let button =
            self.draw_what_goes_on(rect, entered, (is_typed, *tried == Tried::IsChecked), who);
        let eye = Rect {
            x: button.x - button.width,
            ..button
        };

        self.write_secret_in(typing, field(eye.x, aside), is_focused && is_open);

        let sees = named((who, "eye"));
        let (sign, told) = if typing.is_hidden {
            (Icon::Eye, words::show_the_password())
        } else {
            (Icon::EyeShut, words::hide_the_password())
        };
        let under = self.light(sees, eye, (wear.raised, wear.lifted), eye.width / 2.0, true);

        self.on.icon_within(eye, EYE, sign, wear.faint, under);
        self.target(sees, eye, Deed::Say(shows.clone()), None);

        if let Some(target) = self.targets.last_mut() {
            target.told = Some(told.to_owned());
        }

        self.behind = behind;
    }

    fn draw_a_tag(&mut self, tag: &Tag, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = rect.height / 2.0;
        let thin = self.on.thin();
        let is_open = self.raises.is_some() && self.look.raised == self.raises;
        let can_be_pressed = !is_open && self.raises.is_some();

        let rest = if is_open {
            mixed(wear.ground, wear.accent, 0.2)
        } else {
            wear.raised
        };
        let over = mixed(rest, wear.text, 0.08);

        let edge = if is_open {
            mixed(wear.line, wear.accent, 0.5)
        } else {
            wear.line
        };

        self.on.fill(rect, rest, radius);

        let under = self.light(who, rect, (rest, over), radius, can_be_pressed);

        self.on.border(rect, edge, radius, thin);

        if let Some(leaf) = self.raises {
            self.call(who, || Label::named(tag.text.as_str()));
            self.target(who, rect, Deed::Raise(leaf), None);
        } else {
            self.note_words(rect, who, Role::Label, &tag.text);
        }

        let side = self.on.of(SIGN);

        if tag.text.is_empty() {
            if let Some(icon) = tag.icon {
                self.on.icon_within(rect, SIGN, icon, wear.text, under);
            }

            self.ring(who, rect);
            return;
        }

        let mut left = rect.x + self.on.of(IN_A_TAG);

        let sign = Rect {
            x: left,
            width: side,
            ..rect
        };

        if let Some(picture) = &tag.picture {
            self.on.picture_amid(sign, side, picture);
        } else if let Some(icon) = tag.icon {
            self.on.icon_within(sign, SIGN, icon, wear.faint, under);
        }

        if tag.picture.is_some() || tag.icon.is_some() {
            left = sign.right() + self.on.of(BETWEEN);
        }

        let written = Rect {
            x: left,
            width: (rect.right() - left).max(0.0),
            ..rect
        };

        self.on.left(written, &tag.text, Ink::of(wear.text, under));

        if tag.leads {
            let caret = self.on.of(CARET);
            let at = Rect {
                x: rect.right() - self.on.of(IN_A_TAG) - caret,
                width: caret,
                ..rect
            };

            self.on
                .icon_within(at, CARET, Icon::Down, wear.faint, under);
        }

        self.ring(who, rect);
    }

    fn draw_a_word(&mut self, word: &Word, rect: Rect) {
        self.note_words(rect, named(("word", &word.text)), Role::Label, &word.text);

        let colour = self.colour_of(word.tone);
        let is_plain = matches!(word.tone, Tone::Plain | Tone::Faint);

        let ink = Ink::of(colour, self.behind).bold_if(!is_plain);
        let mut left = rect.x;

        if let Some(icon) = word.icon {
            let side = self.on.of(SIGN_OF_A_WORD);
            let at = Rect {
                x: left,
                width: side,
                ..rect
            };

            self.on
                .icon_within(at, SIGN_OF_A_WORD, icon, colour, self.behind);
            left = at.right() + self.on.of(BEFORE_A_WORD);
        }

        self.on.left(
            Rect {
                x: left,
                width: (rect.right() - left).max(0.0),
                ..rect
            },
            &word.text,
            ink,
        );
    }

    fn draw_a_refusal(&mut self, icon: Icon, title: &str, text: &str, rect: Rect) {
        const CORNER: f32 = 12.0;
        const ASIDE: f32 = 14.0;
        const SIGN: f32 = 16.0;

        self.note_words(rect, named(("refused", title)), Role::Heading, title);
        self.note_words(rect, named(("refused", text)), Role::Paragraph, text);

        let wear = *self.on.wear;
        let ground = mixed(wear.ground, wear.warning, 0.13);
        let (radius, aside, side) = (self.on.of(CORNER), self.on.of(ASIDE), self.on.of(SIGN));
        let height = line_height(Size::Plain, self.on.measure);
        let top = (rect.y + (rect.height - 2.0 * height) / 2.0).round();

        let first = Rect::new(rect.x + aside, top, side, height);
        let left = first.right() + self.on.of(9.0);
        let line = |top| Rect::new(left, top, (rect.right() - aside - left).max(0.0), height);

        self.on.fill(rect, ground, radius);
        self.on.icon_within(first, SIGN, icon, wear.warning, ground);
        self.on
            .left(line(top), title, Ink::of(wear.warning, ground).bold());
        self.on
            .left(line(top + height), text, Ink::of(wear.text, ground));
    }
}

fn wide_of_a_guest(measure: &Measure) -> f32 {
    const LETTERS_OF_A_NAME: f32 = 12.0;

    measure
        .of(GUEST)
        .max((measure.plain.width * LETTERS_OF_A_NAME).ceil())
}

fn tall_of_a_guest<M>(guest: &Guest<M>, measure: &Measure) -> f32 {
    let about = if guest.about.is_empty() {
        0.0
    } else {
        line_height(Size::Small, measure)
    };

    measure.of(2.0 * AROUND_A_GUEST + FACE_OF_A_GUEST + BELOW_THE_FACE)
        + line_height(Size::Plain, measure)
        + about
}

pub fn wide_of<M>(greeting: &Greeting<M>, measure: &Measure) -> f32 {
    match greeting {
        Greeting::Hung(_) => f32::MAX,
        Greeting::Face(_, side) => measure.of(*side),
        Greeting::Guest(_) => wide_of_a_guest(measure),

        Greeting::Password(_) | Greeting::Refusal(..) => measure.of(plates::PILL_WIDE),

        Greeting::Tag(tag) if tag.text.is_empty() => measure.of(TAG),

        Greeting::Tag(tag) => {
            let sign = tag.icon.is_some() || tag.picture.is_some();
            let of = |length: f32| measure.of(length);

            let sign = if sign { of(SIGN) + of(BETWEEN) } else { 0.0 };
            let caret = if tag.leads {
                of(BETWEEN) + of(CARET)
            } else {
                0.0
            };

            measure.width_of(&tag.text) + 2.0 * of(IN_A_TAG) + sign + caret
        }

        Greeting::Word(word) => {
            let icon = word.icon.map_or(0.0, |_| {
                measure.of(SIGN_OF_A_WORD) + measure.of(BEFORE_A_WORD)
            });
            let is_bold = !matches!(word.tone, Tone::Plain | Tone::Faint);

            measure.width_as(Size::Plain, is_bold, &word.text).ceil() + icon
        }

        Greeting::Arriving(_, inner) => wide(inner, measure),
    }
}

pub fn tall_of<M>(greeting: &Greeting<M>, width: f32, measure: &Measure) -> f32 {
    match greeting {
        Greeting::Hung(_) => 0.0,
        Greeting::Face(_, side) => measure.of(*side),
        Greeting::Guest(guest) => tall_of_a_guest(guest, measure),
        Greeting::Password(_) => measure.of(plates::PILL),
        Greeting::Refusal(..) => measure.of(STRIP),
        Greeting::Tag(_) => measure.of(TAG),
        Greeting::Word(_) => measure.of(WORD),
        Greeting::Arriving(_, inner) => tall(inner, width, measure),
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Measure, Size};

    use super::{
        AROUND_A_GUEST, BELOW_THE_FACE, FACE_OF_A_GUEST, tall_of_a_guest, wide_of_a_guest,
    };
    use crate::{
        greeting::{Face, Guest},
        page::line_height,
    };

    fn guest(about: &str) -> Guest<()> {
        Guest {
            face: Face::Letter('A'),
            name: "Ada".to_owned(),
            about: about.to_owned(),
            is_chosen: true,
            means: (),
        }
    }

    #[test]
    fn a_guest_has_as_much_room_below_the_last_line_as_above_the_face_at_every_size_of_text() {
        for (wide, tall) in [(8.0, 17.0), (12.0, 26.0)] {
            let measure = Measure::like(1.0, wide, tall);
            let name_ends = AROUND_A_GUEST
                + FACE_OF_A_GUEST
                + BELOW_THE_FACE
                + line_height(Size::Plain, &measure);

            let about_ends = name_ends + line_height(Size::Small, &measure);

            assert_eq!(
                tall_of_a_guest(&guest(""), &measure) - name_ends,
                AROUND_A_GUEST
            );
            assert_eq!(
                tall_of_a_guest(&guest("Signed in"), &measure) - about_ends,
                AROUND_A_GUEST
            );
            assert!(wide_of_a_guest(&measure) >= 12.0 * wide);
        }
    }
}
