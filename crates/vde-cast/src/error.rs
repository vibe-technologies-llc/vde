use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("it takes a screen or a window, and its name, or a region of a screen")]
    NotAsked,
    #[error("what is to be shown is not there")]
    NotThere,
    #[error("could not wait for what comes next")]
    Waiting {
        #[source]
        source: io::Error,
    },
    #[error("no memory for pictures")]
    NoMemory {
        #[source]
        source: io::Error,
    },
    #[error("nobody is told where the pictures are")]
    NotTold {
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Wayland(#[from] vde_wayland::Error),
    #[error(transparent)]
    Stream(#[from] vde_stream::Error),
    #[error(transparent)]
    Render(#[from] vde_render::Error),
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
