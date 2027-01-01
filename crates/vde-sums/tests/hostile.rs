use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};
use vde_sums::{Angles, DecimalMark, Trouble, Ways, looks_like_a_sum, reckoned};

const WAYS: [Ways; 2] = [
    Ways {
        decimal_mark: DecimalMark::Point,
        angles: Angles::Degrees,
        ..Ways::USUAL
    },
    Ways {
        decimal_mark: DecimalMark::Comma,
        angles: Angles::Radians,
        ..Ways::USUAL
    },
];

fn filled(piece: &str, last: &str) -> String {
    let room = 1000 - last.len();

    piece.repeat(room / piece.len()) + last
}

fn worked() -> Duration {
    Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).unwrap()
}

fn ends_soon(text: &str) {
    const SOON: Duration = Duration::from_secs(2);

    for ways in &WAYS {
        let before = worked();

        looks_like_a_sum(text);

        let outcome = reckoned(text, ways);

        let taken = worked().saturating_sub(before);

        if let Err(trouble) = outcome {
            assert!(text.get(trouble.at()).is_some(), "{text}: {trouble:?}");
        }

        assert!(taken < SOON, "{taken:?} for {text}");
    }
}

#[test]
fn a_sum_too_long_or_too_deep_is_refused() {
    let long = "1+".repeat(5000);
    let brackets = "(".repeat(5000);

    for text in [long, brackets, "é".repeat(600)] {
        assert!(matches!(
            reckoned(&text, &WAYS[0]),
            Err(Trouble::TooLong { .. })
        ));
        assert!(!looks_like_a_sum(&text));
    }

    for text in [
        filled("(", "1"),
        filled("-", "1"),
        filled("√", "4"),
        filled("2^", "2"),
        filled("2^-", "2"),
        filled("not ", "1"),
        filled("sin ", "1"),
        filled("max(", "1"),
    ] {
        assert!(
            matches!(reckoned(&text, &WAYS[0]), Err(Trouble::TooDeep { .. })),
            "{text}"
        );

        ends_soon(&text);
    }
}

#[test]
fn brackets_as_deep_as_one_would_ever_write_are_read() {
    let deep = "(".repeat(60) + "1+1" + &")".repeat(60);

    assert_eq!(
        reckoned(&deep, &WAYS[0]).map(|answer| answer.shown),
        Ok("2".to_owned())
    );
}

#[test]
fn numbers_that_would_take_for_ever_are_refused() {
    for text in [
        "9^9^9^9",
        "1000000!",
        "99999999999999999999!",
        "2^999999999999999999999999",
        "1 << 999999999",
        "1e999999999",
        "exp 1e1000",
        "10^10000",
        "(1/3)^-100000000",
    ] {
        assert!(
            matches!(reckoned(text, &WAYS[0]), Err(Trouble::OutOfRange { .. })),
            "{text}: {:?}",
            reckoned(text, &WAYS[0])
        );

        ends_soon(text);
    }
}

#[test]
fn many_large_numbers_in_one_sum_end_soon() {
    for (piece, last) in [
        ("1700!+", "1"),
        ("1700!*", "1"),
        ("1000!/999!+", "1"),
        ("(1/3)^9000+", "1"),
        ("(2/3)^5000*", "1"),
        ("2^16000 mod 3^9000+", "1"),
        ("1/7^5000+1/11^4000+", "1"),
        ("1e1000+", "1"),
        ("1e-1000+", "1"),
        ("123456789012345e-1000+", "1"),
        ("sqrt(10^300)+", "1"),
        ("root(999, 2^1000)+", "1"),
        ("gcd(1500!, 1499!)+", "1"),
        ("lcm(3^5000, 7^3000)+", "1"),
        ("max(1500!/7, 1500!/11)+", "1"),
        ("sin(1500!/7)+", "1"),
        ("round(1500!/7)+", "1"),
        ("2^16000 xor -3^9000 or ", "1"),
    ] {
        ends_soon(&filled(piece, last));
    }

    ends_soon(&format!("(1/3)^9000{}", "%".repeat(900)));
    ends_soon(&format!("1/3^9000 {}", "+1/7".repeat(200)));
}

#[test]
fn a_sum_that_takes_too_long_says_so() {
    let text = filled("1700!+", "1");

    assert!(matches!(
        reckoned(&text, &WAYS[0]),
        Err(Trouble::TooMuchWork { .. })
    ));
}

#[test]
fn whatever_is_typed_nothing_breaks_and_everything_ends() {
    const ROUNDS: usize = 4000;
    const PIECES: [&str; 64] = [
        "0", "1", "2", "7", "9", "000", ".", ",", ";", " ", "+", "-", "*", "/", "^", "**", "%",
        "!", "(", ")", "√", "²", "³", "<<", ">>", "->", "→", "°", "µ", "e", "E", "pi", "π", "x",
        "0x", "0b", "0o", "f", "in", "to", "as", "of", "mod", "and", "not", "xor", "sqrt", "root",
        "max", "gcd", "lcm", "sin", "tan", "ln", "log", "km", "h", "m", "s", "C", "F", "kWh", "é",
        "\u{202f}",
    ];

    let mut state = 0x9e37_79b9_7f4a_7c15_u64;

    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as usize
    };

    for round in 0..ROUNDS {
        let length = next() % 24;

        let text: String = if round % 4 == 0 {
            let bytes: Vec<u8> = (0..length * 8).map(|_| next() as u8).collect();

            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            (0..length).map(|_| PIECES[next() % PIECES.len()]).collect()
        };

        ends_soon(&text);
    }
}
