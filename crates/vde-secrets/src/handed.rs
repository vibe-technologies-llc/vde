use std::{sync::Arc, thread};

use parking_lot::Mutex;
use rustix::process::getuid;
use vde_vault::{handed_over_at, key_handed_over};

use crate::safe::Safe;

pub fn opens_with_the_login(safe: &Arc<Mutex<Safe>>) {
    let path = handed_over_at(getuid().as_raw());

    if !path.exists() {
        return;
    }

    let recipe = safe.lock().stands().recipe;

    safe.lock().shuts_for_now(true);

    let safe = Arc::clone(safe);

    thread::spawn(move || {
        let handed = key_handed_over(&path, &recipe);
        let mut safe = safe.lock();

        let opened = match handed {
            Ok(Some(key)) => safe.opens(recipe, &key, true).err(),
            Ok(None) => None,

            Err(error) => {
                eprintln!("vde-secrets: no key came with the login: {error}");
                None
            }
        };

        if let Some(refusal) = opened {
            eprintln!("vde-secrets: {refusal}");
        }

        safe.shuts_for_now(false);
    });
}
