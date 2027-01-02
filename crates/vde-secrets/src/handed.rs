use std::{path::Path, sync::Arc, thread};

use parking_lot::Mutex;
use rustix::process::getuid;
use vde_vault::{HandedOver, Recipe, handed_over_at};

use crate::safe::{Opened, Refusal, Safe};

pub fn opens_with_the_login(safe: &Arc<Mutex<Safe>>) {
    let path = handed_over_at(getuid().as_raw());

    if !path.exists() {
        return;
    }

    let recipe = safe.lock().stands().recipe;

    safe.lock().shuts_for_now(true);

    let safe = Arc::clone(safe);

    thread::spawn(move || {
        if let Err(error) = opened_by(&path, &recipe, &safe) {
            eprintln!("vde-secrets: the login did not open the keyring: {error}");
        }

        safe.lock().shuts_for_now(false);
    });
}

fn opened_by(path: &Path, recipe: &Recipe, safe: &Mutex<Safe>) -> Result<(), Refusal> {
    let Some(mut handed) = HandedOver::by_the_login(path)? else {
        return Ok(());
    };
    let key = handed.key(recipe)?;
    let opened = safe.lock().opens(*recipe, &key, true)?;

    if opened == Opened::WrongKey
        && let Some(former) = handed.key_of_the_former_password(recipe)
    {
        safe.lock().opens(*recipe, &former, false)?;
    }

    Ok(())
}
