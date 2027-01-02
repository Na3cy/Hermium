//! The ding when a clip is saved, and the sound when that failed.
//!
//! They are the sounds of Windows, so they are the ones you chose there, or silent if you turned them
//! off. Windows always plays them equally loud. For another volume, Hermium reads the file with the
//! sound and makes every bit of it louder or quieter first.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use crate::registry::{self, Root};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Media::Audio::{
    PlaySoundW, SND_ALIAS, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, WAVE_FORMAT_PCM,
};

/// The volume in percent, the setting `ding_volume`. 100 is how Windows plays it.
static VOLUME: AtomicU32 = AtomicU32::new(100);

/// Plays this loud from now on, in percent.
pub fn use_volume(percent: u32) {
    VOLUME.store(percent, Ordering::Relaxed);
}

/// Which sound of Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Something worked.
    Saved,
    /// Something went wrong.
    Problem,
}

impl Sound {
    /// What Windows calls it.
    fn name(self) -> &'static str {
        match self {
            Sound::Saved => "Notification.Default",
            Sound::Problem => "SystemExclamation",
        }
    }
}

/// Plays `sound` in the background.
pub fn play(sound: Sound) {
    let percent = VOLUME.load(Ordering::Relaxed);
    if percent == 0 {
        return;
    }
    if percent == 100 {
        return play_as_it_is(sound);
    }
    std::thread::spawn(move || match changed(sound, percent) {
        Some(file) => {
            // SAFETY: `file` is a whole sound file, see `change`, and it lives until the call
            // returns. Without SND_ASYNC, that is when the sound is over.
            unsafe { PlaySoundW(file.as_ptr().cast(), null_mut(), SND_MEMORY | SND_NODEFAULT) };
        }
        None => play_as_it_is(sound),
    });
}

/// There is no sound if it is turned off in Windows.
fn play_as_it_is(sound: Sound) {
    let name = registry::wide(sound.name());
    let flags = SND_ALIAS | SND_ASYNC | SND_NODEFAULT;
    // SAFETY: the name ends with a zero, and Windows has found the sound when the call returns.
    unsafe { PlaySoundW(name.as_ptr(), null_mut(), flags) };
}

/// The file with `sound`, louder or quieter. `None` if Windows has no file for it, or one in a form
/// that Hermium can't change.
fn changed(sound: Sound, percent: u32) -> Option<Vec<u8>> {
    let key = format!(r"AppEvents\Schemes\Apps\.Default\{}\.Current", sound.name());
    let file = registry::read_text(Root::User, &key, "").ok()??;
    let mut file = std::fs::read(file).ok()?;
    change(&mut file, percent)?;
    Some(file)
}

/// Makes every sample in a WAV file louder or quieter. `None` if it isn't one with 16-bit samples.
fn change(file: &mut [u8], percent: u32) -> Option<()> {
    let (start, mut rest) = file.split_at_mut_checked(12)?;
    if !start.starts_with(b"RIFF") || !start.ends_with(b"WAVE") {
        return None;
    }
    // After the start come parts. Each one has a name, its size, and then what is in it.
    let mut is_known = false;
    loop {
        let (head, after) = rest.split_at_mut_checked(8)?;
        let size = u32::from_le_bytes(head[4..].try_into().ok()?);
        let size = usize::try_from(size).ok()?;
        let (part, after) = after.split_at_mut_checked(size)?;
        match &head[..4] {
            b"fmt " => {
                let number =
                    |at: usize| Some(u16::from_le_bytes([*part.get(at)?, *part.get(at + 1)?]));
                is_known = u32::from(number(0)?) == WAVE_FORMAT_PCM && number(14)? == 16;
            }
            b"data" if is_known => {
                for sample in part.as_chunks_mut::<2>().0 {
                    let louder = i64::from(i16::from_le_bytes(*sample)) * i64::from(percent) / 100;
                    let most = i64::from(i16::MAX);
                    let fits = i16::try_from(louder.clamp(-most, most)).unwrap_or(0);
                    *sample = fits.to_le_bytes();
                }
                return Some(());
            }
            _ => {}
        }
        // A part with an odd size has one byte after it that means nothing.
        rest = after.get_mut(size % 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file with these parts.
    fn file(parts: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WAVE".to_vec();
        for (name, inside) in parts {
            file.extend_from_slice(*name);
            file.extend_from_slice(&u32::try_from(inside.len()).unwrap().to_le_bytes());
            file.extend_from_slice(inside);
            file.extend(vec![0; inside.len() % 2]);
        }
        file
    }

    /// 48000 samples a second for two ears, with this many bits each.
    fn form(bits: u8) -> [u8; 16] {
        [1, 0, 2, 0, 0x80, 0xBB, 0, 0, 0, 0xEE, 2, 0, 4, 0, bits, 0]
    }

    fn samples(values: &[i16]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    #[test]
    fn a_ding_gets_louder_and_quieter() {
        let ding = |values: &[i16]| {
            file(&[
                (b"fmt ", &form(16)),
                (b"LIST", b"odd"),
                (b"data", &samples(values)),
            ])
        };
        let changed = |percent| {
            let mut file = ding(&[0, 1000, -1000, 30_000, -30_000]);
            change(&mut file, percent).map(|()| file)
        };
        assert_eq!(changed(50), Some(ding(&[0, 500, -500, 15_000, -15_000])));
        // Too loud stops at the loudest there is, and doesn't start again at the other side.
        assert_eq!(changed(200), Some(ding(&[0, 2000, -2000, 32_767, -32_767])));
    }

    #[test]
    fn other_files_stay_as_they_are() {
        let sound = samples(&[1000]);
        for mut file in [
            file(&[(b"fmt ", &form(24)), (b"data", &sound)]),
            file(&[(b"data", &sound)]),
            file(&[(b"fmt ", &[1, 0])]),
            file(&[(b"fmt ", &form(16))]),
            b"RIFF".to_vec(),
            Vec::new(),
        ] {
            let before = file.clone();
            assert_eq!(change(&mut file, 50), None);
            assert_eq!(file, before);
        }
        // The size says more than there is.
        let mut short = file(&[(b"fmt ", &form(16)), (b"data", &sound)]);
        short.pop();
        assert_eq!(change(&mut short, 50), None);
    }
}
