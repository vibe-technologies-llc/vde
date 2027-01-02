mod app;
mod error;
mod filter;
mod install;
mod kept;
mod menu;
#[cfg(test)]
mod pictures;
mod preview;
#[cfg(test)]
mod tests;
mod view;
mod words;
mod worker;

use std::{
    env,
    path::{self, PathBuf},
    process::ExitCode,
};

use vde_toolkit::Started;

use crate::{app::FontsApp, error::Result};

fn main() -> ExitCode {
    if let Some(code) = vde_faces::reads_apart() {
        return code;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-fonts", done())
}

fn done() -> Result<()> {
    let open_path = env::args_os().nth(1).and_then(|arg| {
        let raw = arg
            .to_str()
            .and_then(vde_core::path_of)
            .unwrap_or_else(|| PathBuf::from(&arg));

        path::absolute(raw).ok()
    });
    let said = open_path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();

    let alone = match Started::as_the_only("vde-fonts", &said) {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-fonts: nobody knows whether it is open already: {error}");
            None
        }
    };

    Ok(vde_toolkit::run(FontsApp::to_be_served(alone, open_path))?)
}
