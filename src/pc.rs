//! What a bug report needs to know about your PC: Windows, the graphics cards, the screens and FFmpeg.
//!
//! Only things that say nothing about you. It goes to your clipboard and nowhere else.

use crate::registry::{self, Root};
use crate::{ffmpeg, screens};

/// Where Windows keeps what it knows about itself.
const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
/// Windows 11 still calls itself Windows 10 in there. This is its first build.
const FIRST_WINDOWS_11: u32 = 22_000;

/// The text for a bug report. It starts FFmpeg for a moment, to ask for its version.
pub fn details() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let screens = screens::labels().join(", ");
    let fastest = screens::fastest();
    [
        format!("Hermium {version}"),
        windows(),
        format!("Graphics: {}", or_unknown(graphics_cards().join(", "))),
        format!(
            "Screens: {}, the fastest at {fastest} Hz",
            or_unknown(screens)
        ),
        format!("FFmpeg: {}", or_unknown(ffmpeg_version())),
    ]
    .join("\r\n")
}

fn or_unknown(text: String) -> String {
    if text.is_empty() {
        "unknown".to_string()
    } else {
        text
    }
}

/// Something like `Windows 11 Professional 25H2, build 26200`. The edition matters, because the N
/// editions have no video and sound of their own.
fn windows() -> String {
    let read = |name| {
        let text = registry::read_text(Root::Pc, WINDOWS, name);
        or_unknown(text.ok().flatten().unwrap_or_default())
    };
    let build = read("CurrentBuildNumber");
    let is_11 = build
        .parse()
        .is_ok_and(|build: u32| build >= FIRST_WINDOWS_11);
    let name = if is_11 { "Windows 11" } else { "Windows 10" };
    let (edition, version) = (read("EditionID"), read("DisplayVersion"));
    format!("{name} {edition} {version}, build {build}")
}

/// Every graphics card with its driver, like `NVIDIA GeForce RTX 4070 (driver 581.29)`.
fn graphics_cards() -> Vec<String> {
    let mut cards = Vec::new();
    for device in (0..).map_while(screens::display) {
        let name = registry::text(&device.DeviceString);
        let key = registry::text(&device.DeviceKey);
        let driver = key
            .strip_prefix(r"\Registry\Machine\")
            .and_then(|key| registry::read_text(Root::Pc, key, "DriverVersion").ok()?);
        let card = match driver {
            Some(driver) => format!("{name} (driver {})", driver_version(&name, &driver)),
            None => name,
        };
        // A card is in the list once for each screen you can connect.
        if !cards.contains(&card) {
            cards.push(card);
        }
    }
    cards
}

/// The version people know. For NVIDIA that is in the last five digits: 32.0.15.8129 is 581.29.
fn driver_version(card: &str, driver: &str) -> String {
    let digits: String = driver.chars().filter(char::is_ascii_digit).collect();
    let known = digits
        .len()
        .checked_sub(5)
        .filter(|_| card.starts_with("NVIDIA"));
    known.map_or_else(
        || driver.to_string(),
        |at| format!("{}.{}", &digits[at..at + 3], &digits[at + 3..]),
    )
}

/// The version from the first line FFmpeg prints, or nothing if there is no FFmpeg.
fn ffmpeg_version() -> String {
    let output = ffmpeg::command().arg("-version").output();
    let text = output.map_or_else(|_| Vec::new(), |output| output.stdout);
    first_version(&String::from_utf8_lossy(&text)).to_string()
}

fn first_version(text: &str) -> &str {
    let after = text.strip_prefix("ffmpeg version ").unwrap_or_default();
    after.split_whitespace().next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_something_about_every_part() {
        let text = details();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(lines[0].starts_with("Hermium 0."), "{text}");
        assert!(lines[1].starts_with("Windows 1"), "{text}");
        assert!(!lines[1].contains("unknown"), "{text}");
    }

    #[test]
    fn nvidia_drivers_have_the_version_people_know() {
        let nvidia = "NVIDIA GeForce RTX 4070";
        assert_eq!(driver_version(nvidia, "32.0.15.8129"), "581.29");
        assert_eq!(driver_version(nvidia, "1.2"), "1.2");
        let amd = "AMD Radeon(TM) Graphics";
        assert_eq!(driver_version(amd, "32.0.11024.2"), "32.0.11024.2");
    }

    #[test]
    fn finds_the_version_of_ffmpeg() {
        let text = "ffmpeg version n9.1-70-g8012bd6348 Copyright (c) 2000-2026\r\nbuilt with gcc";
        assert_eq!(first_version(text), "n9.1-70-g8012bd6348");
        assert_eq!(first_version(""), "");
    }
}
