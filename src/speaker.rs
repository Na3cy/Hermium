//! Playing sound on your headset or speaker, for the player of the Trim window.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::sound::{CHANNELS, RATE};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::Error;

/// Bytes per sample: two ears, 16 bits each.
const SAMPLE_BYTES: u16 = CHANNELS * 2;
/// How much sound Windows keeps ready, in units of 100 nanoseconds. This is 0.2 seconds, so a
/// short moment without new sound can't be heard.
const READY: i64 = 2_000_000;
/// How often to give Windows more.
const REFILL: Duration = Duration::from_millis(20);

/// When the sound starts and stops.
#[derive(Debug, Default)]
pub struct Switch {
    /// Set this to begin. Until then, the sound waits.
    pub go: AtomicBool,
    /// Set this to stop right away.
    pub stop: AtomicBool,
}

/// Plays `sound` until it is over or stopped: 48000 samples per second, 16 bits, left and right.
pub fn play(sound: impl Read, switch: &Switch) -> Result<(), Error> {
    // SAFETY: prepares this thread for talking to Windows' sound system. It is undone below,
    // after everything that uses it is gone.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let played = Speaker::open().and_then(|speaker| speaker.play(sound, switch));
    // SAFETY: undoes the successful call above, on the same thread.
    unsafe { CoUninitialize() };
    played
}

/// The headset or speaker that Windows uses now.
struct Speaker {
    client: IAudioClient,
    output: IAudioRenderClient,
    /// How many samples Windows keeps ready.
    size: u32,
}

impl Speaker {
    fn open() -> Result<Speaker, Error> {
        let format = WAVEFORMATEX {
            wFormatTag: u16::try_from(WAVE_FORMAT_PCM).unwrap_or(1),
            nChannels: CHANNELS,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * u32::from(SAMPLE_BYTES),
            nBlockAlign: SAMPLE_BYTES,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // Let Windows convert it from `format`.
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: this thread was prepared in `play`, and `format` lives until the calls return.
        unsafe {
            let list: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = list.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let shared = AUDCLNT_SHAREMODE_SHARED;
            client.Initialize(shared, flags, READY, 0, &raw const format, None)?;
            Ok(Speaker {
                output: client.GetService()?,
                size: client.GetBufferSize()?,
                client,
            })
        }
    }

    fn play(&self, mut sound: impl Read, switch: &Switch) -> Result<(), Error> {
        let stopped = || switch.stop.load(Ordering::Relaxed);
        let mut more = self.fill(&mut sound)?; // so it can begin at once
        while !switch.go.load(Ordering::Relaxed) {
            if stopped() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        // SAFETY: `client` is valid and has not started yet.
        unsafe { self.client.Start() }?;
        while !stopped() && (more || self.waiting()? > 0) {
            std::thread::sleep(REFILL);
            if more {
                more = self.fill(&mut sound)?;
            }
        }
        Ok(())
    }

    /// How many samples Windows still has to play.
    fn waiting(&self) -> Result<u32, Error> {
        // SAFETY: only asks for a number.
        unsafe { self.client.GetCurrentPadding() }
    }

    /// Gives Windows as much sound as it has room for. `false` if there is no more.
    fn fill(&self, sound: &mut impl Read) -> Result<bool, Error> {
        let room = self.size - self.waiting()?.min(self.size);
        let mut bytes = vec![0; room as usize * usize::from(SAMPLE_BYTES)];
        let read = read_all(sound, &mut bytes);
        let count = u32::try_from(read / usize::from(SAMPLE_BYTES)).unwrap_or(0);
        if count > 0 {
            // SAFETY: Windows gives us room for `count` samples, which is exactly what we copy.
            // It belongs to us until we give it back.
            unsafe {
                let place = self.output.GetBuffer(count)?;
                let length = count as usize * usize::from(SAMPLE_BYTES);
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), place, length);
                self.output.ReleaseBuffer(count, 0)?;
            }
        }
        Ok(read == bytes.len())
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        // SAFETY: `client` is valid. If it can't stop because the device is gone, it already did.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Fills `bytes`, unless the sound is over before that. Returns how many it got.
fn read_all(sound: &mut impl Read, bytes: &mut [u8]) -> usize {
    let mut got = 0;
    while got < bytes.len() {
        match sound.read(&mut bytes[got..]) {
            Ok(0) | Err(_) => break,
            Ok(more) => got += more,
        }
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_sound_is_noticed() {
        let mut sound: &[u8] = &[1, 2, 3, 4, 5, 6];
        let mut bytes = [0; 4];
        assert_eq!(read_all(&mut sound, &mut bytes), 4);
        assert_eq!(bytes, [1, 2, 3, 4]);
        assert_eq!(read_all(&mut sound, &mut bytes), 2);
        assert_eq!(read_all(&mut sound, &mut bytes), 0);
    }
}
