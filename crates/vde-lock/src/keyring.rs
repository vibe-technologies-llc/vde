use std::time::Duration;

use rustix::process::getuid;
use vde_core::Secret;
use vde_vault::{Error, HandedOver, Line, Reply, Request, Result, handed_over_at};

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

fn reached() -> Result<Line> {
    const PATIENCE: Duration = Duration::from_secs(15);

    let line = Line::here()?;

    line.stream()
        .set_read_timeout(Some(PATIENCE))
        .and_then(|()| line.stream().set_write_timeout(Some(PATIENCE)))
        .map_err(|source| Error::LineBroke { source })?;
    Ok(line)
}

fn opened_by_who_signed_in() -> Result<()> {
    let mut line = reached()?;

    let Reply::Stands(stands) = line.asks(&Request::Stands)? else {
        return Ok(());
    };
    let Some(mut handed) = HandedOver::by_the_login(&handed_over_at(getuid().as_raw()))? else {
        return Ok(());
    };

    let opened = line.asks(&Request::Opens {
        recipe: stands.recipe,
        key: handed.key(&stands.recipe)?,
        is_checked: true,
    })?;

    if opened == Reply::WrongKey
        && let Some(key) = handed.key_of_the_former_password(&stands.recipe)
    {
        line.asks(&Request::Opens {
            recipe: stands.recipe,
            key,
            is_checked: false,
        })?;
    }

    Ok(())
}

fn opened(password: &Secret) -> Result<()> {
    let mut line = reached()?;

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
    if let Err(error) = reached().and_then(|mut line| line.asks(request)) {
        is_missed(&error);
    }
}

fn is_missed(error: &Error) {
    if !matches!(error, Error::NobodyHome { .. }) {
        eprintln!("vde-lock: the keyring did not hear of it: {error}");
    }
}
