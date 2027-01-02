pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the compositor has no place yet for `{title}`, which is no window")]
    NoPlaceYet { title: String },
    #[error("there is no screen to be shown on")]
    NoScreen,
    #[error("the screen `{title}` was shown on is gone")]
    ScreenGone { title: String },
    #[error("the GPU draws none of the layouts the compositor takes")]
    NoCommonLayout,
    #[error("the compositor takes no pictures drawn by a GPU")]
    NoPictures,
    #[error("the GPU gave nothing back of what it drew")]
    NothingWasDrawn,
    #[error(transparent)]
    Config(#[from] vde_config::Error),
    #[error(transparent)]
    Render(#[from] vde_render::Error),
    #[error(transparent)]
    Wayland(#[from] vde_wayland::Error),
}

impl Error {
    pub const fn is_of_a_lost_device(&self) -> bool {
        matches!(self, Self::Render(error) if error.is_of_a_lost_device())
    }

    pub fn may_pass(&self) -> bool {
        matches!(self, Self::Render(error) if error.may_pass())
    }

    pub fn is_of_a_lost_connection(&self) -> bool {
        matches!(self, Self::Wayland(error) if error.is_of_a_lost_connection())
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
