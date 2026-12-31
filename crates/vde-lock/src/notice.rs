use std::sync::mpsc::Receiver;

use vde_status::Tidings;
use vde_words::common;

use crate::{error::Error, words};

pub fn of(why: &Error) -> Tidings {
    let body = match why {
        Error::HasExpired { .. } => words::cannot_lock_run_out(),
        Error::Password(vde_password::Error::Nobody { .. }) => words::cannot_lock_unknown_account(),
        Error::Password(vde_password::Error::NoChecker) => words::cannot_lock_no_checker(),
        Error::NoPasswordToCheck { .. } => words::cannot_lock_kept_elsewhere(),
        _ => words::cannot_lock_not_checked(),
    };

    Tidings {
        program: common::lock().to_owned(),
        icon: "system-lock-screen".to_owned(),
        title: words::cannot_lock().to_owned(),
        body: body.to_owned(),
        is_urgent: true,
        ..Tidings::default()
    }
}

pub fn is_left(notice: &Tidings, wanted: &Receiver<()>) {
    const ENTRY: &str = "vde-lock";

    let mut shown = 0;

    for () in wanted {
        match notice.left(ENTRY, shown) {
            Ok(number) => shown = number,
            Err(error) => eprintln!("vde-lock: nobody was told: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::of;
    use crate::error::Error;

    #[test]
    fn each_reason_why_a_session_cannot_be_locked_is_said_as_what_it_is_and_stays_in_sight() {
        let reasons = [
            Error::HasExpired {
                name: "someone".to_owned(),
            },
            Error::Password(vde_password::Error::Nobody { person: 4242 }),
            Error::Password(vde_password::Error::NoChecker),
            Error::NoPasswordToCheck {
                name: "someone".to_owned(),
            },
            Error::NotKnown {
                name: "someone".to_owned(),
                said: 10,
            },
        ];
        let told: Vec<_> = reasons.iter().map(of).collect();

        for (place, notice) in told.iter().enumerate() {
            assert!(notice.is_urgent);
            assert!(!notice.title.is_empty());
            assert!(notice.body.contains("Log out"), "{}", notice.body);
            assert!(told[..place].iter().all(|other| other.body != notice.body));
        }
    }
}
