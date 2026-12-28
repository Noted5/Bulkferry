//! Plays the sounds. The sound device is only open for as long as one of them takes.

use crate::sounds;
use bf_core::settings::Happening;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, Player};
use std::num::NonZero;
use std::sync::atomic::{AtomicU32, Ordering};

pub fn play(what: Happening, volume: u8) {
    static LATEST: AtomicU32 = AtomicU32::new(0);
    let own = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
    let samples = sounds::samples(what, volume).map(|sample| f32::from(sample) / 32768.0);
    let samples: Vec<f32> = samples.collect();
    std::thread::spawn(move || {
        // A computer without a sound device is fine.
        let Ok(mut device) = DeviceSinkBuilder::open_default_sink() else {
            return;
        };
        device.log_on_drop(false);
        let player = Player::connect_new(device.mixer());
        let (channels, rate) = (sounds::CHANNELS, sounds::RATE);
        if let (Some(channels), Some(rate)) = (NonZero::new(channels), NonZero::new(rate)) {
            player.append(SamplesBuffer::new(channels, rate, samples));
        }
        // A newer sound ends this one.
        while !player.empty() && LATEST.load(Ordering::Relaxed) == own {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
}
