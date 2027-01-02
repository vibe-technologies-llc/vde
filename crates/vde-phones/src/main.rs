mod clean;
mod clipboard;
mod door;
mod error;
mod files;
mod notices;
mod service;
mod store;
#[cfg(test)]
mod tests;
mod words;

use std::{
    process::ExitCode,
    sync::{Arc, OnceLock},
};

use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use vde_phones_client::{Gate, door as door_path};

use crate::{
    clipboard::WaylandClipboard,
    door::DoorServer,
    error::{Error, Result},
    notices::{BusNotices, NoticeSink, QuietNotices},
    service::{Config, RunningService, ServiceHandle},
    store::default_state_folder,
};

fn main() -> ExitCode {
    vde_config::speak();
    vde_core::outcome("vde-phones", run())
}

fn run() -> Result<()> {
    let state_folder = default_state_folder().ok_or(Error::NoStateFolder)?;
    let handle_slot: Arc<OnceLock<ServiceHandle>> = Arc::default();
    let notice_slot = Arc::clone(&handle_slot);
    let clip_slot = Arc::clone(&handle_slot);

    let notices: Arc<dyn NoticeSink> =
        match BusNotices::connect(Arc::new(move |id, action, token| {
            if let Some(handle) = notice_slot.get() {
                handle.notice_action(id, action, token);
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

    let _door = DoorServer::start(door_path(), Gate::SameSession, service.handle())?;
    let mut signals =
        Signals::new([SIGTERM, SIGINT]).map_err(|source| Error::Signals { source })?;

    signals.forever().next();
    service.stop();
    Ok(())
}
