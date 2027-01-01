use std::{collections::HashMap, io};

use vde_wayland::{Pass, Sight};
use vde_work::{Asked, answered_with};
use zbus::Variant;

use crate::files::{Options, Results, said};

pub const TARGETS: u32 = SCREEN | WINDOW | AREA | ACTIVE_WINDOW;

const SCREEN: u32 = 1;
const WINDOW: u32 = 2;
const AREA: u32 = 4;
const ACTIVE_WINDOW: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    Part,
    Screen,
    Window,
    Colour,
}

impl Shot {
    pub fn wanted(options: &Options) -> Self {
        let flag = |name| said::<bool>(options, name).unwrap_or_default();

        if flag("interactive") || !flag("permission_store_checked") {
            return Self::Part;
        }

        match said(options, "target") {
            None | Some(SCREEN) => Self::Screen,
            Some(ACTIVE_WINDOW) => Self::Window,
            Some(_) => Self::Part,
        }
    }

    const fn argument(self) -> &'static str {
        match self {
            Self::Part => "part",
            Self::Screen => "screen",
            Self::Window => "window",
            Self::Colour => "colour",
        }
    }

    pub fn told(self, said: &str) -> Option<Results> {
        let said = said.trim();

        if self != Self::Colour {
            return (!said.is_empty())
                .then(|| HashMap::from([("uri", Variant::from(said.to_owned()))]));
        }

        let parts: Vec<f64> = said
            .split(' ')
            .filter_map(|part| part.parse().ok())
            .collect();
        let [red, green, blue] = parts[..] else {
            return None;
        };

        Some(HashMap::from([(
            "color",
            Variant::from((red, green, blue)),
        )]))
    }

    pub fn taken(self, sight: Sight, asked: &Asked) -> io::Result<Option<String>> {
        let on = sight
            .screen_in_use
            .map(|screen| ["--on".to_owned(), screen]);
        let seen = sight
            .windows
            .iter()
            .flat_map(|window| ["--sees".to_owned(), window.to_string()]);

        let arguments = [self.argument().to_owned(), "--tell".to_owned()]
            .into_iter()
            .chain(on.into_iter().flatten())
            .chain(seen);
        let pass = Pass::for_everything()
            .inspect_err(|error| eprintln!("vde-portal: nothing is let in to the screens: {error}"))
            .ok();
        let handed_over = pass.as_ref().map(Pass::handed_over);

        let said = answered_with("vde-shot", arguments, handed_over, &[], asked)?;

        Ok(said.map(|said| String::from_utf8_lossy(&said).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::{OwnedVariant, Variant};

    use super::{ACTIVE_WINDOW, SCREEN, Shot, WINDOW};
    use crate::files::Options;

    fn options<const COUNT: usize>(said: [(&str, Variant<'static>); COUNT]) -> Options {
        HashMap::from(
            said.map(|(name, value)| (name.to_owned(), OwnedVariant::try_from(value).unwrap())),
        )
    }

    #[test]
    fn a_program_nobody_allowed_to_look_has_the_person_choose() {
        let wanted = |is_checked: bool, target: u32| {
            Shot::wanted(&options([
                ("permission_store_checked", Variant::from(is_checked)),
                ("target", Variant::from(target)),
            ]))
        };

        assert_eq!(Shot::wanted(&Options::new()), Shot::Part);
        assert_eq!(wanted(false, SCREEN), Shot::Part);
        assert_eq!(wanted(true, SCREEN), Shot::Screen);
        assert_eq!(wanted(true, ACTIVE_WINDOW), Shot::Window);
        assert_eq!(wanted(true, WINDOW), Shot::Part);
    }

    #[test]
    fn what_was_taken_is_told_as_an_address_or_as_a_colour() {
        let address = Shot::Part.told("file:///a.png\n").unwrap();
        let colour = Shot::Colour.told("1 0.5 0\n").unwrap();

        assert_eq!(address["uri"], Variant::from("file:///a.png"));
        assert_eq!(colour["color"], Variant::from((1.0, 0.5, 0.0)));
        assert!(Shot::Part.told("").is_none());
        assert!(Shot::Colour.told("1 0.5").is_none());
    }
}
