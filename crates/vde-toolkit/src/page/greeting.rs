use vde_aloud::Role;
use vde_core::Rgb;
use vde_widgets::{Entrance, Icon, Ink, Measure, Moving, Rect, Size, Tint, contrast, mixed};

use super::{Deed, OVER_THE_MAIN_ONE, Pen, Touch, line_height, most_of, named, tall, wide};
use crate::{
    element::{Element, SecretTyping, Tone},
    greeting::{Face, Greeting, Guest, Hangs, Hung, Offered, PasswordPill, Song, Tag, Tried, Word},
    heard::Label,
    quick::Square,
    words,
};

const ASIDE: f32 = 18.0;
const FROM_THE_FOOT: f32 = 16.0;
const BAND: f32 = 30.0;
const BETWEEN: f32 = 16.0;
const BETWEEN_THE_FIRST: f32 = 12.0;
const FIELD: f32 = 36.0;
const FIELD_WIDE: f32 = 264.0;
const ROUND: f32 = 7.0;
const SEEN_THROUGH: f32 = 0.92;
const TAG: f32 = 28.0;
const IN_A_TAG: f32 = 9.0;
const AFTER_A_SIGN: f32 = 7.0;
const SIGN: f32 = 16.0;
const SIGN_THAT_TELLS: f32 = 20.0;
const CARET: f32 = 12.0;
const WORD: f32 = 24.0;
const SIGN_OF_A_WORD: f32 = 18.0;
const BEFORE_A_WORD: f32 = 8.0;
const BETWEEN_BARE: f32 = 2.0;
const COVER: f32 = 40.0;
const BESIDE_THE_COVER: f32 = 12.0;
const GUEST: f32 = 104.0;
const FACE_OF_A_GUEST: f32 = 48.0;
const ABOVE_A_FACE: f32 = 12.0;
const BELOW_A_GUEST: f32 = 10.0;
const BELOW_THE_FACE: f32 = 9.0;
const OFFERED: f32 = 30.0;
const STRIP: f32 = 58.0;
const STRIP_WIDE: f32 = 320.0;
const RISES_BY: f32 = 14.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_greeting(&mut self, greeting: &Greeting<M>, rect: Rect, who: u64) {
        match greeting {
            Greeting::Hung(hung) => self.draw_what_hangs(hung, rect, who),
            Greeting::Face(face, _) => self.draw_a_face(face, rect),
            Greeting::Guest(guest) => self.draw_a_guest(guest, rect, who),
            Greeting::Password(password) => self.draw_a_password_pill(password, rect, who),
            Greeting::Name(typing) => self.draw_a_name(typing, rect, who),
            Greeting::Way(name, means) => self.draw_a_way(name, means, rect, who),
            Greeting::Bare(signs) => self.draw_what_is_bare(signs, rect, who),
            Greeting::Song(song) => self.draw_a_song(song, rect),
            Greeting::Offered(offered) => self.draw_what_is_offered(offered, rect, who),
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
        const LEAST_BETWEEN: f32 = 10.0;

        let measure = self.on.measure;
        let least = measure.of(LEAST_BETWEEN);
        let mut below = rect.y;

        for (place, (hangs, element)) in hung.column.iter().enumerate() {
            let most = most_of(element, measure).unwrap_or(rect.width);
            let width = wide(element, measure).min(most).min(rect.width).ceil();
            let height = tall(element, width, measure).ceil();
            let top = match hangs {
                Hangs::At(share) => (rect.y + rect.height * share).max(below + least),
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

        let (aside, between) = (measure.of(ASIDE), measure.of(BETWEEN));
        let foot = rect.bottom() - measure.of(FROM_THE_FOOT);
        let size_of = |element: &Element<M>| {
            let width = wide(element, measure).min(rect.width).ceil();

            (width, tall(element, width, measure).ceil())
        };
        let band_of = |elements: &[Element<M>]| {
            elements
                .iter()
                .map(|element| size_of(element).1)
                .fold(measure.of(BAND), f32::max)
        };
        let placed = |left: f32, (width, height): (f32, f32), band: f32| {
            Rect::new(
                left.round(),
                (foot - band + (band - height) / 2.0).round(),
                width,
                height,
            )
        };
        let band = band_of(&hung.before);
        let mut left = rect.x + aside;

        for (place, element) in hung.before.iter().enumerate() {
            let at = placed(left, size_of(element), band);

            self.draw(element, at, named((who, "before", place)));
            left = at.right() + measure.of(BETWEEN_THE_FIRST);
        }

        let band = band_of(&hung.after);
        let mut right = rect.right() - aside;

        for (place, element) in hung.after.iter().enumerate().rev() {
            let size = size_of(element);
            let at = placed(right - size.0, size, band);

            self.draw(element, at, named((who, "after", place)));
            right = at.x - between;
        }
    }

    fn faint_over_a_picture(&self) -> Rgb {
        const TOWARDS_THE_TEXT: f32 = 0.7;

        mixed(self.on.wear.faint, self.on.wear.text, TOWARDS_THE_TEXT)
    }

    fn share_over_a_picture(&self, of_the_dark: f32) -> f32 {
        const THREEFOLD_ON_LIGHT: f32 = 3.0;

        let wear = self.on.wear;
        let white = Rgb::new(255, 255, 255);

        let is_dark = contrast(white, wear.ground) > contrast(white, wear.text);

        if is_dark {
            of_the_dark
        } else {
            of_the_dark * THREEFOLD_ON_LIGHT
        }
    }

    fn light_over_a_picture(&mut self, who: u64, rect: Rect, can_be_pressed: bool) {
        const POINTED: f32 = 0.035;
        const HELD: f32 = 0.05;

        let radius = self.on.of(ROUND);
        let tint = Tint::solid(self.on.wear.text);
        let touch = if can_be_pressed {
            self.touch_of(who, rect)
        } else {
            Touch::Rest
        };

        for (part, share, is_on) in [
            ("lit", POINTED, touch != Touch::Rest),
            ("held", HELD, touch == Touch::Held),
        ] {
            self.on.moving(Moving::Glow {
                who: named((who, part)),
                rect,
                tint: tint.faded(self.share_over_a_picture(share)),
                radius,
                is_on,
            });
        }
    }

    fn draw_a_face(&mut self, face: &Face, rect: Rect) {
        const ACCENT: f32 = 0.24;
        const LARGEST: f32 = 0.62;

        let wear = *self.on.wear;
        let ground = mixed(wear.raised, wear.accent, ACCENT);
        let radius = rect.height / 2.0;

        match face {
            Face::Picture(picture) => self.on.picture(rect, picture),

            Face::Letters(letters) => {
                let is_roomy = self.on.measure.large.height <= rect.height * LARGEST;
                let size = if is_roomy { Size::Large } else { Size::Plain };
                let is_high = vde_theme::contrast(wear.text, wear.lifted) >= 11.0;
                let needed = if is_high { 9.0 } else { 4.6 };
                let colour = if vde_theme::contrast(wear.accent_ink, ground) >= needed {
                    wear.accent_ink
                } else {
                    wear.text
                };

                let ink = Ink::of(colour, ground).sized(size).bold();

                self.on.fill(rect, ground, radius);
                self.on.middle(rect, letters, ink);
            }
        }
    }

    fn draw_a_guest(&mut self, guest: &Guest<M>, rect: Rect, who: u64) {
        const CORNER: f32 = 10.0;
        const CHOSEN: f32 = 0.025;
        const BESIDE_THE_NAME: f32 = 6.0;

        let wear = *self.on.wear;
        let radius = self.on.of(CORNER);
        let side = self.on.of(FACE_OF_A_GUEST);

        if guest.is_chosen {
            let share = self.share_over_a_picture(CHOSEN);

            self.on.faded(rect, wear.text, share, radius);
        }

        self.light_over_a_picture(who, rect, !guest.is_chosen);
        self.draw_a_face(
            &guest.face,
            Rect::new(
                (rect.x + (rect.width - side) / 2.0).round(),
                rect.y + self.on.of(ABOVE_A_FACE),
                side,
                side,
            ),
        );

        let beside = self.on.of(BESIDE_THE_NAME);
        let named_at = Rect::new(
            rect.x + beside,
            rect.y + self.on.of(ABOVE_A_FACE) + side + self.on.of(BELOW_THE_FACE),
            rect.width - 2.0 * beside,
            line_height(Size::Plain, self.on.measure),
        );
        let ink = Ink::of(wear.text, self.behind).bold_if(guest.is_chosen);

        self.on.middle(named_at, &guest.name, ink);

        if !guest.about.is_empty() {
            let about_at = Rect::new(
                named_at.x,
                named_at.bottom(),
                named_at.width,
                line_height(Size::Small, self.on.measure),
            );
            let quiet = Ink::of(self.faint_over_a_picture(), self.behind).small();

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

    fn ground_over_a_picture(&self) -> Rgb {
        mixed(self.on.wear.ground, self.on.wear.raised, 0.5)
    }

    fn draw_the_field(&mut self, rect: Rect, is_focused: bool, tried: Tried) -> Rgb {
        let wear = *self.on.wear;
        let ground = self.ground_over_a_picture();
        let (edge, width) = match tried {
            Tried::WasWrong => (wear.danger, 2.0),
            Tried::NotYet if is_focused => (wear.accent_ink, 1.5),
            _ => (wear.line, 1.0),
        };
        let radius = self.on.of(ROUND);
        let width = (width * self.on.measure.scale).max(1.0);

        self.on.faded(rect, ground, SEEN_THROUGH, radius);
        self.on.border(rect, edge, radius, width);
        ground
    }

    fn draw_what_goes_on(
        &mut self,
        field: Rect,
        entered: Option<M>,
        (is_typed, is_checked): (bool, bool),
        who: u64,
    ) -> Rect {
        const AROUND: f32 = 5.0;
        const ARROW: f32 = 16.0;
        const CORNER: f32 = 6.0;

        let wear = *self.on.wear;
        let ground = self.ground_over_a_picture();
        let around = self.on.of(AROUND);
        let side = field.height - 2.0 * around;
        let radius = self.on.of(CORNER);

        let at = Rect::new(field.right() - around - side, field.y + around, side, side);

        if is_checked {
            let turns = self.on.of(ARROW);

            self.on.moving(Moving::Orbit {
                rect: at.centered(turns, turns),
                tint: Tint::solid(wear.accent),
            });
            return at;
        }

        let is_ready = is_typed && entered.is_some();
        let (rest, over, ink) = if is_ready {
            (
                wear.accent,
                mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
                wear.on_accent,
            )
        } else {
            (ground, wear.lifted, wear.faint)
        };

        if is_ready {
            self.on.fill(at, rest, radius);
        }

        let go = named((who, "go"));
        let behind = self.light(go, at, (rest, over), radius, is_ready);

        self.on.icon_within(at, ARROW, Icon::Arrow, ink, behind);

        if let Some(entered) = entered {
            let is_reached = self.look.focused == Some(go);

            self.call(go, || {
                Label::named(words::go_on()).untold_unless(is_reached)
            });
            self.target(go, at, Deed::Say(entered), None);
            self.ring(go, at);
        }

        at
    }

    fn draw_what_leads_a_field(&mut self, icon: Option<Icon>, rect: Rect, ground: Rgb) -> f32 {
        const INSIDE: f32 = 10.0;

        let inside = self.on.of(INSIDE);

        let Some(icon) = icon else {
            return inside;
        };
        let sign = Rect {
            x: rect.x + inside,
            width: self.on.of(SIGN),
            ..rect
        };
        let faint = self.on.wear.faint;

        self.on.icon_within(sign, SIGN, icon, faint, ground);
        sign.right() + self.on.of(BEFORE_A_WORD) - rect.x
    }

    fn write_in_the_field(
        &mut self,
        typing: &SecretTyping<M>,
        field: Rect,
        is_focused: bool,
        tried: Tried,
    ) {
        if tried != Tried::WasWrong || !typing.text.is_empty() {
            self.write_secret_in(typing, field, is_focused);
            return;
        }

        let after_the_caret = self.on.of(4.0);
        let danger = self.on.wear.danger;
        let untold = SecretTyping {
            unless_typed: String::new(),
            ..typing.clone()
        };

        self.write_secret_in(&untold, field, is_focused);
        self.on.left(
            Rect {
                x: field.x + after_the_caret,
                width: (field.width - after_the_caret).max(0.0),
                ..field
            },
            &typing.unless_typed,
            Ink::of(danger, self.behind),
        );
    }

    fn draw_a_password_pill(&mut self, password: &PasswordPill<M>, rect: Rect, who: u64) {
        const EYE: f32 = 17.0;
        const BESIDE_THE_ARROW: f32 = 3.0;
        const CORNER: f32 = 6.0;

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

        let ground = self.draw_the_field(rect, is_focused, *tried);
        let behind = std::mem::replace(&mut self.behind, ground);
        let aside = self.draw_what_leads_a_field(typing.icon, rect, ground);
        let field = |until: f32| Rect {
            x: rect.x + aside,
            width: (until - rect.x - aside).max(0.0),
            ..rect
        };

        let taken = SecretTyping {
            entered: entered.clone(),
            ..typing.clone()
        };

        self.take_what_is_secret(&taken, rect, field(rect.right() - 2.0 * rect.height));

        let button =
            self.draw_what_goes_on(rect, entered, (is_typed, *tried == Tried::IsChecked), who);
        let eye = button.moved(-button.width - self.on.of(BESIDE_THE_ARROW), 0.0);

        self.write_in_the_field(typing, field(eye.x), is_focused && is_open, *tried);

        if is_typed {
            let sees = named((who, "eye"));
            let (sign, told) = if typing.is_hidden {
                (Icon::Eye, words::show_the_password())
            } else {
                (Icon::EyeShut, words::hide_the_password())
            };
            let radius = self.on.of(CORNER);

            let under = self.light(sees, eye, (ground, wear.lifted), radius, true);

            self.on.icon_within(eye, EYE, sign, wear.faint, under);
            self.target(sees, eye, Deed::Say(shows.clone()), None);
            self.ring(sees, eye);

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(told.to_owned());
            }
        }

        self.behind = behind;
    }

    fn draw_a_name(&mut self, typing: &SecretTyping<M>, rect: Rect, who: u64) {
        let is_focused = self.look.focused == Some(named(("typing", &typing.key)));
        let ground = self.draw_the_field(rect, is_focused, Tried::NotYet);
        let behind = std::mem::replace(&mut self.behind, ground);

        let aside = self.draw_what_leads_a_field(typing.icon, rect, ground);
        let field = Rect {
            x: rect.x + aside,
            width: (rect.width - aside - rect.height).max(0.0),
            ..rect
        };

        self.take_what_is_secret(typing, rect, field);
        self.write_secret_in(typing, field, is_focused);
        self.draw_what_goes_on(
            rect,
            typing.entered.clone(),
            (!typing.text.is_empty(), false),
            who,
        );
        self.behind = behind;
    }

    fn draw_a_way(&mut self, name: &str, means: &M, rect: Rect, who: u64) {
        let ink = Ink::of(self.on.wear.text, self.behind);

        self.light_over_a_picture(who, rect, true);
        self.on.middle(rect, name, ink);
        self.call(who, || Label::named(name));
        self.target(who, rect, Deed::Say(means.clone()), None);
        self.ring(who, rect);
    }

    fn draw_what_is_bare(&mut self, signs: &[Square<M>], rect: Rect, who: u64) {
        const LARGE: f32 = 18.0;
        const HALF: f32 = 0.5;

        let wear = *self.on.wear;
        let side = rect.height;
        let step = side + self.on.of(BETWEEN_BARE);

        for (place, sign) in signs.iter().enumerate() {
            let at = Rect::new(rect.x + step * place as f32, rect.y, side, side);
            let each = named((who, "bare", place));
            let (ink, size) = match sign.icon {
                _ if sign.means.is_none() => (mixed(self.behind, wear.text, HALF), SIGN),
                Icon::Playing | Icon::Paused => (wear.text, LARGE),
                Icon::Left | Icon::Right => (self.faint_over_a_picture(), SIGN),
                _ => (wear.text, SIGN),
            };

            self.light_over_a_picture(each, at, sign.means.is_some());
            self.on.icon_within(at, size, sign.icon, ink, self.behind);

            if let Some(means) = &sign.means {
                self.call(each, || Label::named(sign.told.as_str()));
                self.target(each, at, Deed::Say(means.clone()), None);

                if let Some(target) = self.targets.last_mut() {
                    target.told = Some(sign.told.clone());
                }

                self.ring(each, at);
            }
        }
    }

    fn draw_a_song(&mut self, song: &Song, rect: Rect) {
        const WITHOUT_A_COVER: f32 = 18.0;

        let wear = *self.on.wear;
        let side = self.on.of(COVER);
        let cover = Rect {
            width: side,
            ..rect
        }
        .centered(side, side);

        if let Some(picture) = &song.cover {
            self.on.picture(cover, picture);
        } else {
            let ground = self.ground_over_a_picture();
            let radius = self.on.of(ROUND);

            self.on.faded(cover, ground, SEEN_THROUGH, radius);
            self.on
                .icon_within(cover, WITHOUT_A_COVER, Icon::Music, wear.faint, ground);
        }

        let (first, second) = (
            line_height(Size::Plain, self.on.measure),
            line_height(Size::Small, self.on.measure),
        );
        let left = cover.right() + self.on.of(BESIDE_THE_COVER);

        let title = Rect::new(
            left,
            (rect.y + (rect.height - first - second) / 2.0).round(),
            (rect.right() - left).max(0.0),
            first,
        );
        let by = Rect {
            y: title.bottom(),
            height: second,
            ..title
        };
        let quiet = Ink::of(self.faint_over_a_picture(), self.behind).small();

        self.note_words(
            title,
            named(("song", &song.title)),
            Role::Label,
            &song.title,
        );
        self.on
            .left(title, &song.title, Ink::of(wear.text, self.behind).bold());
        self.on.left(by, &song.by, quiet);

        if !song.title.is_empty()
            && self.on.measure.width_as(Size::Plain, true, &song.title) > title.width
        {
            self.target(
                named(("song-title", &song.title)),
                title,
                Deed::Nothing,
                None,
            );

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(song.title.clone());
            }
        }

        if !song.by.is_empty() && self.on.measure.width_as(Size::Small, false, &song.by) > by.width
        {
            self.target(named(("song-by", &song.by)), by, Deed::Nothing, None);

            if let Some(target) = self.targets.last_mut() {
                target.told = Some(song.by.clone());
            }
        }
    }

    fn draw_what_is_offered(&mut self, offered: &Offered<M>, rect: Rect, who: u64) {
        const INSIDE: f32 = 10.0;
        const PLACE: f32 = 18.0;
        const TICK: f32 = 15.0;
        const CORNER: f32 = 6.0;
        const POINTED: f32 = 0.07;

        let wear = *self.on.wear;
        let rest = self.behind;
        let radius = self.on.of(CORNER);

        let behind = self.light(
            who,
            rect,
            (rest, mixed(rest, wear.text, POINTED)),
            radius,
            true,
        );

        let inside = self.on.of(INSIDE);
        let sign = Rect {
            x: rect.x + inside,
            width: self.on.of(PLACE),
            ..rect
        };

        let name = Rect {
            x: sign.right() + inside,
            width: (rect.right() - sign.right() - 2.0 * inside).max(0.0),
            ..rect
        };

        if offered.is_chosen {
            self.on
                .icon_within(sign, TICK, Icon::Check, wear.accent_ink, behind);
        } else if let Some(picture) = &offered.picture {
            let side = self.on.of(SIGN);

            self.on.picture_amid(sign, side, picture);
        } else {
            self.on
                .icon_within(sign, SIGN, offered.icon, wear.faint, behind);
        }

        self.on
            .left(name, &offered.name, Ink::of(wear.text, behind));
        self.call(who, || {
            Label::named(offered.name.as_str()).chosen(offered.is_chosen)
        });
        self.target(who, rect, Deed::Say(offered.means.clone()), None);
        self.ring(who, rect);
    }

    fn draw_a_tag(&mut self, tag: &Tag, rect: Rect, who: u64) {
        const OPEN: f32 = 0.05;

        let wear = *self.on.wear;
        let is_pressed_to_open = self.raises.is_some();
        let is_open = is_pressed_to_open && self.look.raised == self.raises;

        if is_open {
            let radius = self.on.of(ROUND);

            let share = self.share_over_a_picture(OPEN);

            self.on.faded(rect, wear.text, share, radius);
        }

        self.light_over_a_picture(who, rect, is_pressed_to_open && !is_open);

        if let Some(leaf) = self.raises {
            self.call(who, || Label::named(tag.text.as_str()));
            self.target(who, rect, Deed::Raise(leaf), None);
        } else if !tag.text.is_empty() {
            self.note_words(rect, who, Role::Label, &tag.text);
        }

        if tag.text.is_empty() {
            if let Some(icon) = tag.icon {
                self.on
                    .icon_within(rect, SIGN_OF_A_WORD, icon, wear.text, self.behind);
            }

            self.ring(who, rect);
            return;
        }

        let (size, ink, inside) = if is_pressed_to_open {
            (SIGN, self.faint_over_a_picture(), self.on.of(IN_A_TAG))
        } else {
            (SIGN_THAT_TELLS, wear.text, 0.0)
        };
        let side = self.on.of(size);

        let sign = Rect {
            x: rect.x + inside,
            width: side,
            ..rect
        };
        let mut left = sign.x;

        if let Some(picture) = &tag.picture {
            self.on.picture_amid(sign, side, picture);
        } else if let Some(icon) = tag.icon {
            self.on.icon_within(sign, size, icon, ink, self.behind);
        }

        if tag.picture.is_some() || tag.icon.is_some() {
            left = sign.right() + self.on.of(AFTER_A_SIGN);
        }

        let caret = self.on.of(CARET);
        let end = if tag.leads {
            rect.right() - inside - caret - self.on.of(AFTER_A_SIGN)
        } else {
            rect.right() - inside
        };
        let written = Rect {
            x: left,
            width: (end - left).max(0.0),
            ..rect
        };

        self.on
            .left(written, &tag.text, Ink::of(wear.text, self.behind));

        if tag.leads {
            let at = Rect {
                x: rect.right() - inside - caret,
                width: caret,
                ..rect
            };

            self.on.icon_within(at, CARET, Icon::Down, ink, self.behind);
        }

        self.ring(who, rect);
    }

    fn draw_a_word(&mut self, word: &Word, rect: Rect) {
        self.note_words(rect, named(("word", &word.text)), Role::Label, &word.text);

        let colour = match word.tone {
            Tone::Faint => self.faint_over_a_picture(),
            tone => self.colour_of(tone),
        };
        let written = match word.tone {
            Tone::Warning => self.on.wear.text,
            _ => colour,
        };

        let ink = Ink::of(written, self.behind);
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
        const CORNER: f32 = 9.0;
        const ASIDE: f32 = 14.0;
        const SIGN: f32 = 16.0;

        self.note_words(rect, named(("refused", title)), Role::Heading, title);
        self.note_words(rect, named(("refused", text)), Role::Paragraph, text);

        let wear = *self.on.wear;
        let ground = self.ground_over_a_picture();
        let (radius, aside, side) = (self.on.of(CORNER), self.on.of(ASIDE), self.on.of(SIGN));
        let height = line_height(Size::Plain, self.on.measure);

        let left = rect.x + aside + side + self.on.of(9.0);
        let across = (rect.right() - aside - left).max(1.0);
        let title_lines = self.on.measure.wrapped_as(vde_widgets::Wrapping {
            text: title,
            size: Size::Plain,
            is_bold: true,
            across,
            most: 6,
        });
        let text_lines = self.on.measure.wrapped_as(vde_widgets::Wrapping {
            text,
            size: Size::Plain,
            is_bold: false,
            across,
            most: 6,
        });

        let total = (title_lines.len() + text_lines.len()).max(1) as f32 * height;
        let mut top = (rect.y + (rect.height - total) / 2.0).round();

        let first = Rect::new(rect.x + aside, top, side, height);

        self.on.faded(rect, ground, SEEN_THROUGH, radius);
        self.on.icon_within(first, SIGN, icon, wear.warning, ground);

        for line in title_lines.iter() {
            self.on.left(
                Rect::new(left, top, across, height),
                line,
                Ink::of(wear.text, ground).bold(),
            );
            top += height;
        }

        for line in text_lines.iter() {
            self.on.left(
                Rect::new(left, top, across, height),
                line,
                Ink::of(wear.faint, ground),
            );
            top += height;
        }
    }
}

fn wide_of_a_guest(measure: &Measure) -> f32 {
    const LETTERS_OF_A_NAME: f32 = 12.0;

    measure
        .of(GUEST)
        .max((measure.plain.width * LETTERS_OF_A_NAME).ceil())
}

fn tall_of_a_guest<M>(guest: &Guest<M>, measure: &Measure) -> f32 {
    let about = if guest.about.is_empty() && !guest.is_beside_more {
        0.0
    } else {
        line_height(Size::Small, measure)
    };

    measure.of(ABOVE_A_FACE + FACE_OF_A_GUEST + BELOW_THE_FACE + BELOW_A_GUEST)
        + line_height(Size::Plain, measure)
        + about
}

pub fn wide_of<M>(greeting: &Greeting<M>, measure: &Measure) -> f32 {
    match greeting {
        Greeting::Hung(_) => f32::MAX,
        Greeting::Face(_, side) => measure.of(*side),
        Greeting::Guest(_) => wide_of_a_guest(measure),

        Greeting::Password(_) | Greeting::Name(_) => measure.of(FIELD_WIDE),
        Greeting::Refusal(..) => measure.of(STRIP_WIDE),

        Greeting::Way(name, _) => measure.width_of(name).ceil() + 2.0 * measure.of(IN_A_TAG),

        Greeting::Bare(signs) => {
            let between = measure.of(BETWEEN_BARE) * signs.len().saturating_sub(1) as f32;

            measure.of(BAND) * signs.len() as f32 + between
        }

        Greeting::Song(song) => {
            const WIDEST: f32 = 200.0;

            let words = measure
                .width_as(Size::Plain, true, &song.title)
                .max(measure.width_in(Size::Small, &song.by))
                .ceil()
                .min(measure.of(WIDEST));

            measure.of(COVER) + measure.of(BESIDE_THE_COVER) + words
        }

        Greeting::Offered(_) => f32::MAX,

        Greeting::Tag(tag) if tag.text.is_empty() => measure.of(BAND),

        Greeting::Tag(tag) => {
            let of = |length: f32| measure.of(length);
            let has_a_sign = tag.icon.is_some() || tag.picture.is_some();
            let (sign, inside) = if tag.leads {
                (SIGN, IN_A_TAG)
            } else {
                (SIGN_THAT_TELLS, 0.0)
            };

            let sign = if has_a_sign {
                of(sign) + of(AFTER_A_SIGN)
            } else {
                0.0
            };
            let caret = if tag.leads {
                of(AFTER_A_SIGN) + of(CARET)
            } else {
                0.0
            };

            measure.width_of(&tag.text).ceil() + 2.0 * of(inside) + sign + caret
        }

        Greeting::Word(word) => {
            let icon = word.icon.map_or(0.0, |_| {
                measure.of(SIGN_OF_A_WORD) + measure.of(BEFORE_A_WORD)
            });

            measure.width_of(&word.text).ceil() + icon
        }

        Greeting::Arriving(_, inner) => wide(inner, measure),
    }
}

pub fn tall_of<M>(greeting: &Greeting<M>, width: f32, measure: &Measure) -> f32 {
    match greeting {
        Greeting::Hung(_) => 0.0,
        Greeting::Face(_, side) => measure.of(*side),
        Greeting::Guest(guest) => tall_of_a_guest(guest, measure),
        Greeting::Password(_) | Greeting::Name(_) => measure.of(FIELD),
        Greeting::Bare(_) => measure.of(BAND),
        Greeting::Song(_) => measure.of(COVER),
        Greeting::Offered(_) => measure.of(OFFERED),

        Greeting::Refusal(_, title, text) => {
            let across = (width - measure.of(28.0 + 16.0 + 9.0)).max(1.0);
            let lines = measure
                .wrapped_as(vde_widgets::Wrapping {
                    text: title,
                    size: Size::Plain,
                    is_bold: true,
                    across,
                    most: 6,
                })
                .len()
                + measure
                    .wrapped_as(vde_widgets::Wrapping {
                        text,
                        size: Size::Plain,
                        is_bold: false,
                        across,
                        most: 6,
                    })
                    .len();

            measure
                .of(STRIP)
                .max(lines as f32 * line_height(Size::Plain, measure) + measure.of(16.0))
        }

        Greeting::Tag(tag) if tag.text.is_empty() => measure.of(BAND),
        Greeting::Way(..) | Greeting::Tag(_) => measure.of(TAG),
        Greeting::Word(_) => measure.of(WORD),
        Greeting::Arriving(_, inner) => tall(inner, width, measure),
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::{Measure, Size};

    use super::{
        ABOVE_A_FACE, BELOW_A_GUEST, BELOW_THE_FACE, FACE_OF_A_GUEST, tall_of_a_guest,
        wide_of_a_guest,
    };
    use crate::{
        greeting::{Face, Guest},
        page::line_height,
    };

    fn guest(about: &str) -> Guest<()> {
        Guest {
            face: Face::of_a_name("Ada"),
            name: "Ada".to_owned(),
            about: about.to_owned(),
            is_beside_more: false,
            is_chosen: true,
            means: (),
        }
    }

    #[test]
    fn a_guest_has_the_same_room_below_the_last_line_at_every_size_of_text() {
        for (wide, tall) in [(8.0, 17.0), (12.0, 26.0)] {
            let measure = Measure::like(1.0, wide, tall);
            let name_ends = ABOVE_A_FACE
                + FACE_OF_A_GUEST
                + BELOW_THE_FACE
                + line_height(Size::Plain, &measure);

            let about_ends = name_ends + line_height(Size::Small, &measure);

            assert_eq!(
                tall_of_a_guest(&guest(""), &measure) - name_ends,
                BELOW_A_GUEST
            );
            assert_eq!(
                tall_of_a_guest(&guest("Signed in"), &measure) - about_ends,
                BELOW_A_GUEST
            );
            assert!(wide_of_a_guest(&measure) >= 12.0 * wide);
        }
    }
}
