#![no_main]

use std::{env, path::PathBuf, process, sync::LazyLock};

use libfuzzer_sys::fuzz_target;
use vde_keeping::anything_is_read_without_harm;

static SCRATCH: LazyLock<PathBuf> =
    LazyLock::new(|| env::temp_dir().join(format!("vde-keeping-fuzz-{}", process::id())));

fuzz_target!(|bytes: &[u8]| {
    anything_is_read_without_harm(bytes, &SCRATCH);
});
