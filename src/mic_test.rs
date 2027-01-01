//! The microphone test in the settings: you talk for a few seconds, a bar shows what Hermium hears, and
//! then you hear yourself as loud as in your clips. It is all in memory, so nothing is saved.

use crate::replay::LIMITER;
use crate::sound::{self, CHANNELS, RATE};
use crate::speaker::{self, Switch};
use crate::{ffmpeg, parts};
use eframe::egui::{Align2, Context, CornerRadius, RichText, Role, Sense, Ui, WidgetInfo};
use eframe::egui::{Button, vec2};
use std::io::{Read, Write};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// How long you can talk.
const LENGTH: Duration = Duration::from_secs(5);
/// Anything quieter than this (1% of the loudest there is) is only noise, not a voice.
const NOISE: u16 = 328;
/// The quietest sound that the bar shows, in decibels. The loudest there is has 0.
const QUIETEST: f32 = -60.0;
/// How far the bar comes down each time, in thousandths.
const FALL: u32 = 80;
/// How wide the button is, so it doesn't jump when its text changes.
const BUTTON: f32 = 70.0;

/// What is happening in a test.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Some headsets need a moment before the first sound comes.
    Opening,
    /// How many seconds are left to talk.
    Listening(u64),
    Playing,
    Done,
    Problem(String),
}

/// A test, working in the background. It stops when this goes out of use.
pub struct MicTest {
    microphone: String,
    shared: Arc<Shared>,
}

struct Shared {
    step: Mutex<Step>,
    /// How far the bar goes right now, in thousandths.
    bar: AtomicU32,
    /// The volume in percent. You can still change it while you talk.
    volume: AtomicU32,
    switch: Switch,
    window: Context,
}

impl MicTest {
    fn start(window: &Context, microphone: &str, volume: u32) -> MicTest {
        let shared = Arc::new(Shared {
            step: Mutex::new(Step::Opening),
            bar: AtomicU32::new(0),
            volume: AtomicU32::new(volume),
            switch: Switch {
                go: AtomicBool::new(true),
                stop: AtomicBool::new(false),
            },
            window: window.clone(),
        });
        let (test, name) = (shared.clone(), microphone.to_string());
        std::thread::spawn(move || {
            let last = test.run(&name).map_or_else(Step::Problem, |()| Step::Done);
            test.show(last, 0);
        });
        MicTest {
            microphone: microphone.to_string(),
            shared,
        }
    }

    fn step(&self) -> Step {
        let step = self.shared.step.lock();
        step.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for MicTest {
    fn drop(&mut self) {
        self.shared.switch.stop.store(true, Ordering::Relaxed);
    }
}

impl Shared {
    /// Shows the step, and how loud it is. The bar goes up at once and comes down slowly, which is
    /// calmer to look at.
    fn show(&self, step: Step, bar: u32) {
        *self.step.lock().unwrap_or_else(PoisonError::into_inner) = step;
        let before = self.bar.load(Ordering::Relaxed);
        let bar = bar.max(before.saturating_sub(FALL));
        self.bar.store(bar, Ordering::Relaxed);
        self.window.request_repaint();
    }

    fn run(&self, microphone: &str) -> Result<(), String> {
        let (mut heard, mut listened) = (0, 0);
        let voice = sound::listen(microphone, LENGTH, &self.switch.stop, |new| {
            heard = heard.max(loudest(new));
            listened += new.len();
            let left = LENGTH.saturating_sub(length_of(listened));
            let left = left.as_millis().div_ceil(1000);
            let step = Step::Listening(u64::try_from(left).unwrap_or(0).max(1));
            self.show(step, bar(loudest(new)));
        })
        .map_err(|error| sentence(&error.to_string()))?;
        if self.switch.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if heard < NOISE {
            return Err(
                "Hermium heard nothing. Is your microphone muted? If not, try another one in the \
                 list."
                    .to_string(),
            );
        }
        let volume = self.volume.load(Ordering::Relaxed);
        let voice = at_volume(voice, volume)
            .map_err(|error| format!("FFmpeg couldn't change the volume: {error}."))?;
        let voice = Watched {
            sound: &voice,
            shared: self,
        };
        speaker::play(voice, &self.switch)
            .map_err(|error| format!("Your headset or speaker doesn't work: {error}."))
    }
}

/// The sound that is played, which moves the bar on its way.
struct Watched<'a> {
    sound: &'a [u8],
    shared: &'a Shared,
}

impl Read for Watched<'_> {
    fn read(&mut self, place: &mut [u8]) -> std::io::Result<usize> {
        let count = self.sound.read(place)?;
        self.shared
            .show(Step::Playing, bar(loudest(&place[..count])));
        Ok(count)
    }
}

/// The row with the test. `test` is the one that is running, or that ran last.
pub fn row(ui: &mut Ui, test: &mut Option<MicTest>, microphone: &str, volume: u32, width: f32) {
    let same = |test: &MicTest| {
        let before = test.shared.volume.swap(volume, Ordering::Relaxed);
        let over = matches!(test.step(), Step::Done | Step::Problem(_));
        test.microphone == microphone && (before == volume || !over)
    };
    if !test.as_ref().is_some_and(same) {
        *test = None; // what it says is about another microphone or volume
    }
    let step = test.as_ref().map(MicTest::step);
    let can_test = !microphone.is_empty() && volume > 0;
    let about = match &step {
        _ if microphone.is_empty() => "Choose a microphone first.".to_string(),
        _ if volume == 0 => "With the volume at 0%, your voice isn't in your clips.".to_string(),
        None => "Talk for 5 seconds. Then you hear yourself, as loud as in your clips. Nothing is saved."
            .to_string(),
        Some(Step::Opening) => "Opening your microphone...".to_string(),
        Some(Step::Listening(1)) => "Talk now, for 1 more second.".to_string(),
        Some(Step::Listening(left)) => format!("Talk now, for {left} more seconds."),
        Some(Step::Playing) => "This is how you sound in your clips.".to_string(),
        Some(Step::Done) => {
            "Was that good? If not, change the volume or the microphone and test again.".to_string()
        }
        Some(Step::Problem(problem)) => problem.clone(),
    };
    let about = match step {
        Some(Step::Problem(_)) => RichText::new(about).color(ui.visuals().error_fg_color),
        _ => RichText::new(about),
    };
    let running = matches!(
        step,
        Some(Step::Opening | Step::Listening(_) | Step::Playing)
    );
    let bar = test.as_ref().filter(|_| running);
    let bar = bar.map(|test| test.shared.bar.load(Ordering::Relaxed));
    let (button, _) = parts::beside(ui, "Test your microphone", about, width, |ui| {
        parts::left_to_right(ui, |ui| {
            let size = vec2(BUTTON, ui.spacing().interact_size.y);
            let gap = ui.spacing().item_spacing.x;
            draw_bar(ui, width - BUTTON - gap, bar);
            let what = if running { "Stop" } else { "Test" };
            ui.add_enabled(can_test, Button::new(what).min_size(size))
        })
    });
    if button.clicked() {
        *test = (!running).then(|| MicTest::start(ui.ctx(), microphone, volume));
    }
}

/// Draws the bar, `full` in thousandths. Without a test there is only room for it.
fn draw_bar(ui: &mut Ui, width: f32, full: Option<u32>) {
    let (place, bar) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    let Some(full) = full else { return };
    bar.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, "What Hermium hears"));
    let (empty, color) = (
        ui.visuals().extreme_bg_color,
        ui.visuals().selection.bg_fill,
    );
    let round = CornerRadius::same(4);
    ui.painter().rect_filled(place, round, empty);
    #[allow(clippy::cast_precision_loss)] // it is 1000 at most
    let long = place.width() * full.min(1000) as f32 / 1000.0;
    if long >= place.height() {
        let size = vec2(long, place.height());
        let part = Align2::LEFT_CENTER.align_size_within_rect(size, place);
        ui.painter().rect_filled(part, round, color);
    }
}

/// How long this much sound plays.
fn length_of(bytes: usize) -> Duration {
    let second = RATE * u32::from(CHANNELS) * 2;
    Duration::from_secs_f64(f64::from(u32::try_from(bytes).unwrap_or(u32::MAX)) / f64::from(second))
}

/// The loudest moment of `sound`, from 0 to 32768.
fn loudest(sound: &[u8]) -> u16 {
    let (values, _) = sound.as_chunks::<2>();
    let values = values.iter().map(|value| i16::from_le_bytes(*value));
    values.map(i16::unsigned_abs).max().unwrap_or(0)
}

/// How far the bar goes for this, in thousandths. Like our ears, it counts in decibels: a voice that
/// is twice as strong doesn't sound twice as loud.
fn bar(loudest: u16) -> u32 {
    let decibels = 20.0 * (f32::from(loudest) / 32768.0).log10();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // it is from 0 to 1000
    let full = ((1.0 - decibels / QUIETEST).clamp(0.0, 1.0) * 1000.0).round() as u32;
    full
}

/// Makes `sound` as loud as in a clip, in the same way.
fn at_volume(sound: Vec<u8>, volume: u32) -> std::io::Result<Vec<u8>> {
    if volume == 100 {
        return Ok(sound);
    }
    let mut ffmpeg = ffmpeg::command()
        .args(volume_args(volume))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let input = ffmpeg.stdin.take();
    // On its own thread, because FFmpeg stops reading when nobody takes what it made.
    let giving = std::thread::spawn(move || input.map(|mut input| input.write_all(&sound)));
    let output = ffmpeg.wait_with_output()?;
    let _ = giving.join(); // if this failed, so did FFmpeg
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(std::io::Error::other(output.status.to_string()))
    }
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn volume_args(volume: u32) -> Vec<String> {
    let form = [
        "-f",
        "s16le",
        "-ar",
        &RATE.to_string(),
        "-ac",
        &CHANNELS.to_string(),
    ];
    let louder = format!("volume={volume}/100,{LIMITER}");
    [
        &["-v", "fatal"][..],
        &form,
        &["-i", "-", "-af", &louder],
        &form,
        &["-"],
    ]
    .concat()
    .into_iter()
    .map(String::from)
    .collect()
}

/// `there is no microphone` as a whole sentence.
fn sentence(problem: &str) -> String {
    let mut letters = problem.chars();
    let first = letters
        .next()
        .map(|letter| letter.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), letters.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_louder_voice_gets_a_longer_bar() {
        assert_eq!(loudest(&[0, 0, 0x00, 0x80, 1, 0]), 32768);
        assert_eq!(loudest(&[]), 0);
        assert_eq!([bar(0), bar(1), bar(32768)], [0, 0, 1000]);
        let bars = [328, 1000, 4000, 16000].map(bar);
        assert!(bars.is_sorted(), "{bars:?}");
        assert_eq!(bars[0], 333); // noise
        assert_eq!(length_of(192_000), Duration::from_secs(1));
    }

    #[test]
    fn the_volume_is_the_same_as_in_a_clip() {
        let args = volume_args(250).join(" ");
        let clip = crate::replay::sound_args(&[("Microphone", 250)]).join(" ");
        let filter = "volume=250/100,alimiter=level=0:latency=1";
        assert!(args.contains(filter) && clip.contains(filter));
        assert!(args.starts_with("-v fatal -f s16le -ar 48000 -ac 2 -i - -af "));
        assert!(args.ends_with(" -f s16le -ar 48000 -ac 2 -"));
        assert_eq!(at_volume(vec![1, 2, 3, 4], 100).unwrap(), [1, 2, 3, 4]);
    }

    #[test]
    fn a_problem_is_a_whole_sentence() {
        assert_eq!(
            sentence("there is no microphone"),
            "There is no microphone."
        );
        assert_eq!(
            sentence("USB mic is not connected"),
            "USB mic is not connected."
        );
    }
}
