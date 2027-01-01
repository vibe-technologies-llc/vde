use rustix::process::getuid;
use vde_core::Secret;
use vde_vault::{Error, Line, Reply, Request, Result, handed_over_at, key_handed_over};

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

pub fn opens_with_the_key_handed_over() {
    if let Err(error) = opened_by_who_signed_in() {
        is_missed(&error);
    }

    is_told_of_the_opening();
}

fn opened_by_who_signed_in() -> Result<()> {
    let mut line = Line::here()?;

    if let Reply::Stands(stands) = line.asks(&Request::Stands)?
        && let Some(key) = key_handed_over(&handed_over_at(getuid().as_raw()), &stands.recipe)?
    {
        line.asks(&Request::Opens {
            recipe: stands.recipe,
            key,
            is_checked: true,
        })?;
    }

    Ok(())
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
