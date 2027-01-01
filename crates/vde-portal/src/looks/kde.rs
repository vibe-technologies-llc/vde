use std::fmt::Write;

use vde_config::Settings;
use vde_core::Rgb;
use vde_theme::{Appearance, Wear, mixed};

pub const NAME: &str = "VDE";

struct Ground {
    group: &'static str,
    usual: Rgb,
    other: Rgb,
    text: Rgb,
    faint: Rgb,
}

fn told(colour: Rgb) -> String {
    let Rgb { red, green, blue } = colour;

    format!("{red},{green},{blue}")
}

pub fn colours(settings: &Settings) -> String {
    let wear = Wear::of(settings.theme());
    let plain = |group, usual, other| Ground {
        group,
        usual,
        other,
        text: wear.text,
        faint: wear.faint,
    };

    let grounds = [
        plain("Colors:Window", wear.bar, wear.ground),
        plain("Colors:View", wear.ground, wear.bar),
        plain("Colors:Button", wear.raised, wear.lifted),
        plain("Colors:Header", wear.bar, wear.bar),
        plain("Colors:Header][Inactive", wear.bar, wear.bar),
        plain("Colors:Complementary", wear.bar, wear.raised),
        plain("Colors:Tooltip", wear.raised, wear.lifted),
        Ground {
            group: "Colors:Selection",
            usual: wear.accent,
            other: mixed(wear.accent, wear.ground, 0.3),
            text: wear.on_accent,
            faint: mixed(wear.on_accent, wear.accent, 0.3),
        },
    ];
    let mut text = format!(
        "[General]\nColorScheme[$i]={NAME}\nAccentColor[$i]={}\n",
        told(wear.accent)
    );

    for ground in grounds {
        let is_chosen = ground.group == "Colors:Selection";
        let on_it = |colour: Rgb| if is_chosen { ground.text } else { colour };
        let parts = [
            ("BackgroundNormal", ground.usual),
            ("BackgroundAlternate", ground.other),
            ("DecorationFocus", wear.accent),
            ("DecorationHover", wear.accent),
            ("ForegroundNormal", ground.text),
            ("ForegroundInactive", ground.faint),
            ("ForegroundActive", on_it(wear.accent_ink)),
            ("ForegroundLink", on_it(wear.accent_ink)),
            ("ForegroundVisited", on_it(wear.together)),
            ("ForegroundNegative", on_it(wear.danger)),
            ("ForegroundNeutral", on_it(wear.warning)),
            ("ForegroundPositive", on_it(wear.success)),
        ];

        let _ = write!(text, "\n[{}][$i]\n", ground.group);

        for (name, colour) in parts {
            let _ = writeln!(text, "{name}={}", told(colour));
        }
    }

    text
}

pub fn letters(settings: &Settings) -> String {
    const POINTS: f64 = 10.0;
    const OF_THE_SMALL: f64 = 8.0;
    const REST: &str = "-1,5,400,0,0,0,0,0,0,0,0,0,0,1";

    let (share, fixed_share) = (settings.text.share(), settings.text.fixed_share());

    let kinds = [
        (&settings.text.font, "font", POINTS * share),
        (&settings.text.font, "menuFont", POINTS * share),
        (&settings.text.font, "toolBarFont", POINTS * share),
        (
            &settings.text.font,
            "smallestReadableFont",
            OF_THE_SMALL * share,
        ),
        (&settings.text.fixed_font, "fixed", POINTS * fixed_share),
    ];
    let mut text = "[General]\n".to_owned();

    for (family, name, points) in kinds {
        if let Some(family) = family {
            let _ = writeln!(text, "{name}[$i]={family},{},{REST}", points.round());
        }
    }

    text
}

pub fn icons(settings: &Settings) -> String {
    let usual = match settings.appearance {
        Appearance::Dark => "Papirus-Dark",
        Appearance::Light => "Papirus-Light",
    };

    format!(
        "[Icons]\nTheme[$i]={}\n",
        settings.icons.theme.as_deref().unwrap_or(usual)
    )
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;

    use super::{colours, letters};

    #[test]
    fn what_kde_reads_cannot_be_overruled_by_what_a_person_chose_there() {
        let mut settings = Settings::default();

        let text = colours(&settings);

        assert!(text.contains("\n[Colors:Window][$i]\nBackgroundNormal="));
        assert!(
            text.lines()
                .filter(|line| line.starts_with("[Colors:"))
                .all(|line| line.ends_with("[$i]"))
        );
        assert_eq!(letters(&settings), "[General]\n");

        settings.text.font = Some("Inter".to_owned());

        assert!(letters(&settings).contains("\nfont[$i]=Inter,10,-1,5,400,"));
    }
}
