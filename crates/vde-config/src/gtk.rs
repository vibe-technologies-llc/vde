use std::{
    env,
    hash::{DefaultHasher, Hash, Hasher},
};

use vde_core::Rgb;
use vde_theme::{Appearance, Wear, legible, luminance, mixed};

use crate::Settings;

const RULES: &str = include_str!("gtk.css");
const POINTS: u32 = 11;

pub const fn usual(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Dark => "Adwaita-dark",
        Appearance::Light => "Adwaita",
    }
}

pub fn theme(settings: &Settings) -> String {
    let is_ours = settings.dresses_others && env::var_os("VDE_LOOKS_AT").is_some();

    if is_ours {
        name(settings)
    } else {
        usual(settings.appearance).to_owned()
    }
}

pub fn font(chosen: Option<&String>, usual: &str) -> String {
    format!("{} {POINTS}", chosen.map_or(usual, String::as_str))
}

pub fn interface_font(settings: &Settings) -> String {
    font(settings.text.font.as_ref(), "Sans")
}

pub fn fixed_font(settings: &Settings) -> String {
    const USUAL: &str = "Monospace";

    let text = &settings.text;
    let family = text.fixed_font.as_deref().unwrap_or(USUAL);
    let points = f64::from(POINTS) * text.fixed_share() / text.share();

    format!("{family} {}", (points * 10.0).round() / 10.0)
}

pub fn pointer_size(settings: &Settings) -> u32 {
    const USUAL: u32 = 24;

    settings.pointer.size.unwrap_or(USUAL)
}

pub fn name(settings: &Settings) -> String {
    let mut hasher = DefaultHasher::new();

    sheet(settings).hash(&mut hasher);
    format!("VDE-{:016x}", hasher.finish())
}

fn accent_below_lighter_words(wear: &Wear) -> [Rgb; 2] {
    const WHITE: Rgb = Rgb::new(0xff, 0xff, 0xff);
    const LEGIBLE: f32 = 4.5;

    if luminance(wear.accent) < luminance(wear.on_accent) {
        [wear.accent, wear.on_accent]
    } else {
        [legible(wear.accent, WHITE, LEGIBLE), WHITE]
    }
}

pub fn sheet(settings: &Settings) -> String {
    let wear = Wear::of(settings.theme());
    let base = match settings.appearance {
        Appearance::Dark => "gtk-contained-dark.css",
        Appearance::Light => "gtk-contained.css",
    };
    let knob = match settings.appearance {
        Appearance::Dark => wear.text,
        Appearance::Light => wear.ground,
    };
    let [deep_accent, on_deep_accent] = accent_below_lighter_words(&wear);

    let of_ours = [
        ("ground", wear.ground),
        ("floor", wear.floor),
        ("bar", wear.bar),
        ("raised", wear.raised),
        ("lifted", wear.lifted),
        ("line", wear.line),
        ("knob", knob),
        ("off", wear.off),
        ("text", wear.text),
        ("faint", wear.faint),
        ("dim", wear.dim),
        ("accent", wear.accent),
        ("accent_lit", mixed(wear.accent, wear.text, 0.15)),
        ("accent_ink", wear.accent_ink),
        ("on_accent", wear.on_accent),
        ("deep_accent", deep_accent),
        ("on_deep_accent", on_deep_accent),
        ("danger", wear.danger),
        ("warning", wear.warning),
        ("success", wear.success),
    ];
    let colours: String = of_ours
        .into_iter()
        .map(|(name, Rgb { red, green, blue })| {
            format!("@define-color vde_{name} #{red:02x}{green:02x}{blue:02x};\n")
        })
        .collect();

    format!(
        "@import url(\"resource:///org/gtk/libgtk/theme/Adwaita/{base}\");\n\n{colours}\n{RULES}"
    )
}

#[cfg(test)]
mod tests {
    use vde_theme::{Accent, Appearance, Wear, contrast, luminance};

    use super::{RULES, accent_below_lighter_words, name, sheet};
    use crate::Settings;

    #[test]
    fn firefox_finds_an_accent_that_is_darker_than_its_words_in_every_hue() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for (_, chosen) in Accent::READY {
                let settings = Settings {
                    appearance,
                    accent: chosen,
                    ..Settings::default()
                };
                let wear = Wear::of(settings.theme());
                let [accent, words] = accent_below_lighter_words(&wear);

                assert!(
                    luminance(accent) < luminance(words),
                    "{appearance:?} {chosen:?}"
                );
                assert!(contrast(accent, words) >= 4.5, "{appearance:?} {chosen:?}");
                assert!(
                    contrast(accent, wear.raised) >= 1.5,
                    "{appearance:?} {chosen:?}"
                );
            }
        }
    }

    #[test]
    fn every_colour_the_rules_name_is_told_and_other_colours_are_another_theme() {
        let settings = Settings::default();
        let text = sheet(&settings);

        for named in RULES.split("@vde_").skip(1) {
            let name: String = named
                .chars()
                .take_while(|letter| letter.is_ascii_lowercase() || *letter == '_')
                .collect();

            assert!(
                text.contains(&format!("@define-color vde_{name} #")),
                "{name}"
            );
        }

        let light = Settings {
            appearance: Appearance::Light,
            ..settings.clone()
        };

        assert_eq!(name(&settings), name(&settings));
        assert_ne!(name(&settings), name(&light));
        assert!(sheet(&light).contains("gtk-contained.css"));
    }
}
