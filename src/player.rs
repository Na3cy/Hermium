//! Plays a part of a clip in the Trim window.
//!
//! One FFmpeg makes the pictures and another one the sound, bit by bit. They wait for us when we
//! have enough, so only a few pictures are in memory at a time.

use crate::sound::{CHANNELS, RATE};
use crate::speaker::{self, Switch};
use crate::trim::{BIG_WIDTH, Picture, Sound, TrimError};
use crate::{ffmpeg, job, log};
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Instant;

/// Pictures per second. Enough to find the right moment, and half the work of 60.
const FPS: u32 = 30;
/// How many seconds FFmpeg works ahead. Pictures are big, so only a few. The sound is small, and
/// Windows wants 0.2 seconds of it before it can start.
const PICTURES_AHEAD: &str = "0.1";
const SOUND_AHEAD: &str = "0.5";
/// How many pictures are kept ready.
const READY: usize = 2;

/// A part of a clip that is playing. It stops when you drop it.
#[derive(Debug)]
pub struct Player {
    programs: Vec<Child>,
    pictures: Receiver<Vec<u8>>,
    /// The next picture, if it is too early to show it.
    next: Option<Vec<u8>>,
    /// How many pictures were shown.
    shown: u32,
    height: usize,
    from: f64,
    until: f64,
    /// When the first picture was there. The time counts from then on.
    started: Option<Instant>,
    /// Whether all pictures are made.
    done: bool,
    switch: Arc<Switch>,
}

impl Player {
    /// Plays the clip `from` until `until` (in seconds), with the `sounds` you keep. `height` is how
    /// high its pictures are when they are `BIG_WIDTH` wide. `huge` is for clips in 4K.
    pub fn start(
        clip: &Path,
        (from, until): (f64, f64),
        sounds: &[Sound],
        height: usize,
        huge: bool,
    ) -> Result<Player, TrimError> {
        let (sender, pictures) = sync_channel(READY);
        let mut player = Player {
            programs: Vec::new(),
            pictures,
            next: None,
            shown: 0,
            height,
            from,
            until,
            started: None,
            done: false,
            switch: Arc::default(),
        };
        let mut video = player.run(clip, PICTURES_AHEAD, quicker(huge), &picture_args())?;
        let size = BIG_WIDTH * height * 3;
        std::thread::spawn(move || {
            loop {
                let mut picture = vec![0; size];
                // Sending waits until there is room, and fails when the player is gone.
                if video.read_exact(&mut picture).is_err() || sender.send(picture).is_err() {
                    return;
                }
            }
        });
        if let Some(args) = sound_args(sounds) {
            let sound = player.run(clip, SOUND_AHEAD, &[], &args)?;
            let switch = player.switch.clone();
            std::thread::spawn(move || {
                if let Err(error) = speaker::play(sound, &switch) {
                    log::problem(&format!("warning: Trim plays without sound ({error})."));
                }
            });
        }
        Ok(player)
    }

    /// Starts an FFmpeg that makes something out of this part of the clip.
    /// It works `ahead` this many seconds and not more, or a lot would wait in its memory.
    /// `before` are instructions for reading the clip, `args` for what to make.
    fn run(
        &mut self,
        clip: &Path,
        ahead: &str,
        before: &[&str],
        args: &[String],
    ) -> Result<ChildStdout, TrimError> {
        let mut ffmpeg = ffmpeg::command()
            // One thread: quick enough for this, and it needs the least memory.
            .args(["-nostdin", "-v", "fatal", "-threads", "1"])
            .args(["-filter_threads", "1"])
            .args(before)
            .args(["-readrate", "1", "-readrate_initial_burst", ahead])
            .args(["-ss", &format!("{:.3}", self.from), "-i"])
            .arg(clip)
            .args(["-t", &format!("{:.3}", self.until - self.from)])
            .args(args)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(TrimError::Start)?;
        let output = ffmpeg.stdout.take();
        let tied = job::stop_with_hermium(&mut ffmpeg);
        self.programs.push(ffmpeg);
        tied.map_err(|error| TrimError::Start(std::io::Error::other(error)))?;
        output.ok_or_else(|| TrimError::Start(std::io::Error::other("no output")))
    }

    /// The moment that is playing now, in seconds from the start of the clip.
    pub fn now(&self) -> f64 {
        let played = self
            .started
            .map_or(0.0, |start| start.elapsed().as_secs_f64());
        (self.from + played).min(self.until)
    }

    /// Whether everything was played.
    pub fn is_over(&self) -> bool {
        if self.started.is_some() {
            self.now() >= self.until
        } else {
            self.done // FFmpeg stopped without any picture
        }
    }

    /// The picture to show now, if there is a new one.
    pub fn picture(&mut self) -> Option<Picture> {
        let mut newest = None;
        while let Some(picture) = self.next.take().or_else(|| self.receive()) {
            if self.started.is_none() {
                self.started = Some(Instant::now());
                self.switch.go.store(true, Ordering::Relaxed); // the sound starts with it
            }
            if self.from + f64::from(self.shown) / f64::from(FPS) > self.now() {
                self.next = Some(picture);
                break;
            }
            self.shown += 1;
            newest = Some(picture);
        }
        newest.map(|dots| Picture {
            width: BIG_WIDTH,
            height: self.height,
            dots,
        })
    }

    fn receive(&mut self) -> Option<Vec<u8>> {
        match self.pictures.try_recv() {
            Ok(picture) => Some(picture),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.done = true;
                None
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.switch.stop.store(true, Ordering::Relaxed);
        for program in &mut self.programs {
            let _ = program.kill(); // it may have just stopped by itself, which is fine
            let _ = program.wait();
        }
    }
}

/// One thread is too slow for H.265 in 4K, and a second one costs a lot of memory. So for `huge`
/// clips FFmpeg leaves out the step that smooths the edges of blocks. You don't see that when the
/// picture gets this much smaller.
fn quicker(huge: bool) -> &'static [&'static str] {
    if huge {
        &["-skip_loop_filter", "all"]
    } else {
        &[]
    }
}

/// The instructions for FFmpeg. Kept separate so tests can check them.
fn picture_args() -> Vec<String> {
    let size = format!("fps={FPS},scale={BIG_WIDTH}:-2");
    let args = ["-map", "0:v:0", "-vf", &size];
    let form = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-"];
    args.into_iter().chain(form).map(String::from).collect()
}

/// The instructions for FFmpeg, or `None` if there is nothing to hear.
fn sound_args(sounds: &[Sound]) -> Option<Vec<String>> {
    let kept: Vec<usize> = sounds.iter().filter(|s| s.keep).map(|s| s.track).collect();
    if kept.is_empty() {
        return None;
    }
    let in_time = ffmpeg::SOUND_IN_TIME;
    let each: Vec<String> = (kept.iter())
        .map(|t| format!("[0:a:{t}]{in_time}[{t}];"))
        .collect();
    let inputs: Vec<String> = kept.iter().map(|t| format!("[{t}]")).collect();
    let (each, inputs) = (each.concat(), inputs.concat());
    let mix = format!("{each}{inputs}amix=inputs={}:normalize=0[all]", kept.len());
    let (rate, ears) = (RATE.to_string(), CHANNELS.to_string());
    let args = ["-filter_complex", &mix, "-map", "[all]"];
    let form = ["-ar", &rate, "-ac", &ears, "-f", "s16le", "-"];
    Some(args.into_iter().chain(form).map(String::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(track: usize, keep: bool) -> Sound {
        Sound {
            track,
            name: "PC sound".to_string(),
            keep,
        }
    }

    #[test]
    fn you_hear_only_the_sounds_you_keep() {
        let args = |sounds: &[Sound]| sound_args(sounds).map(|args| args.join(" "));
        let both = args(&[sound(1, true), sound(2, true)]).unwrap();
        assert!(both.contains("[0:a:1]aresample=async=1"));
        assert!(both.contains("[1];[0:a:2]aresample=async=1"));
        assert!(both.contains("[2];[1][2]amix=inputs=2:normalize=0[all]"));
        let one = args(&[sound(1, false), sound(2, true)]).unwrap();
        assert!(one.contains("[2];[2]amix=inputs=1"));
        assert!(!one.contains("[0:a:1]"));
        assert_eq!(args(&[sound(1, false)]), None);
        assert_eq!(args(&[]), None);
    }

    #[test]
    fn pictures_wait_for_their_moment() {
        let (sender, pictures) = sync_channel(READY);
        let mut player = Player {
            programs: Vec::new(),
            pictures,
            next: None,
            shown: 0,
            height: 0,
            from: 5.0,
            until: 3600.0,
            started: None,
            done: false,
            switch: Arc::default(),
        };
        assert!(player.picture().is_none());
        assert!(!player.is_over() && !player.switch.go.load(Ordering::Relaxed));
        for number in 0..2 {
            sender.send(vec![number]).unwrap();
        }
        assert!(player.picture().is_some()); // the first one starts the clock
        assert!(player.switch.go.load(Ordering::Relaxed));
        assert!(player.now() >= 5.0);
        sender.send(vec![2]).unwrap();
        player.started = Instant::now().checked_sub(std::time::Duration::from_secs(1));
        assert_eq!(player.picture().unwrap().dots, [2]); // late, so it skips one
        player.until = 5.5;
        assert!(player.is_over());
    }

    #[test]
    fn a_clip_without_pictures_is_over_at_once() {
        let (sender, pictures) = sync_channel::<Vec<u8>>(READY);
        drop(sender);
        let mut player = Player {
            programs: Vec::new(),
            pictures,
            next: None,
            shown: 0,
            height: 0,
            from: 0.0,
            until: 10.0,
            started: None,
            done: false,
            switch: Arc::default(),
        };
        assert!(player.picture().is_none());
        assert!(player.is_over());
    }
}
