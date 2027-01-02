use vde_core::Rgb;
use vde_widgets::{
    Glider, Icon, Ink, Measure, Number, Rect, Size, TextField, draw_field, mixed, named, track_of,
};

use super::{Deed, Field, Pen, RADIUS, Typed};
use crate::{
    element::{Spinner, Stepper, Turned, key_of_a_value},
    heard::Label,
};

const SIGN: f32 = 28.0;
const BESIDE_THE_VALUE: f32 = 8.0;
const CARET: f32 = 2.0;

struct TypedNumber {
    written: TextField,
    unit: String,
}

impl TypedNumber {
    fn wide(&self, measure: &Measure) -> f32 {
        (measure.width_of(&self.written.text) + measure.width_of(&self.unit)).ceil()
            + measure.of(CARET)
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_stepper(&mut self, stepper: &Stepper<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let [earlier, value, later] = self.parts_of_a_stepper(rect);
        let island = self.on.island_within(rect);

        self.on.fill(rect, wear.lifted, radius);
        self.draw_a_step(earlier, (who, 1), Some((stepper.wheeled)(1)));
        self.draw_the_value(stepper, value, who);
        self.draw_a_step(later, (who, -1), Some((stepper.wheeled)(-1)));

        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            self.on.ring(Glider::Ring, rect, radius);
        }

        self.on.island_to(island);
    }

    fn parts_of_a_stepper(&self, rect: Rect) -> [Rect; 3] {
        let side = self.on.of(SIGN).min(rect.width / 3.0);

        let earlier = Rect {
            width: side,
            ..rect
        };
        let later = Rect {
            x: rect.right() - side,
            ..earlier
        };

        let value = Rect {
            x: earlier.right(),
            width: (later.x - earlier.right()).max(0.0),
            ..rect
        };

        [earlier, value, later]
    }

    pub(super) fn draw_the_spinner(&mut self, spinner: &Spinner<M>, rect: Rect) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let who = named(("typing", &spinner.key));
        let number = spinner.number;
        let [earlier, value, later] = self.parts_of_a_stepper(rect);
        let island = self.on.island_within(rect);

        let less =
            (number.value > number.least).then(|| (spinner.said)(number.stepped(-1.0).value));
        let more = (number.value < number.most).then(|| (spinner.said)(number.stepped(1.0).value));

        let first = self.targets.len();

        self.on.fill(rect, wear.lifted, radius);
        self.draw_a_step(earlier, (who, 1), less);
        self.draw_what_is_spun(spinner, value, who);
        self.draw_a_step(later, (who, -1), more);

        for target in &mut self.targets[first..] {
            target.wheeled = Some(spinner.wheeled.clone());
        }

        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            self.on.ring(Glider::Ring, rect, radius);
        }

        self.on.island_to(island);
    }

    fn draw_what_is_spun(&mut self, spinner: &Spinner<M>, at: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let lit = lit_on_a_control(self.on.wear);
        let is_focused = self.look.focused == Some(who);
        let is_pointed = self.is_pointed(at);

        let behind = if is_pointed { lit } else { wear.lifted };

        let typed = self.number_typed(&spinner.key, &spinner.number, is_focused);

        self.on.glow(("spun", who), at, lit, radius, is_pointed);

        let field = self.draw_the_number(&typed, at, is_focused, behind);

        let deed = Deed::Type {
            key: spinner.key.clone(),
            field,
            size: Size::Plain,
            is_bold: false,
            typed: Typed::Number {
                number: spinner.number,
                said: spinner.said.clone(),
            },
            entered: None,
        };

        self.call(who, || Label::named(spinner.name.as_str()));
        self.target(who, at, deed, None);
    }

    fn number_typed(&self, key: &str, number: &Number, is_focused: bool) -> TypedNumber {
        match self.look.fields.get(key) {
            Some(Field::Plain(written)) if is_focused => TypedNumber {
                written: written.clone(),
                unit: number.unit_beside(),
            },

            _ => TypedNumber {
                written: TextField::with(&number.shown()),
                unit: String::new(),
            },
        }
    }

    fn draw_the_number(
        &mut self,
        typed: &TypedNumber,
        at: Rect,
        is_focused: bool,
        behind: Rgb,
    ) -> Rect {
        let wide = typed.wide(self.on.measure);
        let whole = at.centered(wide.min(at.width), at.height);
        let beside = self.on.measure.width_of(&typed.unit).ceil();
        let unit = Ink::of(self.on.wear.faint, behind);

        let field = Rect {
            width: (whole.width - beside).max(0.0),
            ..whole
        };

        draw_field(&typed.written, field, "", is_focused, behind, self.on);
        self.on.right(whole, &typed.unit, unit);
        field
    }

    pub(super) fn draw_the_value_of_a_slider(
        &mut self,
        (of, name): (&str, &str),
        number: &Number,
        said: &Turned<M, f64>,
        control: Rect,
    ) {
        const AROUND: f32 = 6.0;
        const TALL: f32 = 26.0;

        let key = key_of_a_value((of, name), number);
        let who = named(("typing", &key));
        let is_focused = self.look.focused == Some(who);
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);

        let typed = self.number_typed(&key, number, is_focused);
        let wide = typed.wide(self.on.measure);
        let most = control.right() - track_of(control, number, self.on.measure).right();

        let box_wide = (wide + 2.0 * self.on.of(AROUND)).min(most);
        let tall = self.on.of(TALL).min(control.height);

        let at = Rect::new(
            control.right() - box_wide + self.on.of(AROUND + CARET),
            control.y + ((control.height - tall) / 2.0).round(),
            box_wide,
            tall,
        );
        let is_pointed = self.is_pointed(at);
        let behind = if is_pointed || is_focused {
            wear.lifted
        } else {
            self.behind
        };

        self.on.glow(
            ("value", who),
            at,
            wear.lifted,
            radius,
            is_pointed || is_focused,
        );

        if is_focused {
            self.on.border(at, wear.accent, radius, self.on.thin());
        }

        let field = self.draw_the_number(&typed, at, is_focused, behind);

        let deed = Deed::Type {
            key,
            field,
            size: Size::Plain,
            is_bold: false,
            typed: Typed::Number {
                number: *number,
                said: said.clone(),
            },
            entered: None,
        };

        self.call(who, || Label::named(name).untold_unless(false));
        self.target(who, at, deed, None);

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
    }

    fn draw_a_step(&mut self, at: Rect, (of, notches): (u64, i32), means: Option<M>) {
        const DIPS_BY: f32 = 2.0;
        const SIDE: f32 = 12.0;
        const HALF_WAY: f32 = 0.5;

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let who = named((of, "step", notches));
        let lit = lit_on_a_control(self.on.wear);

        let is_pointed = means.is_some() && self.is_pointed(at);
        let is_held = is_pointed && self.look.held == Some(who);

        let ink = match &means {
            _ if is_pointed => wear.text,
            Some(_) => wear.faint,
            None => mixed(wear.lifted, wear.faint, HALF_WAY),
        };
        let side = if is_held { SIDE - DIPS_BY } else { SIDE };
        let icon = if notches > 0 { Icon::Minus } else { Icon::Plus };

        let behind = self.light(who, at, (wear.lifted, lit), radius, means.is_some());

        self.on.icon_within(at, side, icon, ink, behind);

        if let Some(means) = means {
            self.call(who, || Label::default().untold_unless(false));
            self.target(who, at, Deed::Repeat(means), None);

            if let Some(target) = self.targets.last_mut() {
                target.is_passed_by_keys = true;
            }
        }
    }

    fn draw_the_value(&mut self, stepper: &Stepper<M>, at: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let lit = lit_on_a_control(self.on.wear);

        let is_open = self.look.raised == Some(stepper.leaf);

        let ink = if is_open { wear.accent_ink } else { wear.text };
        let behind = self.light(who, at, (wear.lifted, lit), radius, true);

        self.on
            .middle(at, &stepper.text, Ink::of(ink, behind).bold_if(is_open));

        self.call(who, || {
            Label::named(stepper.name.as_str()).about(stepper.text.as_str())
        });
        self.target(
            who,
            at,
            Deed::Spin {
                leaf: stepper.leaf,
                wheeled: stepper.wheeled.clone(),
            },
            None,
        );

        if let Some(target) = self.targets.last_mut() {
            target.wheeled = Some(stepper.wheeled.clone());
        }
    }
}

pub fn wide_of_a_stepper<M>(stepper: &Stepper<M>, measure: &Measure) -> f32 {
    const VALUE: f32 = 52.0;
    const WITH_HALVES: f32 = 72.0;

    let least = if stepper.text.chars().any(char::is_alphabetic) {
        WITH_HALVES
    } else {
        VALUE
    };
    let written = measure.width_of(&stepper.text).ceil() + 2.0 * measure.of(BESIDE_THE_VALUE);

    2.0 * measure.of(SIGN) + measure.of(least).max(written)
}

pub fn wide_of_a_spinner<M>(spinner: &Spinner<M>, measure: &Measure) -> f32 {
    const LEAST: f32 = 52.0;

    let number = spinner.number;
    let widest = [number.value, number.least, number.most]
        .map(|value| measure.width_of(&number.at(value).shown()).ceil())
        .into_iter()
        .fold(0.0, f32::max);

    2.0 * measure.of(SIGN)
        + measure
            .of(LEAST)
            .max(widest + 2.0 * measure.of(BESIDE_THE_VALUE))
}

fn lit_on_a_control(wear: &vde_theme::Wear) -> Rgb {
    const POINTED: f32 = 0.09;

    mixed(wear.lifted, wear.text, POINTED)
}
