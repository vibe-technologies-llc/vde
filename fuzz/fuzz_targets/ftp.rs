#![no_main]

use libfuzzer_sys::fuzz_target;
use vde_fetching::fuzz_reply_parser;

fuzz_target!(|data: &[u8]| {
    fuzz_reply_parser(data);
});
