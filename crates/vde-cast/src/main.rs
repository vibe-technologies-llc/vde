mod error;
mod film;
mod looks;
mod negotiation;
mod sheets;

use std::{env, process::ExitCode};

use vde_core::{Rect, Size};
use vde_wayland::{ScreenRegion, ToCast};

use crate::{
    error::{Error, Result},
    film::{Film, Filmed},
};

fn main() -> ExitCode {
    vde_core::outcome("vde-cast", done())
}

fn done() -> Result<()> {
    let (what, has_the_pointer) = asked(env::args().skip(1)).ok_or(Error::NotAsked)?;

    Film::of(&what, has_the_pointer)?.runs()
}

fn asked(mut said: impl Iterator<Item = String>) -> Option<(Filmed, bool)> {
    let what = match (said.next()?.as_str(), said.next()?) {
        ("screen", name) => Filmed::Whole(ToCast::Screen(name)),
        ("window", identifier) => Filmed::Whole(ToCast::Window(identifier)),
        ("region", screen) => Filmed::Region(region_of(screen, &mut said)?),
        _ => return None,
    };

    Some((what, said.any(|word| word == "--pointer")))
}

fn region_of(screen: String, said: &mut impl Iterator<Item = String>) -> Option<ScreenRegion> {
    let mut number = || said.next()?.parse().ok();

    let of = Size {
        width: number()?,
        height: number()?,
    };
    let part = Rect::new(number()?, number()?, number()?, number()?);

    Some(ScreenRegion { screen, of, part })
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};
    use vde_wayland::{ScreenRegion, ToCast};

    use super::asked;
    use crate::film::Filmed;

    #[test]
    fn what_is_cast_is_named_and_the_pointer_is_in_it_only_when_asked_for() {
        let of = |said: &str| asked(said.split(' ').map(str::to_owned));

        assert_eq!(
            of("screen DP-1"),
            Some((Filmed::Whole(ToCast::Screen("DP-1".to_owned())), false))
        );
        assert_eq!(
            of("window vde-3-7 --pointer"),
            Some((Filmed::Whole(ToCast::Window("vde-3-7".to_owned())), true))
        );
        assert_eq!(of("screen"), None);
        assert_eq!(of("everything DP-1"), None);
    }

    #[test]
    fn a_region_is_asked_for_with_its_screen_and_nothing_less_than_all_of_it() {
        let of = |said: &str| asked(said.split(' ').map(str::to_owned));
        let region = ScreenRegion {
            screen: "DP-1".to_owned(),
            of: Size {
                width: 2560,
                height: 1440,
            },
            part: Rect::new(100, 50, 640, 480),
        };

        assert_eq!(
            of("region DP-1 2560 1440 100 50 640 480"),
            Some((Filmed::Region(region.clone()), false))
        );
        assert_eq!(
            of("region DP-1 2560 1440 100 50 640 480 --pointer"),
            Some((Filmed::Region(region), true))
        );
        assert_eq!(of("region DP-1"), None);
        assert_eq!(of("region DP-1 2560 1440 100 50 640"), None);
        assert_eq!(of("region DP-1 2560 1440 100 50 640 --pointer"), None);
    }
}
