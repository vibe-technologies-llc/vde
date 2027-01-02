pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no Vulkan device can draw the desktop, of {found} found")]
    NoAdapter { found: usize },
    #[error("the colours of the display cannot be converted to")]
    NoCorrection,
    #[error(transparent)]
    Vulkan(#[from] vde_vk::Error),
    #[error(transparent)]
    Coding(#[from] vde_coding::Error),
}

impl Error {
    pub const fn is_of_a_lost_device(&self) -> bool {
        matches!(self, Self::Vulkan(error) if error.is_of_a_lost_device())
    }

    pub fn is_for_want_of_memory(&self) -> bool {
        matches!(self, Self::Vulkan(error) if error.is_for_want_of_memory())
    }

    pub fn may_pass(&self) -> bool {
        matches!(self, Self::Vulkan(error) if error.may_pass())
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
