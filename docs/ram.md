# How much RAM Hermium uses, next to Medal

Hermium's main promise is low RAM use. This page has what we measured in a real game, on the
same PC with settings as close as we could get them, and how to measure it yourself.

## Results

Valorant, 5 minutes of play for each line, saving one 30-second clip on the way.

| App | Average in RAM | Highest in RAM | Reserved (average, highest) |
| --- | ---: | ---: | ---: |
| Hermium at 1080p | **53 MB** | 66 MB | 196 MB, 227 MB |
| Hermium at 1440p | **about 64 MB** | 75 MB | about 234 MB, 262 MB |
| Medal at 1080p | **959 MB** | 1,417 MB | 1,839 MB, 2,149 MB |
| Medal at 1440p | **983 MB** | 1,141 MB | 1,993 MB, 2,236 MB |

Hermium uses about 15 to 18 times less RAM than Medal, and stays far under its own limit of
150 MB. In 4K it needs more: see [Every size](#every-size).

- **In RAM** is what the app has in RAM right now: Task Manager's "Memory" column. Hermium's
  150 MB limit is on this number.
- **Reserved** is all the memory the app has asked Windows for: the "Commit size" column in Task
  Manager's Details tab. Windows keeps it in RAM or, when RAM runs low, in the page file.
- Both count the app and every program it starts, like FFmpeg for Hermium and MedalEncoder for
  Medal.

Where the memory goes, on average:

- Hermium at 1080p: FFmpeg 49 MB, Hermium itself 3 MB. At 1440p FFmpeg is about 60 MB.
- Medal at 1080p: MedalEncoder 594 MB, Medal's window and helpers 363 MB. MedalEncoder went up and
  down a lot: from about 600 MB to 1,053 MB in the same round.

With no game running, Hermium recording the desktop at 1080p used 49 MB (193 MB reserved).
Medal waiting for a game used 235 MB (1,210 MB reserved).

The Hermium 1440p average is "about", because that run counted on from the 1080p run before it,
a bug in the script that is fixed now. Its live readings stayed at 64 to 65 MB the whole round.
The highest numbers are exact.

## Every size

The highest numbers on 31 December 2026, for Hermium and everything it starts:

| | 1080p | 1440p | 4K |
| --- | ---: | ---: | ---: |
| Before a recording | 2 MB | 2 MB | 2 MB |
| While recording | 54 MB | 68 MB | 109 MB |
| Saving a clip while recording | 63 MB | 78 MB | 119 MB |
| After a recording | 2 MB | 2 MB | 2 MB |
| Trim playing a clip, not recording | 69 MB | 79 MB | 113 MB |
| Trim playing a clip while recording | 121 MB | 144 MB | 220 MB |

- **PC:** RTX 5060 Ti, AMD Ryzen 5 9600X, Windows 11, two 1080p screens. For 1440p and 4K, Hermium scaled the
  picture up. We haven't tried a real 4K screen yet.
- **Settings:** `quality_preset` custom, `resolution` 1080p, 1440p or 2160p, `bitrate_mbps` 20, 30 or 60, `codec`
  h264, `fps` 60, `frame_rate_mode` constant, no microphone, the PC's sound on.
- **Not in a game:** Hermium recorded the desktop, with a small moving square on it.
- **Trim** played a new clip in the same size as the recording. Clips from beta 6 and older need more: 77, 102 and
  156 MB without a recording, and 128, 167 and 263 MB with one. With an older 4K clip and a 1080p recording it was
  206 MB, and with H.265 and 4K for both 291 MB.
- **Save picture** in Trim, clicked while the clip plays during a recording: 159 MB for 1440p and 280 MB for 4K, for
  about a second. That was on the PC with the RTX 5070 [below](#how-we-measured).
- **Shrinking** a clip while recording at 1080p: 99 MB for a 1080p clip, and 110 MB for a 4K clip.

### Two hours in a row

On 2 January 2027, Hermium recorded a desktop with a moving picture on it for two hours, at 1080p and 60 fps with the
PC's sound. It saved a clip every 10 minutes, and made a long recording of 20 minutes on the way.

| | In RAM |
| --- | ---: |
| First quarter of an hour | 55 MB |
| Last quarter of an hour | 56 MB |

It went up by about 1 MB in the first hour, and then it stayed the same. We looked every 20 seconds, so the short moments
of saving a clip aren't in these numbers. All the videos were complete, and the log had no warnings.

### The known exception

Trim may go over the 150 MB limit while it plays a 4K clip during a recording. With a clip from beta 6 or older, that
is also true for 1440p, and a little for 4K without a recording. **Save picture** can take it over the limit for about
a second, from 1440p on, because it unpacks the whole picture in its full size. Trim has to unpack the pictures to
show them, and in 4K each one is four times as big as in 1080p. Not many people trim while they record, and Hermium
gives the memory back when you close Trim. If you change Trim, measure it again and update the table.

### The first time a window opens

The first time you open a window of Hermium after an update, it needs up to 89 MB for about 0.2 seconds. Every time
after that it is about 36 MB, and around 4 MB once the window is there. While Hermium records at 1080p, that first time
is about 142 MB in total, so it stays under the limit. In 4K it can be about 197 MB, for that one moment.

It is the graphics driver that gets ready to draw for a program it hasn't seen before. We tried other OpenGL versions,
no vsync and the driver's own settings, and none of them changed it. Measured on 2 January 2027 on the PC with the
RTX 5060 Ti, with driver 621.47. The 4K number is that peak added to what a 4K recording uses.

## How we measured

**PC:** Intel Core i7-14700KF, 32 GB RAM, NVIDIA GeForce RTX 5070 (driver 621.40), Windows 11.
Main screen 2560 x 1440 at 240 Hz with 125% scaling, and a second screen.

**Both apps** recorded the main screen at 60 fps with the NVIDIA encoder in H.265, variable frame
rate, 30-second clips, the PC's sound and the microphone. Only one app ran at a time.

- **Hermium:** version 0.1.0-beta.2 from `main` (commit f00e51b), with `quality_preset` custom,
  `resolution` 1080p or 1440p, `bitrate_mbps` 12, `codec` h265, `frame_rate_mode` variable,
  `microphone` default, `game_detection` off. Clips saved with Alt+F8.
- **Medal:** recorder 2651.4580.1, Resolution 1080p or 1440p, Target FPS 60, Codec H.265, Encoder
  GPU, Bitrate 7 (Medal's own scale), In Memory Buffer off (it keeps the replay on disk, like
  Hermium), Multiple Audio Tracks on. Clips saved with F8.

`scripts/measure-ram.ps1` added up the memory of each app and all its programs about every
10 milliseconds, only while Valorant was running.

## Measure it yourself

1. Close every other clipping app, so only one records at a time.
2. Start the app you want to measure and set it as above (or to the settings you want to compare).
3. In PowerShell, in the Hermium folder, start the measurement and name the app and the game, the
   program names from Task Manager's Details tab without ".exe":

   ```powershell
   .\scripts\measure-ram.ps1 -App hermium -Game VALORANT-Win64-Shipping
   ```

   For Medal use `-App Medal`. Without `-Game` it counts right away, for example with no game open.
4. Play. It counts only while the game runs, stops after 5 minutes of game time (`-Seconds` to
   change it), and prints the average, the highest moment and which programs used it. It also says
   how much of the processor the app used. We have no numbers from a game for that yet.

To check Hermium against its 150 MB limit at the hardest moments (starting, saving, shrinking, the
settings window), use `.\scripts\check-ram.ps1` instead. It needs no game.

## What this means for FFmpeg

Most of Hermium's memory is FFmpeg (49 of 53 MB at 1080p), and the whole app still uses less
than a tenth of what Medal uses. Writing our own recorder to replace FFmpeg would save a part of
those 50 MB at best, for a lot of work and risk. Our suggestion is to keep FFmpeg, and to look at
smaller savings inside it after version 1.

One idea for PCs without an NVIDIA card: Windows' own H.264 encoder (`h264_mf`) can run on the
graphics card instead of the processor with `-hw_encoding 1`. That used about 41 MB in an earlier
test. Hermium doesn't use it today: its processor fallback sets `-hw_encoding 0`. It has nothing to
do with NVIDIA's encoder.
