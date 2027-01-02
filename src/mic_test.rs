//! The microphone test in the settings: you hear yourself live, as loud as in your clips, and a bar
//! shows what Hermium hears. Every bit of sound is thrown away once it was played.

use crate::parts;
use crate::sound;
use crate::speaker::Live;
use eframe::egui::{
    Align2, Button, Context, CornerRadius, RichText, Role, Sense, Ui, WidgetInfo, vec2,
};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A test stops by itself after this, so the microphone doesn't stay open if you forget it.
const LONGEST: Duration = Duration::from_secs(60);
/// How long it may be quiet before Hermium says that it hears nothing.
const QUIET: Duration = Duration::from_secs(4);
/// Without a headset, the microphone can hear the speaker, and that gets louder and louder. If it is
/// this loud for this long without a break, the test stops.
const WHISTLE: (u16, Duration) = (29_000, Duration::from_millis(1200));
/// Anything quieter than this (1% of the loudest there is) is only noise, not a voice.
const NOISE: u16 = 328;
/// The loudest there is.
const LOUDEST: f32 = 32767.0;
/// How much of its strength the sound gets back with every sample after it was too loud. It takes
/// about 0.05 seconds, like in a clip.
const RECOVER: f32 = 1.0 / 2400.0;
/// The quietest sound that the bar shows, in decibels. The loudest there is has 0.
const QUIETEST: f32 = -60.0;
/// How far the bar comes down for every new bit of sound, in thousandths.
const FALL: u32 = 15;
/// How often the bar moves.
const MOVE: Duration = Duration::from_millis(33);
/// How wide the button is, so it doesn't jump when its text changes.
const BUTTON: f32 = 70.0;

/// What is happening in a test.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Some headsets need a moment before the first sound comes.
    Opening,
    Live,
    /// Nothing came for a while.
    Quiet,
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
    /// The volume in percent. You can change it while you listen.
    volume: AtomicU32,
    stop: AtomicBool,
    window: Context,
}

impl MicTest {
    fn start(window: &Context, microphone: &str, volume: u32) -> MicTest {
        let shared = Arc::new(Shared {
            step: Mutex::new(Step::Opening),
            bar: AtomicU32::new(0),
            volume: AtomicU32::new(volume),
            stop: AtomicBool::new(false),
            window: window.clone(),
        });
        let (test, name) = (shared.clone(), microphone.to_string());
        std::thread::spawn(move || {
            let last = test.run(&name).map_or_else(Step::Problem, |()| Step::Done);
            test.show(last);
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
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Shared {
    fn show(&self, step: Step) {
        let mut now = self.step.lock().unwrap_or_else(PoisonError::into_inner);
        if *now == step {
            self.window.request_repaint_after(MOVE); // only the bar is different
        } else {
            *now = step;
            self.window.request_repaint();
        }
    }

    fn run(&self, microphone: &str) -> Result<(), String> {
        let started = Instant::now();
        let mut last_voice = started;
        let mut last_calm = started;
        let mut volume = Volume::default();
        // It opens after the microphone: some headsets change how they play sound then.
        let mut speaker = None;
        let mut problem = None;
        let listened = sound::listen(microphone, &self.stop, |new| {
            if loudest(new) >= NOISE {
                last_voice = Instant::now();
            }
            let sound = volume.change(new, self.volume.load(Ordering::Relaxed));
            let loud = loudest(&sound);
            // Also before the volume, or with a low one it would never be loud enough.
            if loudest(new).max(loud) < WHISTLE.0 {
                last_calm = Instant::now();
            }
            // The bar goes up at once and comes down slowly, which is calmer to look at.
            let before = self.bar.load(Ordering::Relaxed);
            let now = bar(loud).max(before.saturating_sub(FALL));
            self.bar.store(now, Ordering::Relaxed);
            self.show(if last_voice.elapsed() < QUIET {
                Step::Live
            } else {
                Step::Quiet
            });
            if last_calm.elapsed() > WHISTLE.1 {
                let text = "It got too loud, so the test stopped. Use a headset, or turn the volume \
                            down.";
                problem = Some(text.to_string());
            } else if let Err(error) = play(&mut speaker, &sound) {
                problem = Some(format!("Your headset or speaker doesn't work: {error}."));
            }
            problem.is_none() && started.elapsed() < LONGEST
        });
        listened.map_err(|error| sentence(&error.to_string()))?;
        problem.map_or(Ok(()), Err)
    }
}

/// Plays this on `speaker`. If that is gone or not open yet, it opens the one Windows uses now.
fn play(speaker: &mut Option<Live>, sound: &[u8]) -> Result<(), windows::core::Error> {
    if speaker.as_ref().is_some_and(|open| open.add(sound).is_ok()) {
        return Ok(());
    }
    speaker.insert(Live::open()?).add(sound)
}

/// Makes sound louder or quieter, like FFmpeg does it for clips: what would be too loud is held back
/// for a moment, so it doesn't crackle.
struct Volume {
    /// How much is left of the sound right now, 1 is all of it.
    held: f32,
}

impl Default for Volume {
    fn default() -> Self {
        Volume { held: 1.0 }
    }
}

impl Volume {
    fn change(&mut self, sound: &[u8], percent: u32) -> Vec<u8> {
        if percent == 100 {
            return sound.to_vec(); // also without holding back, like in a clip
        }
        #[allow(clippy::cast_precision_loss)] // it is 1000 at most
        let louder = percent as f32 / 100.0;
        let (samples, _) = sound.as_chunks::<4>();
        let change = |&[a, b, c, d]: &[u8; 4]| {
            let both = [[a, b], [c, d]].map(|side| f32::from(i16::from_le_bytes(side)) * louder);
            let most = both[0].abs().max(both[1].abs());
            let fits = LOUDEST / most.max(LOUDEST);
            self.held = (self.held + RECOVER * (1.0 - self.held)).min(fits);
            #[allow(clippy::cast_possible_truncation)] // it fits, because of `held`
            let [[a, b], [c, d]] = both.map(|side| ((side * self.held) as i16).to_le_bytes());
            [a, b, c, d]
        };
        samples.iter().flat_map(change).collect()
    }
}

/// The row with the test. `test` is the one that is running, or that had a problem.
pub fn row(ui: &mut Ui, test: &mut Option<MicTest>, microphone: &str, volume: u32, width: f32) {
    let can_test = !microphone.is_empty() && volume > 0;
    if let Some(running) = test {
        let before = running.shared.volume.swap(volume, Ordering::Relaxed);
        let outdated = match running.step() {
            Step::Done => true,
            Step::Problem(_) => before != volume,
            _ => !can_test,
        };
        if outdated || running.microphone != microphone {
            *test = None;
        }
    }
    let step = test.as_ref().map(MicTest::step);
    let bad = ui.visuals().error_fg_color;
    let about = match &step {
        _ if microphone.is_empty() => RichText::new("Choose a microphone first."),
        _ if volume == 0 => RichText::new("With the volume at 0%, your voice isn't in your clips."),
        Some(Step::Opening) => RichText::new("Opening your microphone..."),
        Some(Step::Live) => RichText::new(
            "This is how loud you are in your clips. Change the volume until you like it.",
        ),
        Some(Step::Quiet) => RichText::new(
            "Hermium hears nothing. Is your microphone muted? If not, try another one in the list.",
        )
        .color(bad),
        Some(Step::Problem(problem)) => RichText::new(problem).color(bad),
        Some(Step::Done) | None => RichText::new(
            "You hear yourself while you talk. Use a headset, or it can whistle. Nothing is saved.",
        ),
    };
    let running = matches!(step, Some(Step::Opening | Step::Live | Step::Quiet));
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
    }

    #[test]
    fn a_louder_voice_never_crackles() {
        let sound = |value: i16, samples: usize| value.to_le_bytes().repeat(2 * samples);
        let last =
            |sound: &[u8]| i16::from_le_bytes([sound[sound.len() - 2], sound[sound.len() - 1]]);
        let mut volume = Volume::default();
        assert_eq!(volume.change(&sound(-32768, 2), 100), sound(-32768, 2));
        assert_eq!(volume.change(&sound(-1000, 9), 250), sound(-2500, 9));
        assert_eq!(volume.change(&sound(1000, 9), 50), sound(500, 9));
        // Too loud: as loud as possible, and not a bit more.
        assert!(last(&volume.change(&sound(20_000, 100), 1000)) >= 32_766);
        assert!(last(&volume.change(&sound(-20_000, 100), 1000)) <= -32_766);
        // After that it comes back slowly.
        assert!(last(&volume.change(&sound(1000, 1), 200)) < 400);
        assert!(last(&volume.change(&sound(1000, 48_000), 200)) >= 1999);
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
