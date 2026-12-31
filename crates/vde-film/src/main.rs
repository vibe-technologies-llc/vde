mod camera;
mod door;
mod error;

use std::{
    env,
    ffi::OsString,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, ExitCode},
};

use vde_core::Rect;
use vde_status::Ear;
use vde_wayland::ToCast;

use crate::{
    camera::Camera,
    error::{Error, Result},
};

#[derive(Debug, PartialEq, Eq)]
struct Asked {
    what: ToCast,
    part: Option<Rect>,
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

    Camera::before(&asked.what, asked.part, asked.has_the_pointer)?
        .films(&asked.path, asked.ears)?;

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
            "screen" => ToCast::Screen(name),
            "window" => ToCast::Window(name),
            _ => return None,
        },
        part: None,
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
                let mut number = || said.next()?.to_str()?.parse::<i32>().ok();

                asked.part = Some(Rect::new(number()?, number()?, number()?, number()?));
            }

            "--then" => asked.then = said.by_ref().collect(),
            _ => return None,
        }
    }

    Some(asked)
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::PathBuf};

    use vde_core::Rect;
    use vde_status::Ear;
    use vde_wayland::ToCast;

    use super::{Asked, asked};

    fn heard(said: &str) -> Option<Asked> {
        asked(said.split(' ').map(OsString::from))
    }

    #[test]
    fn what_is_filmed_is_named_and_the_rest_only_when_asked_for() {
        assert_eq!(
            heard("screen DP-1 /a.mp4"),
            Some(Asked {
                what: ToCast::Screen("DP-1".to_owned()),
                part: None,
                has_the_pointer: false,
                ears: Vec::new(),
                then: Vec::new(),
                path: PathBuf::from("/a.mp4"),
            })
        );
        assert_eq!(
            heard("window vde-3-7 /a.mp4 --pointer --sound --part 1 2 30 40 --then tell --it"),
            Some(Asked {
                what: ToCast::Window("vde-3-7".to_owned()),
                part: Some(Rect::new(1, 2, 30, 40)),
                has_the_pointer: true,
                ears: vec![Ear::Computer],
                then: vec!["tell".into(), "--it".into()],
                path: PathBuf::from("/a.mp4"),
            })
        );
        assert_eq!(heard("screen DP-1"), None);
        assert_eq!(heard("screen DP-1 /a.mp4 --part 1 2"), None);
        assert_eq!(heard("moon DP-1 /a.mp4"), None);
    }
}
