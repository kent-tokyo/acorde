#![no_main]

use acorde_io::parse_bww_with_report;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    let _ = parse_bww_with_report(input);
});
