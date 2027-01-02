#![no_main]

use libfuzzer_sys::fuzz_target;
use vde_tether::strangers;

fuzz_target!(|data: &[u8]| strangers::say(data));
