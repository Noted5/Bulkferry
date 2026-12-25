//! Control messages from a stranger, and the file list inside an offer.
#![no_main]

use bs_lan::internals::check_offer;
use bs_lan::message::{Message, to_ranges};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(message) = Message::decode(data) else { return };
    // What we understand, we can also write, and it stays the same.
    let bytes = message.encode();
    assert_eq!(Message::decode(&bytes[4..]).unwrap(), message);
    match message {
        Message::Hello(hello) => assert_eq!(hello.shown_name().lines().count(), 1),
        Message::Offer(offer) => {
            if let Ok(paths) = check_offer(&offer) {
                assert_eq!(paths.len(), offer.files.len());
                offer.files.iter().try_fold(0u64, |sum, file| sum.checked_add(file.expected())).unwrap();
            }
        }
        Message::Accept(accept) => _ = to_ranges(accept.files.iter().map(|range| range.0)),
        _ => {}
    }
});
