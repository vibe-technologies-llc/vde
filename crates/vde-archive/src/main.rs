mod app;
mod error;
#[cfg(test)]
mod pictures;
mod prefs;
#[cfg(test)]
mod speed;
#[cfg(test)]
mod tests;
mod tree;
mod view;
mod words;
mod worker;

use std::{
    env,
    ffi::OsStr,
    path::{self, PathBuf},
    process::ExitCode,
};

use crate::{
    app::{ArchiveApp, Launch},
    error::{Error, Result},
};

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    if let Some(read) = vde_packing::reads_apart() {
        return read;
    }

    if let Some(read) = vde_apart::serves(&[&worker::ARCHIVES]) {
        return read;
    }

    vde_picture::warms_up();
    vde_toolkit::config::speak();
    vde_core::outcome("vde-archive", done())
}

fn done() -> Result<()> {
    let launch = parse_args(env::args_os().skip(1))?;

    worker::clear_what_was_left();

    let ran = vde_toolkit::run_in_a_house(None, String::new(), move |_| {
        ArchiveApp::new(launch.clone())
    });

    worker::cleanup_session_dir();
    Ok(ran?)
}

fn parse_args(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Launch> {
    const PACK: &str = "--pack";

    let (flags, paths): (Vec<_>, Vec<_>) = args.partition(|arg| arg == PACK);
    let paths = paths
        .iter()
        .map(|arg| resolve_arg(arg))
        .collect::<Result<Vec<_>>>()?;

    Ok(match paths.as_slice() {
        [] => Launch::Empty,
        _ if !flags.is_empty() => Launch::Pack(paths),
        [first, ..] => Launch::Open(first.clone()),
    })
}

fn resolve_arg(said: &OsStr) -> Result<PathBuf> {
    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| PathBuf::from(said));

    path::absolute(&path).map_err(|source| Error::Path { path, source })
}
