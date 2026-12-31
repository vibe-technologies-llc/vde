use vde_sums::{
    Angles, DecimalMark, Face, Grouping, Kind, Precision, Room, Trouble, Ways, Word, converted,
    is_unfinished, reckoned,
};

const POINT: Ways = Ways {
    decimal_mark: DecimalMark::Point,
    angles: Angles::Degrees,
    ..Ways::USUAL
};
const COMMA: Ways = Ways {
    decimal_mark: DecimalMark::Comma,
    angles: Angles::Degrees,
    ..Ways::USUAL
};
const RADIANS: Ways = Ways {
    decimal_mark: DecimalMark::Point,
    angles: Angles::Radians,
    ..Ways::USUAL
};

fn shows(ways: &Ways, sums: &[(&str, &str)]) {
    let wrong: Vec<String> = sums
        .iter()
        .filter_map(|(sum, expected)| {
            let got = reckoned(sum, ways).map(|answer| answer.shown);

            (got.as_deref() != Ok(*expected))
                .then(|| format!("{sum}: expected {expected}, got {got:?}"))
        })
        .collect();

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn trouble(sum: &str) -> Trouble {
    match reckoned(sum, &POINT) {
        Ok(answer) => panic!("{sum} gave {}", answer.shown),
        Err(trouble) => trouble,
    }
}

#[test]
fn the_four_signs_are_read_however_they_are_written() {
    shows(
        &POINT,
        &[
            ("2+3", "5"),
            (" 2 + 3 ", "5"),
            ("7-10", "-3"),
            ("7−10", "-3"),
            ("7–10", "-3"),
            ("6*7", "42"),
            ("6×7", "42"),
            ("6·7", "42"),
            ("10/4", "2.5"),
            ("10÷4", "2.5"),
            ("10:4", "2.5"),
            ("2^10", "1,024"),
            ("2**10", "1,024"),
            ("5²", "25"),
            ("2³", "8"),
            ("+5 - -3", "8"),
        ],
    );
}

#[test]
fn a_sum_may_end_with_the_sign_that_asks_for_its_answer() {
    shows(&POINT, &[("2+2=", "4"), ("5 km in m =", "5,000 m")]);

    for sum in ["=", "2=2", "2+=2"] {
        assert!(reckoned(sum, &POINT).is_err(), "{sum}");
    }
}

#[test]
fn what_binds_first_is_reckoned_first() {
    shows(
        &POINT,
        &[
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("-2^2", "-4"),
            ("(-2)^2", "4"),
            ("2^-1", "0.5"),
            ("2^3^2", "512"),
            ("(2^3)^2", "64"),
            ("2^3!", "64"),
            ("-3!", "-6"),
            ("6/2(1+2)", "9"),
            ("6/2*3", "9"),
            ("1/2pi", "1.57079632679"),
            ("2 + 3 << 1", "10"),
            ("1 or 2 and 3", "3"),
            ("6 and 3 xor 1", "3"),
        ],
    );
}

#[test]
fn brackets_left_open_at_the_end_are_closed() {
    shows(
        &POINT,
        &[
            ("2*(3+4", "14"),
            ("((((1+1", "2"),
            ("sqrt(16", "4"),
            ("max(1, 9", "9"),
            ("(5 km in m", "5,000 m"),
        ],
    );
}

#[test]
fn what_stands_beside_a_bracket_a_constant_or_a_function_is_multiplied_with_it() {
    shows(
        &POINT,
        &[
            ("2(3+4)", "14"),
            ("(1+2)(3+4)", "21"),
            ("2pi", "6.28318530718"),
            ("2 π", "6.28318530718"),
            ("tau/pi", "2"),
            ("3 sqrt 4", "6"),
            ("2√9", "6"),
            ("2e", "5.43656365692"),
        ],
    );
}

#[test]
fn a_percentage_is_taken_as_people_mean_it() {
    shows(
        &POINT,
        &[
            ("200 + 10%", "220"),
            ("200 - 10%", "180"),
            ("200 + -10%", "180"),
            ("200 + (10%)", "220"),
            ("200 + 10% + 10%", "242"),
            ("10% of 50", "5"),
            ("50 * 10%", "5"),
            ("10% + 5%", "0.15"),
            ("50%", "0.5"),
            ("80 / 20%", "400"),
            ("5 km + 10%", "5.5 km"),
            ("10% of 3 h", "0.3 h"),
        ],
    );
}

#[test]
fn a_rest_takes_the_sign_of_what_it_is_divided_by() {
    shows(
        &POINT,
        &[
            ("10 mod 3", "1"),
            ("-7 mod 3", "2"),
            ("7 mod -3", "-2"),
            ("5.5 mod 2", "1.5"),
            ("10 h mod 3 h", "1 h"),
            ("2^3 m", "8 m"),
        ],
    );
}

#[test]
fn fractions_are_kept_exact() {
    shows(
        &POINT,
        &[
            ("0.1 + 0.2", "0.3"),
            ("1/3*3", "1"),
            ("1/3 + 1/6", "0.5"),
            ("0.1*0.1*0.1", "0.001"),
            ("1.1^2", "1.21"),
            ("2^100", "1,267,650,600,228,229,401,496,703,205,376"),
            ("2^100 - 2^100 + 1", "1"),
            ("10000000000000000.5 - 10000000000000000", "0.5"),
            ("4^0.5", "2"),
            ("8^(1/3)", "2"),
            ("(-8)^(1/3)", "-2"),
            ("sqrt(1/4)", "0.5"),
            ("sqrt 2^2", "2"),
            ("cbrt -27", "-3"),
            ("root(5, 32)", "2"),
            ("log 1000", "3"),
            ("log2 1024", "10"),
        ],
    );

    for sum in ["0.1 + 0.2", "1/3*3", "2^100", "sqrt 16", "log 1000"] {
        let answer = reckoned(sum, &POINT).expect(sum);

        assert_eq!(answer.precision, Precision::Exact, "{sum}");
    }
}

#[test]
fn an_answer_says_whether_digits_were_left_out_or_it_is_only_near() {
    for (sum, precision, shown, copied) in [
        (
            "1/3",
            Precision::Rounded,
            "0.333333333333",
            "0.333333333333333",
        ),
        (
            "2/3",
            Precision::Rounded,
            "0.666666666667",
            "0.666666666666667",
        ),
        (
            "sqrt 2",
            Precision::Approximate,
            "1.41421356237",
            "1.4142135623731",
        ),
        (
            "pi",
            Precision::Approximate,
            "3.14159265359",
            "3.14159265358979",
        ),
        (
            "1234567.891",
            Precision::Exact,
            "1,234,567.891",
            "1234567.891",
        ),
        (
            "99999999999999.99999",
            Precision::Rounded,
            "100,000,000,000,000",
            "100000000000000",
        ),
    ] {
        let answer = reckoned(sum, &POINT).expect(sum);

        assert_eq!(
            (answer.precision, answer.shown.as_str()),
            (precision, shown),
            "{sum}"
        );
        assert_eq!(answer.copied, copied, "{sum}");
    }
}

#[test]
fn only_very_large_and_very_small_numbers_are_written_with_an_exponent() {
    shows(
        &POINT,
        &[
            ("1/8000000", "1.25e-7"),
            ("1/1000000", "0.000001"),
            (
                "10^39",
                "1,000,000,000,000,000,000,000,000,000,000,000,000,000",
            ),
            ("10^40", "1e40"),
            ("2^200", "1.60693804426e60"),
            ("20!", "2,432,902,008,176,640,000"),
            ("1000!", "4.02387260077e2567"),
            ("exp 50", "5.18470552859e21"),
            ("-10^45", "-1e45"),
            ("1e3", "1,000"),
            ("2.5e-3", "0.0025"),
            ("1.5e40 + 0", "1.5e40"),
        ],
    );
}

#[test]
fn a_long_whole_number_is_copied_with_every_digit() {
    let answer = reckoned("2^200", &POINT).expect("a power");

    assert_eq!(
        answer.copied,
        "1606938044258990275541962092341162602522202993782792835301376"
    );
    assert_eq!(answer.precision, Precision::Rounded);
}

#[test]
fn a_whole_number_is_offered_in_other_radixes_and_a_simple_ratio_as_a_fraction() {
    let whole = reckoned("250 + 5", &POINT).expect("a sum");
    let negative = reckoned("-5", &POINT).expect("a number");
    let ratio = reckoned("0.75", &POINT).expect("a number");
    let long = reckoned("0.123456789", &POINT).expect("a number");
    let measured = reckoned("2 m * 3", &POINT).expect("a length");

    assert_eq!(
        whole.faces,
        [
            Face::Hexadecimal("0xFF".to_owned()),
            Face::Binary("0b11111111".to_owned()),
            Face::Octal("0o377".to_owned()),
        ]
    );
    assert_eq!(negative.faces[0], Face::Hexadecimal("-0x5".to_owned()));
    assert_eq!(ratio.faces, [Face::Fraction("3/4".to_owned())]);
    assert_eq!(long.faces, []);
    assert_eq!(measured.faces, []);
}

#[test]
fn numbers_in_other_radixes_and_their_bits_are_reckoned_whole() {
    shows(
        &POINT,
        &[
            ("0xff + 1", "256"),
            ("0XFF", "255"),
            ("0b1010", "10"),
            ("0o17", "15"),
            ("0xff and 0x0f", "15"),
            ("0b1100 or 0b0011", "15"),
            ("5 xor 3", "6"),
            ("not 5", "-6"),
            ("-6 and 13", "8"),
            ("-6 or 3", "-5"),
            ("-6 xor -3", "7"),
            ("1 << 10", "1,024"),
            ("1 << 100 >> 98", "4"),
            ("-9 >> 1", "-5"),
            ("0xff and not 0x0f", "240"),
        ],
    );
}

#[test]
fn a_point_marks_the_decimals_and_commas_or_spaces_part_the_groups() {
    shows(
        &POINT,
        &[
            ("1,234.5", "1,234.5"),
            ("1,234,567 + 1", "1,234,568"),
            ("1 234 567", "1,234,567"),
            ("1\u{202f}234.5 * 2", "2,469"),
            (".5 + .25", "0.75"),
            ("5.", "5"),
        ],
    );
}

#[test]
fn a_comma_marks_the_decimals_where_the_language_writes_it_so() {
    shows(
        &COMMA,
        &[
            ("1.234,5", "1.234,5"),
            ("1.234.567 + 1", "1.234.568"),
            ("1 234,5", "1.234,5"),
            ("0,1 + 0,2", "0,3"),
            (",5 + ,25", "0,75"),
            ("1.234", "1.234"),
            ("1.5 + 1", "2,5"),
            ("0.125", "0,125"),
            ("1/3", "0,333333333333"),
            ("max(1; 2,5)", "2,5"),
            ("max(1, 2)", "2"),
            ("max(1,5)", "1,5"),
            ("10 km in mi", "6,21371192237 mi"),
        ],
    );
}

#[test]
fn inside_a_function_of_several_numbers_a_comma_parts_them() {
    shows(
        &POINT,
        &[
            ("max(1,234)", "234"),
            ("min(1,234)", "1"),
            ("root(3,125)", "5"),
            ("sqrt(1,000,000)", "1,000"),
            ("max((1,000), 5)", "1,000"),
            ("max(1 000, 5)", "1,000"),
            ("gcd(12;18)", "6"),
        ],
    );
}

#[test]
fn digits_grouped_wrongly_are_refused_and_not_guessed_at() {
    for (sum, ways) in [
        ("1,23", POINT),
        ("1,2345", POINT),
        ("1.2.3", POINT),
        ("1,234 567", POINT),
        ("2 3", POINT),
        ("1,5,3", COMMA),
        ("max(1,5,3)", COMMA),
        ("1.23,4.5", COMMA),
        ("0x", POINT),
        ("0b12", POINT),
    ] {
        assert!(reckoned(sum, &ways).is_err(), "{sum}");
    }
}

#[test]
fn every_function_answers() {
    shows(
        &POINT,
        &[
            ("sqrt 81", "9"),
            ("√(4+5)", "3"),
            ("√4+5", "7"),
            ("cbrt 8", "2"),
            ("root(2, 2)", "1.41421356237"),
            ("abs -4", "4"),
            ("round 2.5", "3"),
            ("round -2.5", "-3"),
            ("floor -1.5", "-2"),
            ("ceil -1.5", "-1"),
            ("floor(sqrt(3)^2)", "3"),
            ("sin 30", "0.5"),
            ("cos 60", "0.5"),
            ("cos 90", "0"),
            ("sin 180", "0"),
            ("tan 45", "1"),
            ("sin 45", "0.707106781187"),
            ("sin(-30)", "-0.5"),
            ("sin 30 cos 60", "0.25"),
            ("sin(30)^2", "0.25"),
            ("asin 0.5", "30"),
            ("acos 0", "90"),
            ("atan 1", "45"),
            ("sinh 0", "0"),
            ("cosh 0", "1"),
            ("tanh 0", "0"),
            ("ln e", "1"),
            ("ln(e^3)", "3"),
            ("log 100", "2"),
            ("log2 8", "3"),
            ("exp 0", "1"),
            ("min(3, 1, 2)", "1"),
            ("max(3, 1, 2)", "3"),
            ("gcd(12, 18, 27)", "3"),
            ("lcm(4, 6, 10)", "60"),
            ("lcm(0, 6)", "0"),
            ("5!", "120"),
            ("0!", "1"),
            ("sqrt(2)^2 - 2", "0"),
            ("max(1 km, 900 m)", "1 km"),
            ("round(5.6 km)", "6 km"),
        ],
    );
}

#[test]
fn angles_are_in_radians_where_they_are_asked_for() {
    shows(
        &RADIANS,
        &[
            ("sin(pi/2)", "1"),
            ("sin pi", "0"),
            ("cos 2pi", "1"),
            ("sin(30°)", "0.5"),
            ("sin(90 deg)", "1"),
            ("asin 1", "1.57079632679"),
        ],
    );
    shows(&POINT, &[("sin(pi rad)", "0"), ("cos(1 turn)", "1")]);
}

#[test]
fn every_kind_of_unit_is_converted() {
    shows(
        &POINT,
        &[
            ("5 km in miles", "3.10685596119 mi"),
            ("1 in in mm", "25.4 mm"),
            ("5 ft 11 in in cm", "180.34 cm"),
            ("12 in to ft", "1 ft"),
            ("5 in cm", "12.7 cm"),
            ("1 ha in m2", "10,000 m²"),
            ("1 acre in m^2", "4,046.8564224 m²"),
            ("1 m² in cm²", "10,000 cm²"),
            ("1 gal in l", "3.785411784 l"),
            ("1 m³ in litres", "1,000 l"),
            ("2 cups in ml", "473.176473 ml"),
            ("80 kg in lb", "176.369809748 lb"),
            ("16 oz in lb", "1 lb"),
            ("72 F to C", "22.2222222222 °C"),
            ("-40 C as F", "-40 °F"),
            ("0 K → °C", "-273.15 °C"),
            ("100 °C -> K", "373.15 K"),
            ("2h 30min in s", "9,000 s"),
            ("1 week in days", "7 d"),
            ("1 year in days", "365.2425 d"),
            ("10 km/h in m/s", "2.77777777778 m/s"),
            ("60 mph to kmh", "96.56064 km/h"),
            ("3 GiB in MB", "3,221.225472 MB"),
            ("1 GB in Mbit", "8,000 Mbit"),
            ("8 bit in B", "1 B"),
            ("3 gb in mb", "3,000 MB"),
            ("180 deg in rad", "3.14159265359 rad"),
            ("pi rad in deg", "180°"),
            ("90° in turn", "0.25 turn"),
            ("1 kWh in MJ", "3.6 MJ"),
            ("1 kcal in J", "4,184 J"),
            ("1 hp in W", "745.699871582 W"),
            ("1 atm in hPa", "1,013.25 hPa"),
            ("1 bar in psi", "14.503773773 psi"),
            ("760 torr in atm", "1 atm"),
        ],
    );
}

#[test]
fn a_sum_may_hold_units_and_answers_in_the_first() {
    shows(
        &POINT,
        &[
            ("5 km + 300 m", "5.3 km"),
            ("300 m + 5 km", "5,300 m"),
            ("1 h - 15 min", "0.75 h"),
            ("3 * 5 km", "15 km"),
            ("5 km / 2", "2.5 km"),
            ("1 km / 250 m", "4"),
            ("-5 C to F", "23 °F"),
            ("20 C + 5 C", "25 °C"),
            ("5 C + 9 F", "10 °C"),
            ("2h 30min", "2.5 h"),
            ("(2 + 3) km in m", "5,000 m"),
            ("5 km + 300 m in mi", "3.29326731886 mi"),
        ],
    );
}

#[test]
fn lengths_times_and_powers_make_the_units_one_would_expect() {
    shows(
        &POINT,
        &[
            ("5 m * 3 m", "15 m²"),
            ("2 km * 3 km", "6 km²"),
            ("2 m * 3 m * 4 m", "24 m³"),
            ("(5 m)^2", "25 m²"),
            ("(2 ft)^3", "8 ft³"),
            ("100 km / 2 h", "50 km/h"),
            ("50 km/h * 3 h", "150 km"),
            ("150 km / 50 km/h", "3 h"),
            ("100 W * 2 h", "200 Wh"),
            ("2 kW * 3 h in kWh", "6 kWh"),
            ("12 m2 / 4 m", "3 m"),
            ("3600 J / 1 h", "1 W"),
        ],
    );
}

#[test]
fn what_is_of_another_kind_is_refused_by_kind() {
    for (sum, left, right) in [
        ("5 km + 3 kg", Some(Kind::Length), Some(Kind::Mass)),
        ("5 km + 3", Some(Kind::Length), None),
        ("3 + 5 km", None, Some(Kind::Length)),
        ("5 km in kg", Some(Kind::Length), Some(Kind::Mass)),
        ("5 in kg", None, Some(Kind::Mass)),
    ] {
        assert!(
            matches!(
                trouble(sum),
                Trouble::MixedKinds { left: found_left, right: found_right, .. }
                    if found_left == left && found_right == right
            ),
            "{sum}: {:?}",
            trouble(sum)
        );
    }

    for sum in [
        "30 l / 100 km",
        "30 l/100km",
        "2 kg * 3 kg",
        "1 / 5 s",
        "20 C / 10 C",
    ] {
        assert!(matches!(trouble(sum), Trouble::NoSuchKind { .. }), "{sum}");
    }

    for sum in [
        "sqrt(4 m)",
        "sin(5 km)",
        "2 ^ (3 s)",
        "(1 km)!",
        "1 m and 2",
    ] {
        assert!(matches!(trouble(sum), Trouble::NotPlain { .. }), "{sum}");
    }
}

#[test]
fn a_trouble_says_where_in_the_text_it_is() {
    for (sum, expected, underlined) in [
        ("1 + 7/(3-3)", "DividedByZero", "3-3"),
        ("2 + foo * 3", "UnknownWord", "foo"),
        ("5 km in parsecs", "UnknownWord", "parsecs"),
        ("2 + # 3", "UnknownSign", "#"),
        ("2 + * 3", "MissingNumber", "*"),
        ("2 + 3)", "Unexpected", ")"),
        ("1 + 1,23", "Digits", "1,"),
        ("1 + sqrt(-4)", "Undefined", "sqrt(-4)"),
        ("2 * ln 0", "Undefined", "ln 0"),
        ("tan 90", "Undefined", "tan 90"),
        ("1 + 2.5!", "NotWhole", "2.5!"),
        ("(-3)!", "Undefined", "-3)!"),
        ("3 of 5", "NotAShare", "3"),
        ("root(8)", "Arguments", "root(8)"),
        ("1 + 9^9^9", "OutOfRange", "9^9^9"),
        ("5 km + 3 kg", "MixedKinds", "5 km + 3 kg"),
        ("µ + 1", "UnknownWord", "µ"),
    ] {
        let trouble = trouble(sum);
        let name = format!("{trouble:?}");

        assert!(name.starts_with(expected), "{sum}: {trouble:?}");
        assert_eq!(&sum[trouble.at()], underlined, "{sum}: {trouble:?}");
    }
}

#[test]
fn a_sum_that_is_not_finished_misses_a_number_at_its_end() {
    for sum in ["5 +", "5 *", "2^", "sqrt", "sqrt(", "(", "-", "max"] {
        assert!(
            matches!(trouble(sum), Trouble::MissingNumber { .. }),
            "{sum}: {:?}",
            trouble(sum)
        );
    }

    for sum in ["5 km in", "5 km to 3", "72 F →"] {
        assert!(
            matches!(trouble(sum), Trouble::MissingUnit { .. }),
            "{sum}: {:?}",
            trouble(sum)
        );
    }

    assert!(matches!(trouble(""), Trouble::Empty { .. }));
    assert!(matches!(trouble("   "), Trouble::Empty { .. }));
}

const fn in_words(bits: u32, is_signed: bool) -> Ways {
    Ways {
        word: Some(Word { bits, is_signed }),
        ..Ways::USUAL
    }
}

#[test]
fn an_answer_is_grouped_as_its_language_groups_numbers() {
    let polish = Ways {
        grouping: Some(Grouping {
            between: "\u{202f}",
            sizes: &[3, 3],
        }),
        ..COMMA
    };
    let indian = Ways {
        grouping: Some(Grouping {
            between: ",",
            sizes: &[3, 2],
        }),
        ..POINT
    };
    let ungrouped = Ways {
        grouping: Some(Grouping {
            between: "",
            sizes: &[-1],
        }),
        ..POINT
    };

    shows(&polish, &[("1234567 + 0,5", "1\u{202f}234\u{202f}567,5")]);
    shows(&indian, &[("12345678", "1,23,45,678")]);
    shows(&ungrouped, &[("12345678", "12345678")]);
    shows(&polish, &[("1\u{202f}000 * 2", "2\u{202f}000")]);
    shows(&POINT, &[("1'000 + 1", "1,001"), ("1’000 + 1", "1,001")]);
}

#[test]
fn what_a_computer_usually_gets_wrong_is_reckoned_as_on_paper() {
    shows(
        &POINT,
        &[
            ("0.1 + 0.2", "0.3"),
            ("0.3 - 0.1 - 0.2", "0"),
            ("1.1 * 1.1", "1.21"),
            ("1/3 * 3", "1"),
            ("100 - 99.99", "0.01"),
            ("4.35 * 100", "435"),
            ("200 + 10%", "220"),
            ("200 - 15%", "170"),
            ("19.99 + 23%", "24.5877"),
            ("12.5% of 640", "80"),
            ("2^64", "18,446,744,073,709,551,616"),
            ("99999999999999999999 + 1", "100,000,000,000,000,000,000"),
            ("20!", "2,432,902,008,176,640,000"),
            ("9007199254740993", "9,007,199,254,740,993"),
            ("sqrt(2)^2 - 2", "0"),
            ("sin 180", "0"),
            ("sin 30 * 24", "12"),
        ],
    );
}

#[test]
fn an_answer_takes_no_more_room_than_it_is_given() {
    let narrow = Ways {
        room: Room {
            significant: 7,
            whole: 12,
        },
        ..POINT
    };

    shows(
        &narrow,
        &[
            ("2/3", "0.6666667"),
            ("999999999999", "999,999,999,999"),
            ("2^64", "1.844674e19"),
            ("18044.6194226", "18,044.62"),
        ],
    );

    let long = reckoned("2^64", &narrow).expect("a power");

    assert_eq!(long.copied, "18446744073709551616");
    assert_eq!(long.precision, Precision::Rounded);
}

#[test]
fn a_programmers_number_stays_within_its_word() {
    shows(
        &in_words(16, false),
        &[
            ("0xFFFF + 1", "0"),
            ("0 - 1", "65,535"),
            ("NOT 0", "65,535"),
            ("~0x00FF", "65,280"),
            ("1 << 12", "4,096"),
            ("1 << 16", "0"),
            ("0xFF ^ 0x2A", "213"),
            ("0x0A50 | 0x000F", "2,655"),
            ("0xC4A7 >> 4", "3,146"),
            ("0xF0F0 & 0x0FF0", "240"),
            ("7 / 2", "3"),
            ("-8 >> 1", "32,764"),
            ("2 ** 10", "1,024"),
            ("5 mod 3", "2"),
        ],
    );
    shows(
        &in_words(8, true),
        &[
            ("127 + 1", "-128"),
            ("-8 >> 1", "-4"),
            ("0xFF", "-1"),
            ("-7 / 2", "-3"),
            ("100 * 3", "44"),
        ],
    );
    shows(
        &in_words(64, false),
        &[("0 - 1", "18,446,744,073,709,551,615")],
    );
}

#[test]
fn the_bits_of_a_programmers_number_are_told() {
    let bits = |sum: &str, ways: &Ways| reckoned(sum, ways).map(|answer| answer.pattern);

    assert_eq!(bits("-1", &in_words(16, true)), Ok(Some(0xFFFF)));
    assert_eq!(bits("-1", &in_words(64, false)), Ok(Some(u64::MAX)));
    assert_eq!(bits("5", &POINT), Ok(None));
}

#[test]
fn what_no_word_holds_is_refused_and_not_cut_short() {
    for sum in [
        "0x10000", "70000", "1.5", "pi", "sqrt 2", "5 km", "10%", "1/0",
    ] {
        assert!(reckoned(sum, &in_words(16, false)).is_err(), "{sum}");
    }

    assert!(matches!(
        reckoned("300", &in_words(8, false)),
        Err(Trouble::TooWide { bits: 8, .. })
    ));
}

#[test]
fn the_caret_raises_in_a_sum_and_parts_the_bits_of_a_programmers_number() {
    shows(&POINT, &[("2^3", "8"), ("6 & 3", "2"), ("6 | 1", "7")]);
    shows(&in_words(32, false), &[("2^3", "1"), ("2**3", "8")]);
}

#[test]
fn an_amount_is_turned_into_another_unit() {
    let turned = |amount: &str, from: &str, to: &str| {
        converted(amount, from, to, &POINT).map(|answer| (answer.number().to_owned(), answer.unit))
    };

    assert_eq!(
        turned("5.5", "km", "m"),
        Ok(("5,500".to_owned(), Some("m")))
    );
    assert_eq!(
        turned("2 * 50", "°C", "°F"),
        Ok(("212".to_owned(), Some("°F")))
    );
    assert_eq!(turned("-40", "C", "F"), Ok(("-40".to_owned(), Some("°F"))));
    assert_eq!(
        turned("1", "GiB", "MB"),
        Ok(("1,073.741824".to_owned(), Some("MB")))
    );
    assert!(converted("1", "km", "kg", &POINT).is_err());
    assert!(converted("1 kg", "km", "m", &POINT).is_err());
    assert!(converted("1", "leagues", "m", &POINT).is_err());
}

#[test]
fn a_sum_that_is_still_being_typed_is_no_mistake_yet() {
    let is_waited_for = |sum: &str, ways: &Ways| {
        reckoned(sum, ways).is_err_and(|trouble| is_unfinished(sum, &trouble))
    };

    for sum in [
        "",
        "240 +",
        "240 + 35 *",
        "2^",
        "sin(",
        "si",
        "2 * p",
        "12 kil",
        "5 km i",
        "root(2",
        "max(1,",
        "0x",
        "5 and",
    ] {
        assert!(is_waited_for(sum, &POINT), "{sum}");
    }

    for sum in [
        "42 / 0",
        "2 + * 3",
        "5 $ 2",
        "1.2.3",
        "3 bananas",
        "ln(0)",
        "root(8)",
    ] {
        assert!(!is_waited_for(sum, &POINT), "{sum}");
    }

    assert!(is_waited_for("0x1 <<", &in_words(16, false)));
}
