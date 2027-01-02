use std::io;

use vde_work::Unsaved;

use crate::words;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Window(#[from] vde_toolkit::Error),
    #[error("{}", words::no_file_chosen(source))]
    NotChosen {
        #[source]
        source: io::Error,
    },
    #[error("{}", words::place_not_kept(source))]
    PlaceNotKept {
        #[source]
        source: io::Error,
    },
    #[error("{}", words::place_not_kept(source))]
    PlaceNotWritten {
        #[source]
        source: Unsaved,
    },
    #[error("{}", words::nothing_opens_links())]
    NothingOpensLinks { scheme: String },
    #[error("{}", words::links_like_this_are_not_opened())]
    LinkOfAnOddKind { address: String },
    #[error("{}", words::link_not_opened(source))]
    LinkNotOpened {
        #[source]
        source: vde_programs::Error,
    },
}
