use std::borrow::Cow;

use crate::{Ink, Measure, Rect, Size, Sketch, words};

type Said = fn() -> &'static str;

const SHOWN_AS: [(&str, &str); 6] = [
    ("up", "↑"),
    ("down", "↓"),
    ("left", "←"),
    ("right", "→"),
    ("plus", "+"),
    ("minus", "-"),
];
const WRITTEN_AS: [(&str, Said); 26] = [
    ("ctrl", words::key_ctrl),
    ("shift", words::key_shift),
    ("enter", words::key_enter),
    ("backspace", words::key_backspace),
    ("escape", words::key_escape),
    ("insert", words::key_insert),
    ("delete", words::key_delete),
    ("home", words::key_home),
    ("end", words::key_end),
    ("page-up", words::key_page_up),
    ("page-down", words::key_page_down),
    ("menu", words::key_menu),
    ("space", words::key_space),
    ("print", words::key_print),
    ("pause", words::key_pause),
    ("volume-up", words::key_volume_up),
    ("volume-down", words::key_volume_down),
    ("mute", words::key_mute),
    ("microphone", words::key_microphone),
    ("brightness-up", words::key_brightness_up),
    ("brightness-down", words::key_brightness_down),
    ("play-pause", words::key_play_pause),
    ("stop", words::key_stop),
    ("next", words::key_next),
    ("previous", words::key_previous),
    ("record", words::key_record),
];
const AMONG_WORDS: Cap = Cap {
    aside: 5.0,
    gap: 2.0,
    between: 6.0,
    tall: 18.0,
};
const OF_A_SETTING: Cap = Cap {
    aside: 7.0,
    gap: 4.0,
    between: 10.0,
    tall: 24.0,
};

#[derive(Clone, Copy)]
struct Cap {
    aside: f32,
    gap: f32,
    between: f32,
    tall: f32,
}

fn keys_of(chord: &str) -> impl Iterator<Item = Cow<'_, str>> {
    chord.split('+').map(|key| {
        let is_named = |name: &str| name.eq_ignore_ascii_case(key);
        let sign = SHOWN_AS
            .iter()
            .find(|(name, _)| is_named(name))
            .map(|(_, sign)| *sign);

        sign.or_else(|| {
            let (_, said) = WRITTEN_AS.iter().find(|(name, _)| is_named(name))?;

            Some(said())
        })
        .map_or_else(|| capped(key).into(), Cow::from)
    })
}

pub fn keys_in_words(chord: &str) -> String {
    keys_of(chord).collect::<Vec<_>>().join(" + ")
}

pub fn keys_in_short(chord: &str) -> String {
    keys_of(chord).collect::<Vec<_>>().join("+")
}

fn capped(key: &str) -> String {
    let mut letters = key.chars();

    let first = letters.next().into_iter().flat_map(char::to_uppercase);

    first.chain(letters).collect()
}

fn width_of_a_key(key: &str, cap: Cap, measure: &Measure) -> f32 {
    (measure.width_in(Size::Small, key) + 2.0 * measure.of(cap.aside)).max(measure.of(cap.tall))
}

fn wide_as(cap: Cap, chord: &str, measure: &Measure) -> f32 {
    let keys: Vec<f32> = keys_of(chord)
        .map(|key| width_of_a_key(&key, cap, measure))
        .collect();

    keys.iter().sum::<f32>() + measure.of(cap.gap) * keys.len().saturating_sub(1) as f32
}

pub fn width_of_chords<S: AsRef<str>>(chords: &[S], measure: &Measure) -> f32 {
    all_wide_as(AMONG_WORDS, chords, measure)
}

pub fn width_of_keys<S: AsRef<str>>(chords: &[S], measure: &Measure) -> f32 {
    all_wide_as(OF_A_SETTING, chords, measure)
}

fn all_wide_as<S: AsRef<str>>(cap: Cap, chords: &[S], measure: &Measure) -> f32 {
    let widths: Vec<f32> = chords
        .iter()
        .map(|chord| wide_as(cap, chord.as_ref(), measure))
        .collect();

    widths.iter().sum::<f32>() + measure.of(cap.between) * widths.len().saturating_sub(1) as f32
}

pub fn draw_chords<S: AsRef<str>>(
    chords: &[S],
    within: Rect,
    behind: vde_core::Rgb,
    radius: f32,
    on: &mut Sketch<'_>,
) {
    draw_as(AMONG_WORDS, chords, within, (behind, radius), on);
}

pub fn draw_keys<S: AsRef<str>>(
    chords: &[S],
    within: Rect,
    behind: vde_core::Rgb,
    radius: f32,
    on: &mut Sketch<'_>,
) {
    draw_as(OF_A_SETTING, chords, within, (behind, radius), on);
}

fn draw_as<S: AsRef<str>>(
    cap: Cap,
    chords: &[S],
    within: Rect,
    (behind, radius): (vde_core::Rgb, f32),
    on: &mut Sketch<'_>,
) {
    let tall = on.of(cap.tall).max(on.measure.small.height);
    let top = (within.y + (within.height - tall) / 2.0).round();

    let mut left = within.right() - all_wide_as(cap, chords, on.measure);

    for chord in chords {
        for key in keys_of(chord.as_ref()) {
            let width = width_of_a_key(&key, cap, on.measure);
            let rect = Rect::new(left.round(), top, width, tall);

            on.fill(rect, behind, radius);
            on.middle(rect, &key, Ink::of(on.wear.text, behind).small());
            left += width + on.of(cap.gap);
        }

        left += on.of(cap.between - cap.gap);
    }
}

#[cfg(test)]
mod tests {
    use super::keys_in_words;

    #[test]
    fn keys_are_called_as_they_are_on_a_keyboard_however_they_are_written() {
        assert_eq!(keys_in_words("ctrl+shift+page-up"), "Ctrl + Shift + PgUp");
        assert_eq!(keys_in_words("Ctrl+R"), "Ctrl + R");
        assert_eq!(keys_in_words("escape"), "Esc");
        assert_eq!(keys_in_words("super+plus"), "Super + +");
        assert_eq!(keys_in_words("f5"), "F5");
    }
}
