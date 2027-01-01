use vde_vt::{Cell, Colour, Position, Span, Terminal};

use crate::{answered, fed, feed, terminal};

fn first(terminal: &Terminal) -> Cell {
    terminal.grid().row(0)[0]
}

fn cells_taken_by(cluster: &str) -> u16 {
    let terminal = fed(20, 1, cluster);
    let Position { row, column } = terminal.cursor();

    assert_eq!(row, 0);
    assert_eq!(terminal.text_seen(), [cluster], "{cluster:?}");
    column
}

fn all_take(cells: u16, clusters: &[&str]) {
    for cluster in clusters {
        assert_eq!(cells_taken_by(cluster), cells, "{cluster:?}");

        let twice = cluster.repeat(2);

        assert_eq!(cells_taken_by(&twice), 2 * cells, "{twice:?}");
    }
}

#[test]
fn a_hand_of_any_skin_is_one_sign_in_two_cells() {
    all_take(2, &["👋", "👋🏽", "👍🏿", "☝🏽", "☝\u{fe0f}", "✌🏻"]);
}

#[test]
fn a_family_joined_by_joiners_is_one_sign_in_two_cells() {
    all_take(
        2,
        &[
            "👩\u{200d}🚀",
            "👩🏽\u{200d}🚀",
            "👨\u{200d}👩\u{200d}👧\u{200d}👦",
            "👩🏻\u{200d}❤\u{fe0f}\u{200d}💋\u{200d}👨🏿",
            "❤\u{fe0f}\u{200d}🔥",
            "❤\u{200d}🔥",
            "🏳\u{fe0f}\u{200d}🌈",
            "🧑🏾\u{200d}⚕\u{fe0f}",
        ],
    );
}

#[test]
fn a_flag_is_one_sign_in_two_cells_be_it_of_letters_or_of_tags() {
    all_take(
        2,
        &[
            "🇵🇱",
            "🇩🇪",
            "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        ],
    );
}

#[test]
fn a_keycap_is_wide_only_where_it_is_shown_as_an_emoji() {
    all_take(2, &["1\u{fe0f}\u{20e3}", "#\u{fe0f}\u{20e3}"]);
    all_take(1, &["1\u{20e3}"]);
}

#[test]
fn a_variation_selector_widens_and_narrows_only_signs_that_have_both_forms() {
    all_take(
        2,
        &["❤\u{fe0f}", "⚠\u{fe0f}", "⌚", "⌚\u{fe0f}", "漢\u{fe0e}"],
    );
    all_take(1, &["❤", "❤\u{fe0e}", "⌚\u{fe0e}", "x\u{fe0f}"]);
}

#[test]
fn a_sign_shown_as_text_leaves_its_second_cell_to_the_next_letter() {
    let mut terminal = fed(4, 2, "ab⌚");

    assert_eq!(terminal.grid().row(0)[2].span, Span::Two);

    feed(&mut terminal, "\u{fe0e}");

    assert_eq!(terminal.grid().row(0)[2].span, Span::One);
    assert_eq!(terminal.grid().row(0)[3], Cell::default());

    feed(&mut terminal, "xy");

    assert_eq!(terminal.text_seen(), ["ab⌚\u{fe0e}x", "y"]);
}

#[test]
fn a_sign_that_grows_wide_in_the_last_cell_goes_to_the_next_row() {
    let mut terminal = fed(4, 3, "abc\x1b[31m❤\x1b[m\u{fe0f}x");

    assert_eq!(terminal.text_seen(), ["abc", "❤\u{fe0f}x", ""]);
    assert_eq!(
        terminal.grid().row(0)[3].span,
        Span::LeftForTheNextRow,
        "the row is one line with the next"
    );
    assert_eq!(terminal.grid().row(1)[0].span, Span::Two);
    assert_eq!(terminal.grid().row(1)[0].foreground, Colour::indexed(1));

    feed(&mut terminal, "\r\nabc❤\u{fe0f}");

    assert_eq!(terminal.text_seen(), ["❤\u{fe0f}x", "abc", "❤\u{fe0f}"]);
}

#[test]
fn a_sign_that_grows_wide_stays_where_there_is_no_row_to_go_to() {
    assert_eq!(fed(4, 2, "\x1b[?7labc❤\u{fe0f}").text_seen()[1], "");
    assert_eq!(fed(1, 2, "❤\u{fe0f}").text_seen(), ["❤\u{fe0f}", ""]);
}

#[test]
fn a_sign_that_changes_its_width_while_inserting_moves_what_follows() {
    assert_eq!(
        fed(8, 1, "abcd\x1b[4h\x1b[3G❤\u{fe0f}").text_seen(),
        ["ab❤\u{fe0f}cd"]
    );
    assert_eq!(
        fed(8, 1, "abcd\x1b[4h\x1b[3G⌚\u{fe0e}").text_seen(),
        ["ab⌚\u{fe0e}cd"]
    );
}

#[test]
fn hangul_takes_two_cells_whole_or_in_parts() {
    all_take(
        2,
        &[
            "한",
            "\u{1112}\u{1161}\u{11ab}",
            "\u{1112}\u{1161}",
            "하\u{11ab}",
        ],
    );
}

#[test]
fn a_mark_takes_no_cell_of_its_own() {
    all_take(1, &["e\u{301}", "a\u{308}\u{304}", "שׁ", "بَ", "ก\u{e48}"]);
    all_take(2, &["か\u{3099}", "漢\u{fe00}"]);
}

#[test]
fn letters_of_india_that_stand_as_one_take_at_most_two_cells() {
    all_take(1, &["क", "कु"]);
    all_take(2, &["क्ष", "क्ष्म"]);
}

#[test]
fn a_letter_of_ambiguous_width_takes_one_cell() {
    all_take(
        1,
        &["α", "Ж", "─", "█", "→", "①", "…", "“", "°", "±", "■", "★"],
    );
}

#[test]
fn letters_alone_are_what_a_program_gets_that_asks_for_them() {
    let taken = |text: &str| fed(20, 1, &format!("\x1b[?2027l{text}")).cursor().column;

    assert_eq!(taken("👋🏽"), 4);
    assert_eq!(taken("👩\u{200d}🚀"), 4);
    assert_eq!(taken("❤\u{fe0f}"), 1);
    assert_eq!(taken("🇵🇱"), 2);
    assert_eq!(taken("e\u{301}"), 1);
}

#[test]
fn a_program_is_told_that_clusters_are_on_and_finds_them_on_again_after_a_reset() {
    let mut terminal = terminal(8, 1);

    assert_eq!(answered(&mut terminal, "\x1b[?2027$p"), "\x1b[?2027;1$y");
    assert_eq!(
        answered(&mut terminal, "\x1b[?2027l\x1b[?2027$p"),
        "\x1b[?2027;2$y"
    );
    assert_eq!(
        answered(&mut terminal, "\x1b[!p\x1b[?2027$p"),
        "\x1b[?2027;1$y"
    );
}

#[test]
fn a_cluster_is_the_same_however_its_bytes_arrive() {
    let text = "a👋🏽b👩\u{200d}🚀❤\u{fe0f}🇵🇱⌚\u{fe0e}한e\u{301}─";
    let at_once = fed(30, 1, text);
    let mut by_bytes = terminal(30, 1);

    for byte in text.as_bytes() {
        by_bytes.read(&[*byte]);
    }

    assert_eq!(at_once.grid().row(0), by_bytes.grid().row(0));
    assert_eq!(at_once.cursor(), by_bytes.cursor());
    assert_eq!(first(&at_once).letter, 'a');
}
