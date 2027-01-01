use vde_password::Pam;

#[derive(Debug, thiserror::Error)]
pub enum Unchanged {
    #[error("it was not said whether a finger is to answer polkit, on or off")]
    NotSaid,
    #[error(transparent)]
    Password(#[from] vde_password::Error),
}

pub fn for_polkit(said: Option<&str>) -> Result<(), Unchanged> {
    Pam::of_the_system().lets_a_finger_answer_polkit(is_wanted(said)?)?;
    Ok(())
}

fn is_wanted(said: Option<&str>) -> Result<bool, Unchanged> {
    match said {
        Some("on") => Ok(true),
        Some("off") => Ok(false),
        _ => Err(Unchanged::NotSaid),
    }
}

#[cfg(test)]
mod tests {
    use super::{Unchanged, is_wanted};

    #[test]
    fn only_on_and_off_change_how_polkit_is_answered() {
        assert!(is_wanted(Some("on")).unwrap());
        assert!(!is_wanted(Some("off")).unwrap());

        for said in [None, Some(""), Some("yes"), Some("../etc/passwd")] {
            assert!(matches!(is_wanted(said), Err(Unchanged::NotSaid)));
        }
    }
}
