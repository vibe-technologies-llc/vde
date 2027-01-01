use std::time::Duration;

pub(crate) const HEAD_LINE: usize = 8 * 1024;
pub(crate) const HEAD_LINES: usize = 100;
pub(crate) const CHUNK_LINE: usize = 1024;
pub(crate) const BODY: usize = 32 * 1024 * 1024;
pub(crate) const REFUSAL: usize = 64 * 1024;
pub(crate) const DEPTH: usize = 64;
pub(crate) const ENTRIES: usize = 20_000;
pub(crate) const STREAMED_LINE: usize = 1024 * 1024;
pub(crate) const LOG_LINE: usize = 16 * 1024;
pub(crate) const LOG_TAIL: u32 = 10_000;
pub(crate) const TEXT: usize = 4096;
pub(crate) const REMEMBERED_EVENTS: usize = 1024;
pub(crate) const NAMED_IN_A_REFUSAL: usize = 16;

pub(crate) const ANSWER: Duration = Duration::from_secs(30);
pub(crate) const LONG_WORK: Duration = Duration::from_secs(600);
pub(crate) const FIRST_PAUSE: Duration = Duration::from_millis(200);
pub(crate) const LONGEST_PAUSE: Duration = Duration::from_secs(5);
