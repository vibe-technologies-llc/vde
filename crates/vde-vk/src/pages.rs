use std::{
    ffi::c_void,
    fs::File,
    io,
    ops::{Deref, DerefMut},
    ptr::{self, NonNull},
    slice,
    sync::Arc,
    thread::{self, JoinHandle},
};

use rustix::{
    fs::{SealFlags, SeekFrom, fcntl_get_seals, fstatfs, seek},
    mm::{Advice, MapFlags, ProtFlags, madvise, mmap, munmap},
};
use vde_core::{Copies, Maps};

const WORTH_HUGE_PAGES: usize = 2 << 20;

pub struct Pages;

struct Mapping {
    at: NonNull<u8>,
    length: usize,
}

struct Lent(Mapping);

struct Watched(Mapping);

struct Filled {
    mapping: Mapping,
    ahead: Option<JoinHandle<()>>,
}

unsafe impl Send for Lent {}

unsafe impl Sync for Lent {}

unsafe impl Send for Watched {}

impl Mapping {
    fn of(
        file: &File,
        length: usize,
        sealed: SealFlags,
        protection: ProtFlags,
        flags: MapFlags,
    ) -> io::Result<Self> {
        if !sealed.is_empty() && !fcntl_get_seals(file)?.contains(sealed) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }

        if length == 0 || seek(file, SeekFrom::End(0))? < length as u64 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        let at = unsafe { mmap(ptr::null_mut(), length, protection, flags, file, 0) }?;
        let mapping = NonNull::new(at.cast())
            .map(|at| Self { at, length })
            .ok_or(io::ErrorKind::AddrNotAvailable)?;

        if length >= WORTH_HUGE_PAGES {
            let _ = unsafe { madvise(mapping.start(), length, Advice::LinuxHugepage) };
        }

        Ok(mapping)
    }

    fn start(&self) -> *mut c_void {
        self.at.as_ptr().cast()
    }
}

impl Filled {
    fn made_ready_ahead(mapping: Mapping) -> Self {
        let (at, length) = (mapping.start().expose_provenance(), mapping.length);
        let ahead = (length >= WORTH_HUGE_PAGES)
            .then(|| {
                thread::Builder::new().spawn(move || {
                    let at = ptr::with_exposed_provenance_mut(at);
                    let _ = unsafe { madvise(at, length, Advice::LinuxPopulateWrite) };
                })
            })
            .and_then(Result::ok);

        Self { mapping, ahead }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        let _ = unsafe { munmap(self.start(), self.length) };
    }
}

impl Drop for Filled {
    fn drop(&mut self) {
        if let Some(ahead) = self.ahead.take() {
            let _ = ahead.join();
        }
    }
}

impl AsRef<[u8]> for Lent {
    fn as_ref(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.0.at.as_ptr(), self.0.length) }
    }
}

impl Copies for Watched {
    fn copy_out(&self, from: usize, into: &mut [u8]) -> bool {
        let is_within = from
            .checked_add(into.len())
            .is_some_and(|end| end <= self.0.length);

        if is_within {
            unsafe {
                ptr::copy_nonoverlapping(
                    self.0.at.as_ptr().add(from),
                    into.as_mut_ptr(),
                    into.len(),
                );
            }
        }

        is_within
    }
}

impl Deref for Filled {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.mapping.at.as_ptr(), self.mapping.length) }
    }
}

impl DerefMut for Filled {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.mapping.at.as_ptr(), self.mapping.length) }
    }
}

impl Maps for Pages {
    fn lent(&self, file: &File, length: usize) -> io::Result<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        let mapping = Mapping::of(
            file,
            length,
            SealFlags::WRITE | SealFlags::SHRINK,
            ProtFlags::READ,
            MapFlags::PRIVATE,
        )?;

        Ok(Arc::new(Lent(mapping)))
    }

    fn filled(&self, file: File, length: usize) -> io::Result<Box<dyn DerefMut<Target = [u8]>>> {
        let mapping = Mapping::of(
            &file,
            length,
            SealFlags::SHRINK,
            ProtFlags::READ | ProtFlags::WRITE,
            MapFlags::SHARED,
        )?;

        Ok(Box::new(Filled::made_ready_ahead(mapping)))
    }

    fn watched(&self, file: &File, length: usize) -> io::Result<Box<dyn Copies>> {
        let sealed = if is_a_dma_buf(file) {
            SealFlags::empty()
        } else {
            SealFlags::SHRINK
        };
        let mapping = Mapping::of(file, length, sealed, ProtFlags::READ, MapFlags::SHARED)?;

        Ok(Box::new(Watched(mapping)))
    }
}

fn is_a_dma_buf(file: &File) -> bool {
    const DMA_BUF_MAGIC: u64 = 0x444d_4142;

    fstatfs(file).is_ok_and(|about| about.f_type.cast_unsigned() == DMA_BUF_MAGIC)
}

#[cfg(test)]
mod tests {
    use std::{env, fs::File, os::unix::fs::FileExt};

    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, ftruncate, memfd_create};
    use vde_core::Maps;

    use super::Pages;

    fn room(length: u64) -> File {
        let held = memfd_create("a room", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).unwrap();
        let file = File::from(held);

        ftruncate(&file, length).unwrap();
        file
    }

    fn again(file: &File) -> File {
        file.try_clone().unwrap()
    }

    #[test]
    fn what_another_writes_is_copied_out_as_it_is_now_and_never_past_its_end() {
        let file = room(8192);

        fcntl_add_seals(&file, SealFlags::SHRINK).unwrap();

        let watched = Pages.watched(&file, 8192).unwrap();
        let mut taken = [0; 4];

        assert!(Pages.watched(&file, 8193).is_err());

        file.write_all_at(b"seen", 100).unwrap();

        assert!(watched.copy_out(100, &mut taken));
        assert_eq!(&taken, b"seen");
        assert!(!watched.copy_out(8190, &mut taken));
        assert!(!watched.copy_out(usize::MAX, &mut taken));
    }

    #[test]
    fn what_another_could_make_smaller_is_never_watched() {
        let file = room(8192);
        let on_a_disk = File::open(env::current_exe().unwrap()).unwrap();

        assert!(Pages.watched(&file, 8192).is_err());
        assert!(Pages.watched(&on_a_disk, 4096).is_err());

        fcntl_add_seals(&file, SealFlags::SHRINK).unwrap();

        assert!(Pages.watched(&file, 8192).is_ok());
    }

    #[test]
    fn what_is_filled_is_lent_once_nobody_can_change_or_shrink_it() {
        let file = room(8192);

        assert!(Pages.filled(again(&file), 4096).is_err());

        fcntl_add_seals(&file, SealFlags::SHRINK | SealFlags::GROW).unwrap();

        assert!(Pages.filled(again(&file), 8193).is_err());

        let mut filled = Pages.filled(again(&file), 4096).unwrap();

        filled[4095] = 7;

        assert!(Pages.lent(&file, 4096).is_err());
        assert!(fcntl_add_seals(&file, SealFlags::WRITE).is_err());

        drop(filled);
        fcntl_add_seals(&file, SealFlags::WRITE | SealFlags::SEAL).unwrap();

        let lent = Pages.lent(&file, 4096).unwrap();

        assert_eq!((*lent).as_ref()[4095], 7);
        assert!(ftruncate(&file, 0).is_err());
        assert!(Pages.filled(again(&file), 4096).is_err());
    }
}
