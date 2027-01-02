mod caring;
mod enrolling;
mod mail;
mod plugged;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
#[cfg(test)]
mod tests;
mod watching;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use vde_fido::{Key, Wait};

pub use crate::security_keys::{
    caring::{AboutAKey, CareFault, CareOrder, Caring, KeptOnAKey, KeyCare},
    enrolling::{Enrolling, KeyFault, KeysEnrolment},
    plugged::Keyholes,
    watching::{KeyStands, KeyWink, KeysWatching, ToBeSigned},
};
use crate::security_keys::{mail::Mail, plugged::Port};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proves {
    Touch,
    Finger,
}

fn waiting<T>(for_at_most: Duration, done: impl FnOnce(&mut Wait<'_>) -> T) -> T {
    let mut nothing_calls_off = || false;

    done(&mut Wait {
        until: Instant::now() + for_at_most,
        woken_by: None,
        is_called_off: &mut nothing_calls_off,
    })
}

fn called_off_by<O, T>(
    mail: &Arc<Mail<O>>,
    for_at_most: Duration,
    is_to_stop: impl Fn(&O) -> bool,
    done: impl FnOnce(&mut Wait<'_>) -> T,
) -> T {
    let mut is_called_off = || {
        mail.is_silenced();
        mail.holds(&is_to_stop)
    };

    done(&mut Wait {
        until: Instant::now() + for_at_most,
        woken_by: Some(mail.bell()),
        is_called_off: &mut is_called_off,
    })
}

fn opened(keyholes: &Keyholes, port: &Port) -> vde_fido::Result<Key> {
    const TO_ANSWER: Duration = Duration::from_secs(2);

    let device = keyholes
        .opened(port)
        .map_err(|source| vde_fido::Error::NotHeard { source })?;

    waiting(TO_ANSWER, |wait| Key::opened(device, wait))
}
