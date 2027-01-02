use serde::{Deserialize, Serialize};
use vde_core::Rgb;

use crate::wear::{BLACK, WHITE, Wear, apart, luminance};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Theme {
    pub background: Rgb,
    pub foreground: Rgb,
    pub accent: Rgb,
    pub faint: Rgb,
    pub danger: Rgb,
    pub warning: Rgb,
    pub success: Rgb,
    pub info: Rgb,
    #[serde(default)]
    pub is_satin: bool,
}

impl Appearance {
    pub const fn other(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

impl Theme {
    pub const fn of(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Dark => Self {
                background: Rgb::new(0x0f, 0x0f, 0x11),
                foreground: Rgb::new(0xdc, 0xdc, 0xe0),
                accent: Rgb::new(0xc4, 0xa7, 0xe7),
                faint: Rgb::new(0x6e, 0x6e, 0x7a),
                danger: Rgb::new(0xe5, 0x73, 0x7f),
                warning: Rgb::new(0xe0, 0xb8, 0x72),
                success: Rgb::new(0x8f, 0xc9, 0x8b),
                info: Rgb::new(0x7e, 0xa6, 0xe0),
                is_satin: false,
            },
            Appearance::Light => Self {
                background: Rgb::new(0xfa, 0xfa, 0xfb),
                foreground: Rgb::new(0x26, 0x26, 0x2b),
                accent: Rgb::new(0x7a, 0x4f, 0xb5),
                faint: Rgb::new(0x55, 0x55, 0x5f),
                danger: Rgb::new(0xb3, 0x30, 0x3f),
                warning: Rgb::new(0x8a, 0x5d, 0x00),
                success: Rgb::new(0x2f, 0x7a, 0x34),
                info: Rgb::new(0x25, 0x59, 0xa8),
                is_satin: false,
            },
        }
    }
}

impl Theme {
    #[must_use]
    pub const fn in_satin(self, is_satin: bool) -> Self {
        Self { is_satin, ..self }
    }

    #[must_use]
    pub fn in_high_contrast(self) -> Self {
        let [background, foreground] = if luminance(self.background) < luminance(self.foreground) {
            [BLACK, WHITE]
        } else {
            [WHITE, BLACK]
        };

        Self {
            background,
            foreground,
            ..self
        }
    }

    pub fn is_in_high_contrast(&self) -> bool {
        let both = [self.background, self.foreground];

        both == [BLACK, WHITE] || both == [WHITE, BLACK]
    }

    #[must_use]
    pub fn with_accent(self, accent: Rgb) -> Self {
        const DANGERS: [Rgb; 5] = [
            Rgb::new(0xff, 0x45, 0x45),
            Rgb::new(0x9a, 0x00, 0x18),
            Rgb::new(0xff, 0x7a, 0x3c),
            Rgb::new(0xa8, 0x3c, 0x00),
            Rgb::new(0xd4, 0x20, 0x70),
        ];
        const WARNINGS: [Rgb; 4] = [
            Rgb::new(0xff, 0x9d, 0x4a),
            Rgb::new(0xb5, 0x40, 0x00),
            Rgb::new(0xf6, 0xe8, 0x5c),
            Rgb::new(0x66, 0x60, 0x00),
        ];

        let worn = Self { accent, ..self };

        if accent == self.accent {
            return self;
        }

        let danger = told_apart(self.danger, &DANGERS, |danger| {
            let wear = Wear::of(Self { danger, ..worn });

            (wear.danger, wear.accent)
        });
        let warning = told_apart(self.warning, &WARNINGS, |warning| {
            let wear = Wear::of(Self { warning, ..worn });

            (wear.warning, wear.accent)
        });

        Self {
            danger,
            warning,
            ..worn
        }
    }
}

fn told_apart(usual: Rgb, others: &[Rgb], worn: impl Fn(Rgb) -> (Rgb, Rgb)) -> Rgb {
    const ENOUGH: f32 = 55.0;

    let away = |colour: Rgb| {
        let (colour, accent) = worn(colour);

        apart(colour, accent)
    };

    if away(usual) >= ENOUGH {
        return usual;
    }

    others
        .iter()
        .copied()
        .find(|colour| away(*colour) >= ENOUGH)
        .or_else(|| {
            others
                .iter()
                .copied()
                .max_by(|one, other| away(*one).total_cmp(&away(*other)))
        })
        .unwrap_or(usual)
}

impl From<&Theme> for Theme {
    fn from(theme: &Theme) -> Self {
        *theme
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::{Appearance, Theme};
    use crate::{
        Accent,
        wear::{Wear, apart, contrast},
    };

    const LOOKS: [Appearance; 2] = [Appearance::Dark, Appearance::Light];

    #[test]
    fn danger_and_warning_are_never_taken_for_the_accent() {
        const STEP: usize = 51;

        let parts = || (0..=u8::MAX).step_by(STEP);
        let own = parts().flat_map(|red| {
            parts().flat_map(move |green| parts().map(move |blue| Rgb::new(red, green, blue)))
        });
        let all = Accent::READY
            .map(|(_, accent)| accent)
            .into_iter()
            .chain(own.map(Accent::Own));

        for accent in all {
            for look in LOOKS {
                let wear = Wear::of(Theme::of(look).with_accent(accent.seen_in(look, None)));

                assert!(
                    apart(wear.danger, wear.accent) >= 40.0,
                    "danger as {accent} in {look:?}: {} {}",
                    wear.danger,
                    wear.accent
                );
                assert!(
                    apart(wear.warning, wear.accent) >= 40.0,
                    "warning as {accent} in {look:?}: {} {}",
                    wear.warning,
                    wear.accent
                );
                assert!(contrast(wear.on_accent, wear.accent) >= 4.0);
                assert!(contrast(wear.accent, wear.ground) >= 2.5);
            }
        }
    }

    #[test]
    fn the_usual_accent_leaves_the_theme_as_it_is() {
        for look in LOOKS {
            let theme = Theme::of(look);

            assert_eq!(
                theme.with_accent(Accent::default().seen_in(look, None)),
                theme
            );
        }
    }
}
