mod camera;
mod door;
mod error;
mod sheets;

use std::{
    env,
    ffi::OsString,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, ExitCode},
};

use vde_core::{Rect, Size};
use vde_status::Ear;
use vde_wayland::ToCast;

use crate::{
    camera::{Camera, Piece, Wanted},
    error::{Error, Result},
};

#[derive(Debug, PartialEq, Eq)]
struct Asked {
    what: Wanted,
    has_the_pointer: bool,
    ears: Vec<Ear>,
    then: Vec<OsString>,
    path: PathBuf,
}

fn main() -> ExitCode {
    vde_core::outcome("vde-film", done())
}

fn done() -> Result<()> {
    let asked = asked(env::args_os().skip(1)).ok_or(Error::NotAsked)?;

    Camera::before(&asked.what, asked.has_the_pointer)?.films(&asked.path, asked.ears)?;

    let mut then = asked.then.into_iter();

    then.next().map_or(Ok(()), |program| {
        let source = Command::new(program).args(then).arg(&asked.path).exec();

        Err(Error::NotTold { source })
    })
}

fn asked(mut said: impl Iterator<Item = OsString>) -> Option<Asked> {
    let kind = said.next()?;
    let name = said.next()?.into_string().ok()?;

    let mut asked = Asked {
        what: match kind.to_str()? {
            "screen" => Wanted::One(ToCast::Screen(name), None),
            "window" => Wanted::One(ToCast::Window(name), None),

            "screens" => {
                let (width, height) = name.split_once('x')?;

                Wanted::Across {
                    size: Size {
                        width: width.parse().ok()?,
                        height: height.parse().ok()?,
                    },
                    pieces: Vec::new(),
                }
            }

            _ => return None,
        },
        has_the_pointer: false,
        ears: Vec::new(),
        then: Vec::new(),
        path: PathBuf::from(said.next()?),
    };

    while let Some(word) = said.next() {
        match word.to_str()? {
            "--pointer" => asked.has_the_pointer = true,
            "--sound" => asked.ears.push(Ear::Computer),
            "--microphone" => asked.ears.push(Ear::Microphone),

            "--part" => {
                let Wanted::One(_, part) = &mut asked.what else {
                    return None;
                };

                *part = Some(rect(&mut said)?);
            }

            "--piece" => {
                let Wanted::Across { pieces, .. } = &mut asked.what else {
                    return None;
                };

                pieces.push(Piece {
                    screen: said.next()?.into_string().ok()?,
                    from: rect(&mut said)?,
                    to: rect(&mut said)?,
                });
            }

            "--then" => asked.then = said.by_ref().collect(),
            _ => return None,
        }
    }

    let is_of_nothing = matches!(&asked.what, Wanted::Across { pieces, .. } if pieces.is_empty());

    (!is_of_nothing).then_some(asked)
}

fn rect(said: &mut impl Iterator<Item = OsString>) -> Option<Rect> {
    let mut number = || said.next()?.to_str()?.parse::<i32>().ok();

    Some(Rect::new(number()?, number()?, number()?, number()?))
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::PathBuf};

    use vde_core::{Rect, Size};
    use vde_status::Ear;
    use vde_wayland::ToCast;

    use super::{Asked, Piece, Wanted, asked};

    fn heard(said: &str) -> Option<Asked> {
        asked(said.split(' ').map(OsString::from))
    }

    #[test]
    fn what_is_filmed_is_named_and_the_rest_only_when_asked_for() {
        assert_eq!(
            heard("screen DP-1 /a.mp4"),
            Some(Asked {
                what: Wanted::One(ToCast::Screen("DP-1".to_owned()), None),
                has_the_pointer: false,
                ears: Vec::new(),
                then: Vec::new(),
                path: PathBuf::from("/a.mp4"),
            })
        );
        assert_eq!(
            heard("window vde-3-7 /a.mp4 --pointer --sound --part 1 2 30 40 --then tell --it"),
            Some(Asked {
                what: Wanted::One(
                    ToCast::Window("vde-3-7".to_owned()),
                    Some(Rect::new(1, 2, 30, 40))
                ),
                has_the_pointer: true,
                ears: vec![Ear::Computer],
                then: vec!["tell".into(), "--it".into()],
                path: PathBuf::from("/a.mp4"),
            })
        );
        assert_eq!(
            heard("screens 60x40 /a.mp4 --piece DP-1 5 6 20 40 0 0 20 40 --piece DP-2 0 0 20 20 20 0 40 40")
                .map(|asked| asked.what),
            Some(Wanted::Across {
                size: Size {
                    width: 60,
                    height: 40
                },
                pieces: vec![
                    Piece {
                        screen: "DP-1".to_owned(),
                        from: Rect::new(5, 6, 20, 40),
                        to: Rect::new(0, 0, 20, 40),
                    },
                    Piece {
                        screen: "DP-2".to_owned(),
                        from: Rect::new(0, 0, 20, 20),
                        to: Rect::new(20, 0, 40, 40),
                    },
                ],
            })
        );
        assert_eq!(heard("screens 60x40 /a.mp4"), None);
        assert_eq!(heard("screens 60x40 /a.mp4 --part 1 2 3 4"), None);
        assert_eq!(
            heard("screen DP-1 /a.mp4 --piece DP-1 1 2 3 4 5 6 7 8"),
            None
        );
        assert_eq!(heard("screen DP-1"), None);
        assert_eq!(heard("screen DP-1 /a.mp4 --part 1 2"), None);
        assert_eq!(heard("moon DP-1 /a.mp4"), None);
    }
}
