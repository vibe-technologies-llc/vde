mod app;
mod count;
mod error;
#[cfg(test)]
mod imagined;
mod parts;
#[cfg(test)]
mod pictures;
mod places;
mod rings;
mod search;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timing;
mod view;
mod when;
mod words;

use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};

use crate::{app::SpaceApp, error::Result};

fn main() -> ExitCode {
    vde_toolkit::config::speak();
    vde_core::outcome("vde-space", done())
}

fn done() -> Result<()> {
    let folder = target_from(env::args_os().nth(1));

    Ok(vde_toolkit::run(SpaceApp::new(folder))?)
}

fn target_from(arg: Option<OsString>) -> PathBuf {
    let Some(said) = arg else {
        return env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    };
    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| PathBuf::from(&said));
    let resolved = std::path::absolute(&path).unwrap_or(path);

    if resolved.is_file() {
        resolved.parent().map_or(resolved.clone(), PathBuf::from)
    } else {
        resolved
    }
}
