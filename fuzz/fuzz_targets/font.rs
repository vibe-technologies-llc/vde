#![no_main]

use std::path::Path;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let _ = vde_faces::read_font_bytes(bytes, Path::new("fuzz.ttf"), "en");
});
