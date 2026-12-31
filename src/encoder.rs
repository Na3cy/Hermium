//! Which part of the PC makes the videos.
//!
//! An NVIDIA graphics card has a chip for it (NVENC), so a game hardly notices. On a PC without
//! one, the processor does it, with the encoder that comes with Windows. That is much more work,
//! so those videos are smaller: 720p with 60 pictures per second, or 1080p with 30.

use crate::settings::{Codec, FrameRateMode, QualityPreset, Resolution, Settings};
use crate::{ffmpeg, job, log, memory};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

/// FFmpeg's name for the encoder that comes with Windows.
const WINDOWS_ENCODER: &str = "h264_mf";
/// The most memory the test of an encoder gets, in megabytes. Without a limit, NVIDIA's takes up
/// to 180 MB for a moment, even for a single picture.
const TEST_MEMORY_MB: usize = 40;
/// How long the test of an encoder may take. It is normally done in less than a second, but the driver
/// of a graphics card can hang.
const TEST_TIME: Duration = Duration::from_secs(10);
/// How often to look whether the test is done.
const LOOK: Duration = Duration::from_millis(10);
/// The most megabits per second the processor has to make. More hardly helps at 720p.
const PROCESSOR_BITRATE: u32 = 12;
/// For the encoder of Windows: the smallest videos that still look fine. At a low bitrate it makes
/// them up to twice as big as asked, so this is the way to a really small one.
pub const SMALLEST: [&str; 4] = ["-rate_control", "quality", "-quality", "10"];

/// What `NVIDIA_CARD` is called in FFmpeg's other instructions.
pub const NVIDIA_NAME: &str = "nvidia";
/// Tells FFmpeg to use the NVIDIA card (0x10de is NVIDIA's number) for Direct3D 11 too. Many laptops
/// have a second graphics chip. If Windows picks that one, the pictures are in its memory, where
/// NVENC can't read them, and FFmpeg stops.
pub const NVIDIA_CARD: [&str; 2] = ["-init_hw_device", "d3d11va=nvidia:,vendor_id=0x10de"];

/// What to tell people whose PC can't make videos at all.
pub const NO_ENCODER: &str = "this PC has no video encoder that Hermium can use. It needs an NVIDIA graphics card, \
     or the encoder that comes with Windows. On an N edition of Windows, install Microsoft's free \
     Media Feature Pack for that one";

/// What makes the videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    /// The chip on an NVIDIA graphics card.
    Nvidia,
    /// The processor, with the encoder that comes with Windows. It only makes H.264.
    Processor,
}

impl Encoder {
    /// Looks for the best encoder for `wanted`, and returns the format it will make. `None` means
    /// this PC has none. Takes a fraction of a second.
    pub fn find(wanted: Codec) -> std::io::Result<Option<(Encoder, Codec)>> {
        choose(wanted, works)
    }

    /// FFmpeg's instructions for this encoder. `preset` is NVIDIA's: p1 is fast, p7 looks best.
    pub fn args(self, codec: Codec, preset: &str) -> Vec<String> {
        let args: &[&str] = match self {
            Encoder::Nvidia => &[
                "-c:v",
                codec.nvidia_encoder(),
                "-preset",
                preset,
                "-rc",
                "vbr", // variable bitrate: more data for busy scenes, less for calm ones
                // Low memory: no looking ahead, no reordered frames, and only 2 frames
                // waiting for the video chip. This cuts FFmpeg's RAM use by about two thirds.
                "-rc-lookahead",
                "0",
                "-bf",
                "0",
                "-delay",
                "0",
                "-surfaces",
                "2",
            ],
            Encoder::Processor => &[
                "-c:v",
                WINDOWS_ENCODER,
                "-hw_encoding",
                "0", // really the processor, not a graphics card we haven't tested
                "-rate_control",
                "pc_vbr", // variable bitrate, with a limit for the peaks
            ],
        };
        args.iter().map(ToString::to_string).collect()
    }

    /// How long after recording a picture this encoder gives it back.
    pub fn delay(self, fps: u32) -> Duration {
        match self {
            Encoder::Nvidia => Duration::ZERO,
            Encoder::Processor => {
                let processors = std::thread::available_parallelism().map_or(1, usize::from);
                Duration::from_secs(1) * held_back(processors) / fps.max(1)
            }
        }
    }

    /// The settings to really record with: `codec`, and nothing that is too much for this encoder.
    pub fn fit(self, codec: Codec, settings: &Settings) -> Settings {
        let mut fitting = Settings {
            codec,
            ..settings.clone()
        };
        if self == Encoder::Processor {
            let video = settings.video();
            let (resolution, fps) = match (video.fps, video.resolution) {
                (31.., _) => (Resolution::P720, video.fps.min(60)),
                (_, Resolution::P720) => (Resolution::P720, video.fps),
                _ => (Resolution::P1080, video.fps),
            };
            fitting.quality_preset = QualityPreset::Custom;
            fitting.resolution = resolution;
            fitting.fps = fps;
            fitting.bitrate_mbps = video.bitrate_mbps.min(PROCESSOR_BITRATE);
            // With a variable frame rate, the pictures it keeps to itself could be minutes old.
            fitting.frame_rate_mode = FrameRateMode::Constant;
        }
        fitting
    }

    /// What to tell the person if this is not what they asked for. `used` comes from `fit`, and
    /// `size` is the width and height of the clips it makes.
    pub fn note(self, wanted: Codec, used: &Settings, size: (u32, u32)) -> Option<String> {
        let name = used.codec.name();
        match self {
            Encoder::Processor => {
                let (width, height) = size;
                Some(format!(
                    "No NVIDIA encoder found, so your processor makes the video ({name}, {width} x {height}, {} fps)",
                    used.fps
                ))
            }
            Encoder::Nvidia if wanted != used.codec => Some(format!(
                "Your graphics card can't make {}, so this is {name}",
                wanted.name()
            )),
            Encoder::Nvidia => None,
        }
    }
}

/// How many pictures the encoder of Windows always keeps to itself, on a PC with this many logical
/// `processors`. We measured 12 with 12 processors, and 16 with 28.
fn held_back(processors: usize) -> u32 {
    u32::try_from(processors).map_or(16, |processors| processors.min(16))
}

/// Picks the first encoder that works: NVIDIA in the format you want, NVIDIA in H.264, and then
/// the one of Windows.
fn choose(
    wanted: Codec,
    works: impl Fn(&str) -> std::io::Result<bool>,
) -> std::io::Result<Option<(Encoder, Codec)>> {
    let mut codecs = vec![wanted, Codec::H264];
    codecs.dedup(); // don't test H.264 twice
    for codec in codecs {
        if works(codec.nvidia_encoder())? {
            return Ok(Some((Encoder::Nvidia, codec)));
        }
    }
    let windows = works(WINDOWS_ENCODER)?;
    Ok(windows.then_some((Encoder::Processor, Codec::H264)))
}

/// Lets FFmpeg make one black picture with this encoder, to see if it works on this PC.
fn works(encoder: &str) -> std::io::Result<bool> {
    let picture = ["-f", "lavfi", "-i", "color=black:size=640x360"];
    let mut test = ffmpeg::command()
        .args(["-nostdin", "-v", "quiet"])
        .args(picture)
        .args(["-frames:v", "1", "-c:v", encoder, "-f", "null", "-"])
        .stderr(Stdio::null()) // not working is a normal answer, so it doesn't go to the log
        .spawn()?;
    // If that fails, the test is ended, and the encoder counts as one that doesn't work.
    let _ = job::stop_with_hermium(&mut test);
    memory::limit(&test, TEST_MEMORY_MB); // only after the line above, which would undo it
    let answer = succeeds_within(&mut test, TEST_TIME)?;
    if answer.is_none() {
        log::problem(&format!(
            "warning: {encoder} didn't answer for {} seconds, so Hermium goes on without it.",
            TEST_TIME.as_secs()
        ));
    }
    Ok(answer.unwrap_or(false))
}

/// Waits until `program` is done, and returns whether it went well. If it takes longer than `limit`,
/// this ends it and returns `None`.
fn succeeds_within(program: &mut Child, limit: Duration) -> std::io::Result<Option<bool>> {
    let started = Instant::now();
    while started.elapsed() < limit {
        if let Some(status) = program.try_wait()? {
            return Ok(Some(status.success()));
        }
        std::thread::sleep(LOOK);
    }
    let _ = program.kill(); // it may have just stopped by itself, which is fine
    let _ = program.wait();
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_every_encoder_once() {
        let tested = std::cell::RefCell::new(Vec::new());
        let nothing_works = |encoder: &str| {
            tested.borrow_mut().push(encoder.to_string());
            Ok(false)
        };
        assert_eq!(choose(Codec::H264, nothing_works).unwrap(), None);
        assert_eq!(tested.take(), ["h264_nvenc", "h264_mf"]);
        assert_eq!(choose(Codec::Av1, nothing_works).unwrap(), None);
        assert_eq!(tested.take(), ["av1_nvenc", "h264_nvenc", "h264_mf"]);
    }

    #[test]
    fn a_test_that_hangs_is_ended() {
        let start = |arguments: &[&str]| {
            let mut program = std::process::Command::new(arguments[0]);
            program.args(&arguments[1..]).stdout(Stdio::null());
            program.spawn().unwrap()
        };
        let enough = Duration::from_secs(20);
        let mut good = start(&["cmd", "/c", "exit 0"]);
        assert_eq!(succeeds_within(&mut good, enough).unwrap(), Some(true));
        let mut bad = start(&["cmd", "/c", "exit 1"]);
        assert_eq!(succeeds_within(&mut bad, enough).unwrap(), Some(false));

        let mut hangs = start(&["ping", "-n", "60", "127.0.0.1"]);
        let answer = succeeds_within(&mut hangs, Duration::from_millis(100));
        assert_eq!(answer.unwrap(), None);
        assert!(hangs.try_wait().unwrap().is_some()); // it is gone
    }

    #[test]
    fn the_best_encoder_that_works_is_used() {
        let find = |wanted, working: &[&str]| {
            choose(wanted, |name: &str| Ok(working.contains(&name))).unwrap()
        };
        let all = ["h264_nvenc", "hevc_nvenc", "av1_nvenc", "h264_mf"];
        assert_eq!(find(Codec::Av1, &all), Some((Encoder::Nvidia, Codec::Av1)));
        // An older NVIDIA card can't make AV1.
        assert_eq!(
            find(Codec::Av1, &["h264_nvenc", "h264_mf"]),
            Some((Encoder::Nvidia, Codec::H264))
        );
        assert_eq!(
            find(Codec::H265, &["h264_mf"]),
            Some((Encoder::Processor, Codec::H264))
        );
        assert_eq!(find(Codec::H264, &[]), None);
    }

    #[test]
    fn without_ffmpeg_there_is_an_error() {
        let missing = |_: &str| Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert!(choose(Codec::H264, missing).is_err());
    }

    #[test]
    fn the_processor_gets_smaller_videos() {
        let video = |preset, resolution, fps| {
            let settings = Settings {
                quality_preset: preset,
                resolution,
                fps,
                codec: Codec::Av1,
                frame_rate_mode: FrameRateMode::Variable,
                ..Settings::default()
            };
            let fitting = Encoder::Processor.fit(Codec::H264, &settings);
            assert_eq!(fitting.codec, Codec::H264);
            assert_eq!(fitting.frame_rate_mode, FrameRateMode::Constant);
            let video = fitting.video();
            (video.resolution, video.fps, video.bitrate_mbps)
        };
        let (custom, native) = (QualityPreset::Custom, Resolution::Native);
        let (small, big) = (Resolution::P720, Resolution::P1080);
        assert_eq!(video(QualityPreset::Low, native, 1), (small, 30, 5));
        assert_eq!(video(QualityPreset::Standard, native, 1), (small, 60, 12));
        assert_eq!(video(QualityPreset::High, native, 1), (small, 60, 12));
        assert_eq!(video(custom, native, 144), (small, 60, 12));
        assert_eq!(video(custom, Resolution::P2160, 30), (big, 30, 12));
        assert_eq!(video(custom, small, 24), (small, 24, 12));
    }

    #[test]
    fn nvidia_keeps_your_settings() {
        let settings = Settings::default();
        assert_eq!(Encoder::Nvidia.fit(settings.codec, &settings), settings);
        assert_eq!(
            Encoder::Nvidia.note(settings.codec, &settings, (1920, 1080)),
            None
        );
        assert_eq!(Encoder::Nvidia.delay(60), Duration::ZERO);
        assert!(Encoder::Processor.delay(60) > Duration::ZERO);
    }

    #[test]
    fn the_processor_keeps_some_pictures_to_itself() {
        assert_eq!(held_back(4), 4);
        assert_eq!(held_back(12), 12);
        assert_eq!(held_back(28), 16);
    }

    #[test]
    fn says_what_is_different() {
        let settings = Settings::default();
        let used = Encoder::Processor.fit(Codec::H264, &settings);
        let note = Encoder::Processor
            .note(settings.codec, &used, (1480, 620))
            .unwrap();
        assert!(note.contains("processor makes the video (H.264, 1480 x 620, 60 fps)"));
        let note = Encoder::Nvidia
            .note(Codec::Av1, &settings, (1920, 1080))
            .unwrap();
        assert_eq!(note, "Your graphics card can't make AV1, so this is H.264");
    }
}
