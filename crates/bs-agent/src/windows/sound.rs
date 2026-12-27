//! Plays the five sounds. `assets/sounds.py` makes them.

use bs_core::settings::Happening;
use std::sync::Mutex;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

/// Bytes before the first sample in a simple WAV file.
const HEADER: usize = 44;

/// Windows plays straight from this memory, so it stays until the next sound.
static PLAYING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn data(what: Happening) -> &'static [u8] {
    match what {
        // Downloads are quiet, see `Agent::sound`.
        Happening::Incoming | Happening::Downloaded => include_bytes!("../../../../assets/sounds/incoming.wav"),
        Happening::Received => include_bytes!("../../../../assets/sounds/received.wav"),
        Happening::Sent => include_bytes!("../../../../assets/sounds/sent.wav"),
        Happening::LinkReady => include_bytes!("../../../../assets/sounds/link-ready.wav"),
        Happening::Failed => include_bytes!("../../../../assets/sounds/failed.wav"),
    }
}

fn scaled(sound: &[u8], volume: u8) -> Vec<u8> {
    let (header, samples) = sound.split_at(HEADER);
    // Ears hear loudness in steps, so half the volume needs a quarter of the strength.
    let factor = i32::from(volume.min(100)) * i32::from(volume.min(100));
    let quieter = samples.as_chunks::<2>().0.iter().flat_map(|sample| {
        let sample = i32::from(i16::from_le_bytes(*sample)) * factor / 10_000;
        (sample as i16).to_le_bytes()
    });
    header.iter().copied().chain(quieter).collect()
}

pub fn play(what: Happening, volume: u8) {
    let mut playing = PLAYING.lock().unwrap();
    // SAFETY: the old sound is stopped before its memory goes, and the new memory lives in a static.
    unsafe {
        _ = PlaySoundW(PCWSTR::null(), None, Default::default());
        *playing = scaled(data(what), volume);
        let start = PCWSTR(playing.as_ptr().cast());
        _ = PlaySoundW(start, None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_changes_the_samples_but_not_the_header() {
        for what in [
            Happening::Incoming,
            Happening::Received,
            Happening::Sent,
            Happening::LinkReady,
            Happening::Failed,
        ] {
            let sound = data(what);
            assert_eq!((&sound[..4], &sound[36..40]), (&b"RIFF"[..], &b"data"[..]));
            assert_eq!(scaled(sound, 100), sound);
            let loudest = |bytes: &[u8]| {
                let samples = bytes[HEADER..].as_chunks::<2>().0;
                samples
                    .iter()
                    .map(|sample| i16::from_le_bytes(*sample).unsigned_abs())
                    .max()
                    .unwrap()
            };
            let (full, half) = (loudest(sound), loudest(&scaled(sound, 50)));
            assert!(half.abs_diff(full / 4) <= 1, "{full} {half}");
            assert_eq!(loudest(&scaled(sound, 0)), 0);
        }
    }
}
