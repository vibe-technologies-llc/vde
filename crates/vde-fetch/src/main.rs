mod app;
mod awake;
mod behind;
mod cookies;
mod engine;
mod error;
mod fetches;
mod kinds;
#[cfg(test)]
mod made_up;
mod offering;
mod opening;
#[cfg(test)]
mod pictures;
mod prefs;
mod providers;
#[cfg(test)]
mod real;
mod remembered;
mod rpc;
#[cfg(test)]
mod tests;
mod tree;
mod view;
mod words;

use std::{env, ffi::OsString, path, process::ExitCode, sync::Arc};

use vde_toolkit::{Arrival, Started, config::state_file};

use crate::{
    app::FetchApp,
    awake::Awake,
    behind::{Behind, PROGRAM},
    error::{Error, Result},
    fetches::{is_a_link, links_in},
    prefs::Prefs,
    providers::Places,
    rpc::SecretFile,
};

const SECRET: &str = "vde/downloads.secret";

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome(PROGRAM, done())
}

fn done() -> Result<()> {
    const OFFER: &str = "--offer";

    let mut said = env::args_os().skip(1).peekable();

    if said.next_if(|said| said == OFFER).is_some() {
        for link in said.filter_map(|link| link.into_string().ok()) {
            offering::offers(link);
        }

        return Ok(());
    }

    let links = said.map(link_said).collect::<Result<Vec<_>>>()?;
    let said = links.join("\n");

    let alone = match Started::as_the_only(PROGRAM, &said) {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("{PROGRAM}: nobody knows whether it is open already: {error}");
            None
        }
    };

    let prefs = Prefs::load();
    let places = Places::of_the_person();

    let behind = Behind::begun(|tells| engine::begun(&prefs, places.clone(), tells))?;

    behind.stays_awake(prefs.stays_awake);
    behind.keeps_awake_by(Awake::on_the_session_bus());
    behind.knows(&prefs);

    if let Some(places) = places {
        behind.finds_providers_in(places);
    }

    if let (Some(secret), Some(home)) = (state_file(SECRET), env::home_dir()) {
        behind.lives_in(SecretFile::at(secret), home);
    }

    behind.serves();

    if let Some(alone) = alone {
        let asked = Arc::downgrade(&behind);

        alone.hears(move |again| {
            asked
                .upgrade()
                .is_some_and(|behind| behind.is_asked_again(again))
        });
    }

    let shown = Arc::clone(&behind);

    let ran = vde_toolkit::run_in_a_house(None, said, move |arrival| {
        let links = match arrival {
            Arrival::Asked(said) => links_in(&said),
            Arrival::Moved(_) => Vec::new(),
        };

        FetchApp::new(Arc::clone(&shown), Prefs::load(), links)
    });

    behind.ends();
    Ok(ran?)
}

fn link_said(said: OsString) -> Result<String> {
    if let Some(link) = said.to_str().filter(|said| is_a_link(said)) {
        return Ok(link.to_owned());
    }

    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| said.into());

    path::absolute(&path)
        .map(|path| path.display().to_string())
        .map_err(|source| Error::Path { path, source })
}
