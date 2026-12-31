use std::{fs::File, io, ops::DerefMut, sync::Arc};

pub trait Copies: Send {
    fn copy_out(&self, from: usize, into: &mut [u8]) -> bool;
}

pub trait Maps: Sync {
    fn lent(&self, file: &File, length: usize) -> io::Result<Arc<dyn AsRef<[u8]> + Send + Sync>>;

    fn filled(&self, file: File, length: usize) -> io::Result<Box<dyn DerefMut<Target = [u8]>>>;

    fn watched(&self, _file: &File, _length: usize) -> io::Result<Box<dyn Copies>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
