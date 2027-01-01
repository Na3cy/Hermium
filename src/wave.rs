//! How loud a clip is from its start to its end, for the timeline of the Trim window.

use crate::trim::TrimError;
use crate::{ffmpeg, job};
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::Stdio;

/// How many bars you see on the timeline at once.
const BARS: usize = 170;
/// Samples per second. For a few bars that is more than enough, and quick to make.
const RATE: f64 = 4000.0;

/// How loud each part of the clip is, from 0 to 1. The first list has the bars for the whole clip,
/// and each one after it has twice as many, for every step you can zoom in. Empty if the clip has
/// no sound.
pub fn wave(clip: &Path, length: f64, steps: usize) -> Result<Vec<Vec<f32>>, TrimError> {
    let mut ffmpeg = ffmpeg::command()
        .args(["-nostdin", "-v", "fatal", "-i"])
        .arg(clip)
        // The first track has all sounds together. The ? is for clips without sound.
        .args(["-map", "0:a:0?", "-ac", "1", "-ar", &RATE.to_string()])
        .args(["-f", "s16le", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(TrimError::Start)?;
    let _ = job::stop_with_hermium(&mut ffmpeg); // if it fails, FFmpeg is stopped, so no wave
    let sound = ffmpeg.stdout.take();
    let bars = sound.map(|sound| bars(BufReader::new(sound), length, steps));
    let _ = ffmpeg.wait(); // without sound it stops with an error, which is fine
    Ok(bars.unwrap_or_default())
}

/// Reads the sound bit by bit, because all of a long recording wouldn't fit in memory.
fn bars(mut sound: impl Read, length: f64, steps: usize) -> Vec<Vec<f32>> {
    let most = BARS << steps;
    // For each bar: the samples squared and added up, and how many there are.
    let mut bars = vec![(0.0_f64, 0_u32); most];
    #[expect(clippy::cast_precision_loss, reason = "never that many")]
    let per_bar = (length * RATE / most as f64).max(1.0);
    let (mut sample, mut at) = ([0; 2], 0.0);
    while sound.read_exact(&mut sample).is_ok() {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "never negative, and `min` is next"
        )]
        let bar = ((at / per_bar) as usize).min(most - 1);
        bars[bar].0 += (f64::from(i16::from_le_bytes(sample)) / 32768.0).powi(2);
        bars[bar].1 += 1;
        at += 1.0;
    }
    if at == 0.0 {
        return Vec::new();
    }
    let mut wave = vec![heights(&bars)];
    for _ in 0..steps {
        // Two bars together are one bar when you zoom out.
        let (pairs, _) = bars.as_chunks::<2>();
        bars = pairs
            .iter()
            .map(|two| (two[0].0 + two[1].0, two[0].1 + two[1].1))
            .collect();
        wave.push(heights(&bars));
    }
    wave.reverse();
    wave
}

/// How high the bars are, from 0 to 1.
fn heights(bars: &[(f64, u32)]) -> Vec<f32> {
    let loud = bars.iter();
    let loud = loud.map(|(sum, count)| (sum / f64::from((*count).max(1))).sqrt());
    let loud: Vec<f64> = loud.collect();
    // The loudest part is as high as the timeline. But a clip where you hear nothing stays flat.
    let loudest = loud.iter().copied().fold(0.01, f64::max);
    #[expect(clippy::cast_possible_truncation, reason = "from 0 to 1")]
    loud.iter().map(|loud| (loud / loudest) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loud_parts_get_high_bars() {
        // 10 seconds: the first half is quiet, the second half loud.
        let sound: Vec<u8> = (0..40_000)
            .flat_map(|at| if at < 20_000 { 1000_i16 } else { -8000 }.to_le_bytes())
            .collect();
        let wave = bars(&sound[..], 10.0, 2);
        assert_eq!(wave.len(), 3); // the whole clip, and zoomed in twice
        for (step, bars) in wave.iter().enumerate() {
            assert_eq!(bars.len(), BARS << step);
            assert!((bars[10 << step] - 0.125).abs() < 0.01);
            assert!((bars[160 << step] - 1.0).abs() < 0.01);
        }
    }

    #[test]
    fn silence_is_flat_and_no_sound_has_no_bars() {
        let wave = bars(&[0; 8000][..], 1.0, 0);
        assert!(wave[0].iter().all(|bar| *bar == 0.0));
        assert_eq!(bars(&[][..], 1.0, 0), [[0.0; 0]; 0]);
    }
}
