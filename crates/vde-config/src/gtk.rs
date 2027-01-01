use std::{
    env,
    hash::{DefaultHasher, Hash, Hasher},
};

use vde_core::Rgb;
use vde_theme::{Appearance, Wear, mixed};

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
    use vde_theme::Appearance;

    use super::{RULES, name, sheet};
    use crate::Settings;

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
