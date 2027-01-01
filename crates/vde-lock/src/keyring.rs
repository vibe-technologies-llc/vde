use vde_core::Secret;
use vde_vault::{Error, Line, Reply, Request, Result};

pub fn is_told_of_the_lock() {
    tells(&Request::ScreenIsLocked);
}

pub fn is_told_of_the_opening() {
    tells(&Request::ScreenIsOpen);
}

pub fn opens_with(password: &Secret) {
    if let Err(error) = opened(password) {
        is_missed(&error);
    }

    is_told_of_the_opening();
}

fn opened(password: &Secret) -> Result<()> {
    let mut line = Line::here()?;

    if let Reply::Stands(stands) = line.asks(&Request::Stands)? {
        line.asks(&Request::Opens {
            recipe: stands.recipe,
            key: stands.recipe.makes(password)?,
            is_checked: true,
        })?;
    }

    Ok(())
}

fn tells(request: &Request) {
    if let Err(error) = Line::here().and_then(|mut line| line.asks(request)) {
        is_missed(&error);
    }
}

fn is_missed(error: &Error) {
    if !matches!(error, Error::NobodyHome { .. }) {
        eprintln!("vde-lock: the keyring did not hear of it: {error}");
    }
}
