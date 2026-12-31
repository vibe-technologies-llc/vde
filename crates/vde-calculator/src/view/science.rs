use vde_sums::Angles;
use vde_toolkit::{Area, Element, Ground, Way, widgets::Icon};

use super::{View, centred, choice, chosen_button};
use crate::{
    app::{Calculator, Message},
    words,
};

#[derive(Clone, Copy)]
struct Sign {
    shown: &'static str,
    writes: &'static str,
    called: fn() -> &'static str,
}

const fn sign(shown: &'static str, writes: &'static str, called: fn() -> &'static str) -> Sign {
    Sign {
        shown,
        writes,
        called,
    }
}

const FIRST: [Sign; 15] = [
    sign("sin", "sin(", words::sine),
    sign("cos", "cos(", words::cosine),
    sign("tan", "tan(", words::tangent),
    sign("ln", "ln(", words::natural_logarithm),
    sign("log", "log(", words::logarithm),
    sign("x²", "²", words::squared),
    sign("xʸ", "^", words::to_the_power),
    sign("√", "√(", words::square_root),
    sign("1/x", "1/(", words::one_over),
    sign("n!", "!", words::factorial),
    sign("π", "π", words::pi),
    sign("e", "e", words::eulers_number),
    sign("(", "(", words::opening_bracket),
    sign(")", ")", words::closing_bracket),
    sign("|x|", "abs(", words::without_its_sign),
];

const SECOND: [Sign; 15] = [
    sign("asin", "asin(", words::inverse_sine),
    sign("acos", "acos(", words::inverse_cosine),
    sign("atan", "atan(", words::inverse_tangent),
    sign("eˣ", "exp(", words::e_to_the_power),
    sign("10ˣ", "10^", words::ten_to_the_power),
    sign("x³", "³", words::cubed),
    sign("root", "root(", words::any_root),
    sign("∛", "cbrt(", words::cube_root),
    sign("log₂", "log2(", words::logarithm_to_two),
    sign("mod", " mod ", words::remainder),
    sign("τ", "τ", words::tau),
    sign("%", "%", words::percent),
    sign("sinh", "sinh(", words::hyperbolic_sine),
    sign("cosh", "cosh(", words::hyperbolic_cosine),
    sign("tanh", "tanh(", words::hyperbolic_tangent),
];

const BESIDE: [usize; 15] = [0, 1, 2, 3, 4, 8, 5, 6, 7, 10, 11, 9, 12, 13, 14];

pub fn below(app: &Calculator) -> View {
    let head = vec![angles(app), second(app), erase()];
    let signs: Vec<Sign> = shown(app).to_vec();

    stacked_with(head, &signs, 5)
}

pub fn beside(app: &Calculator) -> View {
    let all = shown(app);
    let signs: Vec<Sign> = BESIDE.iter().map(|place| all[*place]).collect();
    let head = vec![angles(app), second(app)];

    stacked_with(head, &signs, 3)
}

fn shown(app: &Calculator) -> &'static [Sign; 15] {
    if app.is_second { &SECOND } else { &FIRST }
}

fn stacked_with(head: Vec<View>, signs: &[Sign], across: usize) -> View {
    const APART: f32 = 2.5;

    let rows = signs.chunks(across).map(|row| {
        let keys = row
            .iter()
            .map(|sign| Element::around(APART, APART, key(*sign)))
            .collect();

        Element::Several(Way::Joined, keys)
    });
    let head = Element::around(APART, APART, Element::row(head));

    Element::stacked(std::iter::once(head).chain(rows).collect())
}

fn key(sign: Sign) -> View {
    let area = Area {
        ground: Ground::Button,
        least: 30.0,
        means: Some(Message::Writes(sign.writes)),
        told: Some((sign.called)().to_owned()),
        ..Area::of(format!("key:{}", sign.writes), centred(sign.shown))
    };

    area.into()
}

fn angles(app: &Calculator) -> View {
    let choices = vec![
        choice(words::degrees(), Message::TurnsAngles(Angles::Degrees)),
        choice(words::radians(), Message::TurnsAngles(Angles::Radians)),
    ];
    let chosen = usize::from(app.choices.angles == Angles::Radians);

    Element::Segmented(choices, Some(chosen))
}

fn second(app: &Calculator) -> View {
    chosen_button(
        None,
        words::second_functions(),
        app.is_second,
        Message::TogglesSecond,
    )
    .told(words::second_functions_told())
}

fn erase() -> View {
    Element::icon(Icon::Backspace, Some(Message::Erases)).told(words::erase())
}
