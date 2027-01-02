pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Toolkit(#[from] vde_toolkit::Error),

    #[error("the bus did not do it")]
    Bus(#[from] zbus::Error),

    #[error("the desktop could not be asked to log out")]
    Desktop(#[from] vde_toolkit::wayland::Error),

    #[error("{what} does not stop")]
    DoesNotStop { what: String },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
