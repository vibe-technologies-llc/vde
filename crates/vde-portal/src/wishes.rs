use std::collections::BTreeMap;

use vde_config::{Settings, TitleBarClick, TitleButtons, gtk};
use vde_theme::Appearance;
use zbus::Variant;

pub const APPEARANCE: &str = "org.freedesktop.appearance";
pub const INTERFACE: &str = "org.gnome.desktop.interface";
pub const OF_WINDOWS: &str = "org.gnome.desktop.wm.preferences";

#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Number(u32),
    Truth(bool),
    Length(i32),
    Share(f64),
    Text(String),
    Colour((f64, f64, f64)),
}

pub type Wishes = BTreeMap<&'static str, BTreeMap<&'static str, Wish>>;

impl Wish {
    pub fn variant(&self) -> Variant<'static> {
        match self {
            Self::Number(number) => Variant::from(*number),
            Self::Truth(truth) => Variant::from(*truth),
            Self::Length(length) => Variant::from(*length),
            Self::Share(share) => Variant::from(*share),
            Self::Text(text) => Variant::from(text.clone()),
            Self::Colour(colour) => Variant::from(*colour),
        }
    }
}

pub fn of(settings: &Settings) -> Wishes {
    const PREFERS_DARK: u32 = 1;
    const PREFERS_LIGHT: u32 = 2;

    let is_dark = settings.appearance == Appearance::Dark;
    let accent = settings.theme().accent;
    let part = |part: u8| f64::from(part) / f64::from(u8::MAX);
    let text = |text: &str| Wish::Text(text.to_owned());

    let mut interface = BTreeMap::from([
        (
            "color-scheme",
            text(if is_dark {
                "prefer-dark"
            } else {
                "prefer-light"
            }),
        ),
        ("gtk-theme", Wish::Text(gtk::theme(settings))),
        ("font-name", Wish::Text(gtk::interface_font(settings))),
        ("monospace-font-name", Wish::Text(gtk::fixed_font(settings))),
        ("enable-animations", Wish::Truth(settings.motion.is_on)),
        ("text-scaling-factor", Wish::Share(settings.text.share())),
        (
            "cursor-size",
            Wish::Length(i32::try_from(gtk::pointer_size(settings)).unwrap_or(i32::MAX)),
        ),
    ]);
    let themes = [
        ("icon-theme", Some(settings.worn_icons().to_owned())),
        ("cursor-theme", Some(settings.pointer.worn())),
    ];

    interface.extend(
        themes
            .into_iter()
            .filter_map(|(key, theme)| Some((key, Wish::Text(theme?)))),
    );

    BTreeMap::from([
        (
            APPEARANCE,
            BTreeMap::from([
                (
                    "color-scheme",
                    Wish::Number(if is_dark { PREFERS_DARK } else { PREFERS_LIGHT }),
                ),
                (
                    "accent-color",
                    Wish::Colour((part(accent.red), part(accent.green), part(accent.blue))),
                ),
                (
                    "contrast",
                    Wish::Number(u32::from(settings.ease.is_in_high_contrast)),
                ),
                (
                    "reduced-motion",
                    Wish::Number(u32::from(settings.motion.is_reduced())),
                ),
            ]),
        ),
        (INTERFACE, interface),
        (
            OF_WINDOWS,
            BTreeMap::from([
                (
                    "button-layout",
                    text(
                        match (settings.windows.buttons, settings.windows.shows_icons) {
                            (TitleButtons::Right, true) => "icon:minimize,maximize,close",
                            (TitleButtons::Right, false) => ":minimize,maximize,close",
                            (TitleButtons::Left, true) => "close,minimize,maximize,icon:",
                            (TitleButtons::Left, false) => "close,minimize,maximize:",
                        },
                    ),
                ),
                (
                    "action-double-click-titlebar",
                    text(gnome_titlebar_action(settings.windows.double_click)),
                ),
                (
                    "action-middle-click-titlebar",
                    text(gnome_titlebar_action(settings.windows.middle_click)),
                ),
                (
                    "action-right-click-titlebar",
                    text(gnome_titlebar_action(settings.windows.right_click)),
                ),
            ]),
        ),
    ])
}

const fn gnome_titlebar_action(action: TitleBarClick) -> &'static str {
    match action {
        TitleBarClick::Maximize => "toggle-maximize",
        TitleBarClick::Minimize => "minimize",
        TitleBarClick::SendBehind => "lower",
        TitleBarClick::Menu => "menu",
        TitleBarClick::StayOnTop | TitleBarClick::Close | TitleBarClick::Nothing => "none",
    }
}

pub fn is_asked_for(namespace: &str, asked: &[String]) -> bool {
    asked.is_empty()
        || asked.iter().any(|asked| {
            asked.is_empty()
                || asked == namespace
                || asked
                    .strip_suffix(".*")
                    .is_some_and(|family| namespace.starts_with(family))
        })
}

pub fn changed(before: &Wishes, after: &Wishes) -> Vec<(&'static str, &'static str, Wish)> {
    after
        .iter()
        .flat_map(|(namespace, wishes)| {
            wishes
                .iter()
                .map(move |(key, wish)| (*namespace, *key, wish.clone()))
        })
        .filter(|(namespace, key, wish)| {
            before.get(namespace).and_then(|wishes| wishes.get(key)) != Some(wish)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_config::{Motion, Movement, Settings, TitleBarClick};
    use vde_theme::Appearance;

    use super::{APPEARANCE, OF_WINDOWS, Wish, changed, is_asked_for, of};

    #[test]
    fn a_change_of_the_look_tells_only_what_changed_with_it() {
        let dark = of(&Settings::default());
        let light = of(&Settings {
            appearance: Appearance::Light,
            ..Settings::default()
        });

        let told = changed(&dark, &light);

        assert_eq!(told.len(), 5);
        assert!(told.contains(&(APPEARANCE, "color-scheme", Wish::Number(2))));
        assert!(told.iter().any(|(_, key, wish)| {
            *key == "icon-theme" && *wish == Wish::Text("VDE-Light".to_owned())
        }));
        assert!(changed(&dark, &dark).is_empty());
    }

    #[test]
    fn programs_are_told_to_move_less_for_who_wants_it_calm_or_still() {
        let told = |motion| {
            let wishes = of(&Settings {
                motion,
                ..Settings::default()
            });

            wishes[APPEARANCE]["reduced-motion"].clone()
        };
        let calm = Motion {
            style: Movement::Calm,
            ..Motion::default()
        };
        let still = Motion {
            is_on: false,
            ..Motion::default()
        };

        assert_eq!(
            [Motion::default(), calm, still].map(told),
            [0, 1, 1].map(Wish::Number)
        );
    }

    #[test]
    fn a_family_of_names_is_asked_for_by_its_beginning() {
        let asked = |asked: &[&str]| {
            let asked: Vec<String> = asked.iter().map(|asked| (*asked).to_owned()).collect();

            is_asked_for(APPEARANCE, &asked)
        };

        assert!(asked(&[]));
        assert!(asked(&[""]));
        assert!(asked(&["org.freedesktop.*"]));
        assert!(asked(&["org.kde", APPEARANCE]));
        assert!(!asked(&["org.gnome.*"]));
        assert!(!asked(&["org.freedesktop"]));
    }

    #[test]
    fn title_bar_clicks_are_handed_over_in_the_gnome_windows_namespace() {
        let mut settings = Settings::default();

        settings.windows.double_click = TitleBarClick::Minimize;
        settings.windows.middle_click = TitleBarClick::SendBehind;
        settings.windows.right_click = TitleBarClick::Nothing;

        let wishes = of(&settings);

        assert_eq!(
            wishes[OF_WINDOWS]["action-double-click-titlebar"],
            Wish::Text("minimize".to_owned())
        );
        assert_eq!(
            wishes[OF_WINDOWS]["action-middle-click-titlebar"],
            Wish::Text("lower".to_owned())
        );
        assert_eq!(
            wishes[OF_WINDOWS]["action-right-click-titlebar"],
            Wish::Text("none".to_owned())
        );
    }
}
