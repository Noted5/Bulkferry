//! The header in front of every block.
#![no_main]

use bf_lan::internals::Header;

libfuzzer_sys::fuzz_target!(|data: [u8; 48]| {
    if let Some(header) = Header::read(&data) {
        assert!(header.length as usize <= bf_lan::BLOCK);
        let mut again = [0; 48];
        header.write(&mut again);
        assert_eq!(again, data);
    }
});
