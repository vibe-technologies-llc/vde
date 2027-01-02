use std::io;

use crate::outside;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("standard input is no listening socket; vde-session starts the compositor with one")]
    NoSocket,
    #[error("this seat has no graphics card that could show anything")]
    NoCard,
    #[error("a screen without a refresh cannot be shown anything on")]
    NoRefresh,
    #[error("the Wayland display could not be made")]
    NoDisplay {
        #[source]
        source: wayland_server::backend::InitError,
    },
    #[error("the keymap could not be laid out for programs")]
    Keymap {
        #[source]
        source: io::Error,
    },
    #[error("the formats of pictures could not be laid out for programs")]
    Formats {
        #[source]
        source: io::Error,
    },
    #[error("the programs could not be heard")]
    Clients {
        #[source]
        source: io::Error,
    },
    #[error("could not wait for what happens next")]
    Waiting {
        #[source]
        source: io::Error,
    },
    #[error("this machine cannot run VDE: {failed} of the checks failed")]
    CannotRunHere { failed: usize },
    #[error(
        "the graphics card cannot read a picture of {format:#010x} laid out as {modifier:#018x}"
    )]
    LayoutNotRead { format: u32, modifier: u64 },
    #[error(
        "the graphics card cannot draw into a picture of {format:#010x} laid out as \
         {modifier:#018x}"
    )]
    LayoutNotDrawnOn { format: u32, modifier: u64 },
    #[error("a copy that goes through the processor lends no memory")]
    CopyLendsNothing,
    #[error(transparent)]
    Seat(#[from] outside::seat::Error),
    #[error(transparent)]
    Kms(#[from] outside::kms::Error),
    #[error(transparent)]
    Input(#[from] vde_input::Error),
    #[error(transparent)]
    Render(#[from] vde_render::Error),
}

impl Error {
    pub const fn is_of_a_lost_device(&self) -> bool {
        matches!(self, Self::Render(error) if error.is_of_a_lost_device())
    }

    pub fn is_for_want_of_memory(&self) -> bool {
        match self {
            Self::Kms(error) => error.is_for_want_of_memory(),
            Self::Render(error) => error.is_for_want_of_memory(),
            _ => false,
        }
    }

    pub fn may_be_of_the_mode(&self) -> bool {
        match self {
            Self::NoRefresh => true,

            Self::Kms(error) => {
                !error.is_for_want_of_the_screen() && !error.is_for_want_of_memory()
            }

            Self::Render(error) => !error.is_of_a_lost_device() && !error.is_for_want_of_memory(),

            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
