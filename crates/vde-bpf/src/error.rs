use std::{io, path::PathBuf};

use aya::{
    EbpfError,
    maps::MapError,
    pin::PinError,
    programs::{ProgramError, links::LinkError},
    sys::SyscallError,
};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the eBPF object could not be put together")]
    NotPutTogether(#[from] object::write::Error),
    #[error("the kernel did not take the eBPF object")]
    NotTaken(#[from] EbpfError),
    #[error("the kernel did not run the eBPF program")]
    NotRun(#[from] ProgramError),
    #[error("the eBPF link could not be kept")]
    NotLinked(#[from] LinkError),
    #[error("the eBPF map could not be updated")]
    NotMapped(#[from] MapError),
    #[error("the eBPF object could not be pinned")]
    NotPinned(#[from] PinError),
    #[error("the kernel refused a BPF call")]
    Syscall(#[from] SyscallError),
    #[error("{name} is missing in the eBPF object")]
    Missing { name: &'static str },
    #[error("the path {} could not be used", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
