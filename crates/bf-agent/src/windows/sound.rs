//! Plays the sounds.

use crate::sounds::{self, HEADER};
use bf_core::settings::Happening;
use std::sync::Mutex;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

/// Windows plays straight from this memory, so it stays until the next sound.
static PLAYING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

pub fn play(what: Happening, volume: u8) {
    let header = sounds::data(what)[..HEADER].iter().copied();
    let mut playing = PLAYING.lock().unwrap();
    // SAFETY: the old sound is stopped before its memory goes, and the new memory lives in a static.
    unsafe {
        _ = PlaySoundW(PCWSTR::null(), None, Default::default());
        *playing = header
            .chain(sounds::samples(what, volume).flat_map(i16::to_le_bytes))
            .collect();
        let start = PCWSTR(playing.as_ptr().cast());
        _ = PlaySoundW(start, None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}
