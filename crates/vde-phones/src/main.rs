mod clean;
mod clipboard;
mod door;
mod error;
mod files;
mod media;
mod notices;
mod phone_notices;
mod service;
mod steer;
mod store;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_media;
#[cfg(test)]
mod tests_notices;
#[cfg(test)]
mod tests_steer;
mod words;

use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    ops::{Deref, DerefMut},
    os::unix::fs::FileExt,
    process::ExitCode,
    sync::{Arc, OnceLock},
};

use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use vde_core::Maps;
use vde_phones_client::{Gate, door as door_path};

use crate::{
    clipboard::WaylandClipboard,
    door::DoorServer,
    error::{Error, Result},
    notices::{BusNotices, NoticeSink, QuietNotices},
    service::{Config, RunningService, ServiceHandle},
    store::default_state_folder,
};

struct CopiedMaps;

struct WrittenBack {
    file: File,
    bytes: Vec<u8>,
}

impl Deref for WrittenBack {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl DerefMut for WrittenBack {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

impl Drop for WrittenBack {
    fn drop(&mut self) {
        if self.file.seek(SeekFrom::Start(0)).is_ok() {
            let _ = self.file.write_all(&self.bytes);
        }
    }
}

impl Maps for CopiedMaps {
    fn lent(&self, file: &File, length: usize) -> io::Result<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        let mut bytes = vec![0; length];

        file.read_exact_at(&mut bytes, 0)?;
        Ok(Arc::new(bytes))
    }

    fn filled(&self, file: File, length: usize) -> io::Result<Box<dyn DerefMut<Target = [u8]>>> {
        Ok(Box::new(WrittenBack {
            file,
            bytes: vec![0; length],
        }))
    }
}

static MEMFD_MAPS: CopiedMaps = CopiedMaps;

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&MEMFD_MAPS) {
        return made;
    }

    vde_config::speak();
    vde_core::outcome("vde-phones", run())
}

fn run() -> Result<()> {
    let state_folder = default_state_folder().ok_or(Error::NoStateFolder)?;
    let handle_slot: Arc<OnceLock<ServiceHandle>> = Arc::default();
    let notice_slot = Arc::clone(&handle_slot);
    let clip_slot = Arc::clone(&handle_slot);

    let notices: Arc<dyn NoticeSink> = match BusNotices::connect(Arc::new(move |event| {
        if let Some(handle) = notice_slot.get() {
            handle.notice_event(event);
        }
    })) {
        Some(bus) => bus,
        None => Arc::new(QuietNotices),
    };
    let clipboard = WaylandClipboard::new(Arc::new(move |kinds, text| {
        if let Some(handle) = clip_slot.get() {
            handle.local_clipboard(kinds, text);
        }
    }));

    let config = Config::for_session(state_folder, notices, clipboard);
    let service = RunningService::start(config)?;
    let _ = handle_slot.set(service.handle());

    watch_screen_lock(service.handle());

    let _door = DoorServer::start(door_path(), Gate::SameSession, service.handle())?;
    let mut signals =
        Signals::new([SIGTERM, SIGINT]).map_err(|source| Error::Signals { source })?;

    signals.forever().next();
    service.stop();
    Ok(())
}

fn watch_screen_lock(handle: ServiceHandle) {
    if let Ok(windows) = vde_wayland::OpenWindows::watched() {
        windows.tell(move |open| handle.screen_locked(open.is_locked));
    }
}
