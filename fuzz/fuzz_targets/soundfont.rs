#![no_main]

use acorde_soundfont::load_materialized;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let _ = load_materialized(input, "fuzz");
});
