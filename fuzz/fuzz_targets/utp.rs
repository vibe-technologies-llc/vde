#![no_main]

use libfuzzer_sys::fuzz_target;
use vde_fetching::fuzz_packet_and_dispatcher;

fuzz_target!(|data: &[u8]| {
    fuzz_packet_and_dispatcher(data);
});
