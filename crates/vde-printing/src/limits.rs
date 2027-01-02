use std::time::Duration;

pub(crate) const HEAD_LINE: usize = 8 * 1024;
pub(crate) const HEAD_LINES: usize = 100;
pub(crate) const CHUNK_LINE: usize = 1024;
pub(crate) const BODY: usize = 16 * 1024 * 1024;
pub(crate) const DEPTH: usize = 16;
pub(crate) const VALUES: usize = 200_000;
pub(crate) const TEXT: usize = 1024;
pub(crate) const PRINTER_NAME: usize = 127;
pub(crate) const SUPPLIES: usize = 64;
pub(crate) const COLOURS_OF_ONE: usize = 8;
pub(crate) const FOUND: usize = 256;
pub(crate) const SERVICES: usize = 1024;
pub(crate) const TOLD_BY_ONE: usize = 64;
pub(crate) const OWN_OPTIONS: u64 = 1024 * 1024;
pub(crate) const SMALL_FILE: u64 = 4 * 1024 * 1024;

pub(crate) const ANSWER: Duration = Duration::from_secs(30);
pub(crate) const PRINTER_ASKED: Duration = Duration::from_secs(120);
pub(crate) const LOOKING: Duration = Duration::from_secs(15);
pub(crate) const LOOKING_AT_CABLES: Duration = Duration::from_secs(5);
pub(crate) const DOOR_IS_CROWDED: Duration = Duration::from_millis(20);
pub(crate) const PAUSE_AT_REST: Duration = Duration::from_secs(5);
pub(crate) const LEASE: Duration = Duration::from_secs(3600);
