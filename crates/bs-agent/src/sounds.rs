//! The five sounds, for every system. `assets/sounds.py` makes them.

use bs_core::settings::Happening;

/// Bytes before the first sample in a simple WAV file.
#[cfg(any(windows, target_os = "linux", test))]
pub const HEADER: usize = 44;
#[cfg(target_os = "linux")]
pub const CHANNELS: u16 = 2;
#[cfg(target_os = "linux")]
pub const RATE: u32 = 48_000;

pub fn data(what: Happening) -> &'static [u8] {
    match what {
        // Downloads are quiet, see `Agent::sound`.
        Happening::Incoming | Happening::Downloaded => include_bytes!("../../../assets/sounds/incoming.wav"),
        Happening::Received => include_bytes!("../../../assets/sounds/received.wav"),
        Happening::Sent => include_bytes!("../../../assets/sounds/sent.wav"),
        Happening::LinkReady => include_bytes!("../../../assets/sounds/link-ready.wav"),
        Happening::Failed => include_bytes!("../../../assets/sounds/failed.wav"),
    }
}

#[cfg(any(windows, target_os = "linux", test))]
pub fn samples(what: Happening, volume: u8) -> impl Iterator<Item = i16> {
    // Ears hear loudness in steps, so half the volume needs a quarter of the strength.
    let factor = i32::from(volume.min(100)) * i32::from(volume.min(100));
    let samples = data(what)[HEADER..].as_chunks::<2>().0;
    samples
        .iter()
        .map(move |sample| (i32::from(i16::from_le_bytes(*sample)) * factor / 10_000) as i16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_changes_the_samples() {
        for what in [
            Happening::Incoming,
            Happening::Received,
            Happening::Sent,
            Happening::LinkReady,
            Happening::Failed,
        ] {
            let sound = data(what);
            assert_eq!((&sound[..4], &sound[36..40]), (&b"RIFF"[..], &b"data"[..]));
            // Two channels, 48,000 times a second
            assert_eq!(
                (&sound[22..24], &sound[24..28]),
                (&[2, 0][..], &48_000_u32.to_le_bytes()[..])
            );
            let original = sound[HEADER..].as_chunks::<2>().0;
            assert!(samples(what, 100).eq(original.iter().map(|sample| i16::from_le_bytes(*sample))));
            let loudest = |volume| samples(what, volume).map(i16::unsigned_abs).max().unwrap();
            let (full, half) = (loudest(100), loudest(50));
            assert!(half.abs_diff(full / 4) <= 1, "{full} {half}");
            assert_eq!(loudest(0), 0);
        }
    }
}
