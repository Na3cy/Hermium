//! On which day and at what time a clip was saved, by the clock of this PC.

// Talking to Windows directly needs `unsafe` Rust: the compiler cannot check
// code outside Rust, so we promise it is used correctly. It is kept to this file.
#![allow(unsafe_code)]

use std::ptr::null;
use std::time::SystemTime;
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};

/// Windows counts time in steps of 100 nanoseconds. So many are in a day.
const DAY: u64 = 24 * 60 * 60 * 10_000_000;
/// Windows starts counting in 1601 and Rust in 1970. So many steps are in between.
const FROM_1601_TO_1970: u64 = 116_444_736_000_000_000;

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A day and a time on the clock of this PC.
#[derive(Clone, Copy)]
pub struct Moment {
    /// How many days it is after the first day of 1601. The day after has the next number.
    pub day: u64,
    date: SYSTEMTIME,
}

impl Moment {
    /// What the clock showed at this `time`. `None` for a time that Windows can't work with.
    pub fn new(time: SystemTime) -> Option<Moment> {
        let since_1970 = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        let steps = u64::try_from(since_1970.as_nanos() / 100).ok()?;
        let world = split(steps.checked_add(FROM_1601_TO_1970)?);
        let (mut world_date, mut date) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        // SAFETY: all of them live until the calls return. Null means the time zone of this PC.
        // Windows uses the rules for summer time from that day, not from today.
        let known = unsafe {
            FileTimeToSystemTime(&raw const world, &raw mut world_date) != 0
                && SystemTimeToTzSpecificLocalTime(null(), &raw const world_date, &raw mut date)
                    != 0
        };
        known.then(|| Moment::from_date(date)).flatten()
    }

    fn from_date(date: SYSTEMTIME) -> Option<Moment> {
        let mut steps = FILETIME::default();
        // SAFETY: both live until the call returns.
        let known = unsafe { SystemTimeToFileTime(&raw const date, &raw mut steps) };
        let steps = u64::from(steps.dwHighDateTime) << 32 | u64::from(steps.dwLowDateTime);
        (known != 0).then_some(Moment {
            day: steps / DAY,
            date,
        })
    }

    /// The day in words: `Today`, `Yesterday` or `Sunday, December 27`. Another year is named too.
    pub fn day_name(&self, today: &Moment) -> String {
        if self.day == today.day {
            return "Today".to_string();
        }
        if self.day + 1 == today.day {
            return "Yesterday".to_string();
        }
        let date = &self.date;
        let weekday = WEEKDAYS[usize::from(date.wDayOfWeek) % 7];
        let month = MONTHS[usize::from(date.wMonth.saturating_sub(1)) % 12];
        let name = format!("{weekday}, {month} {}", date.wDay);
        if date.wYear == today.date.wYear {
            name
        } else {
            format!("{name}, {}", date.wYear)
        }
    }

    /// The time on the clock, like `20:41`.
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.date.wHour, self.date.wMinute)
    }
}

/// Windows keeps this big number in two halves.
fn split(steps: u64) -> FILETIME {
    let half = |number: u64| u32::try_from(number & u64::from(u32::MAX)).unwrap_or(0);
    FILETIME {
        dwLowDateTime: half(steps),
        dwHighDateTime: half(steps >> 32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn moment(year: u16, month: u16, day: u16, hour: u16) -> Moment {
        let mut date = SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDay: day,
            wHour: hour,
            wMinute: 5,
            ..Default::default()
        };
        let mut steps = FILETIME::default();
        // SAFETY: both live until the calls return. The way back also fills in the weekday.
        unsafe {
            assert_ne!(SystemTimeToFileTime(&raw const date, &raw mut steps), 0);
            assert_ne!(FileTimeToSystemTime(&raw const steps, &raw mut date), 0);
        }
        Moment::from_date(date).unwrap()
    }

    #[test]
    fn days_have_easy_names() {
        let today = moment(2027, 1, 1, 0);
        assert_eq!(moment(2027, 1, 1, 23).day_name(&today), "Today");
        assert_eq!(moment(2026, 12, 31, 23).day_name(&today), "Yesterday");
        let earlier = moment(2026, 12, 27, 9);
        assert_eq!(earlier.day_name(&today), "Sunday, December 27, 2026");
        let same_year = moment(2026, 12, 30, 1);
        assert_eq!(earlier.day_name(&same_year), "Sunday, December 27");
        assert_eq!(earlier.clock(), "09:05");
    }

    #[test]
    fn follows_the_clock_of_this_pc() {
        let now = SystemTime::now();
        let clock = crate::log::now_for_file_name(); // like `2026-12-20 17-05-09`
        let moment = Moment::new(now).unwrap();
        // A minute may start between the two lines above.
        let next = Moment::new(now + Duration::from_secs(2)).unwrap();
        let expected = clock[11..16].replace('-', ":");
        assert!([moment.clock(), next.clock()].contains(&expected));
        assert!(clock.starts_with(&moment.date.wYear.to_string()) || moment.day != next.day);
        // 24 hours are always the next day, except when the clocks change.
        let later = Moment::new(now + Duration::from_hours(48)).unwrap();
        assert!((1..=3).contains(&(later.day - moment.day)));
    }
}
