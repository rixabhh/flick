//! Local-date helpers.
//!
//! The app only needs calendar days (for analytics), so this keeps a tiny
//! civil-date implementation instead of pulling in a date crate. Day numbers
//! are days since 1970-01-01, using Howard Hinnant's algorithms.

#[cfg(windows)]
use windows_sys::Win32::Foundation::SYSTEMTIME;
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

#[cfg(windows)]
fn local_parts() -> (i32, u32, u32, u32, u32, u32) {
    let mut st = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    unsafe { GetLocalTime(&mut st) };
    (
        st.wYear as i32,
        st.wMonth.max(1) as u32,
        st.wDay.max(1) as u32,
        st.wHour as u32,
        st.wMinute as u32,
        st.wSecond as u32,
    )
}

#[cfg(unix)]
fn local_parts() -> (i32, u32, u32, u32, u32, u32) {
    unsafe {
        let mut timestamp: libc::time_t = 0;
        libc::time(&mut timestamp);
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&timestamp, &mut local).is_null() {
            return (1970, 1, 1, 0, 0, 0);
        }
        (
            local.tm_year + 1900,
            (local.tm_mon + 1).clamp(1, 12) as u32,
            local.tm_mday.clamp(1, 31) as u32,
            local.tm_hour.clamp(0, 23) as u32,
            local.tm_min.clamp(0, 59) as u32,
            local.tm_sec.clamp(0, 60) as u32,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl LocalDate {
    pub fn today() -> Self {
        let (year, month, day, _, _, _) = local_parts();
        Self { year, month, day }
    }

    pub fn from_days(days: i64) -> Self {
        let (year, month, day) = civil_from_days(days);
        Self { year, month, day }
    }

    pub fn to_days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    pub fn add_days(self, n: i64) -> Self {
        Self::from_days(self.to_days() + n)
    }

    /// 0 = Sunday, 1 = Monday, ... 6 = Saturday.
    pub fn weekday_sun0(self) -> u32 {
        // 1970-01-01 (day 0) was a Thursday, not a Sunday.
        (((self.to_days() + 4) % 7 + 7) % 7) as u32
    }

    /// 0 = Monday, ... 6 = Sunday.
    pub fn weekday_mon0(self) -> u32 {
        (self.weekday_sun0() + 6) % 7
    }

    pub fn weekday_short(self) -> &'static str {
        const NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        NAMES[self.weekday_sun0() as usize]
    }

    pub fn weekday_long(self) -> &'static str {
        const NAMES: [&str; 7] = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        NAMES[self.weekday_sun0() as usize]
    }

    pub fn month_name(self) -> &'static str {
        const NAMES: [&str; 12] = [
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
        NAMES[(self.month.clamp(1, 12) - 1) as usize]
    }

    pub fn month_short(self) -> &'static str {
        const NAMES: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        NAMES[(self.month.clamp(1, 12) - 1) as usize]
    }

    /// `YYYY-MM-DD`, the key used in analytics.json.
    pub fn key(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `YYYY-MM`, the key used for monthly aggregates.
    pub fn month_key(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    pub fn pretty(self) -> String {
        format!(
            "{}, {} {}, {}",
            self.weekday_long(),
            self.month_name(),
            self.day,
            self.year
        )
    }

    pub fn short(self) -> String {
        format!("{} {}", self.weekday_short(), self.day)
    }

    pub fn month_label(self) -> String {
        format!("{} {}", self.month_name(), self.year)
    }

    pub fn parse_key(s: &str) -> Option<Self> {
        let mut parts = s.split('-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self { year, month, day })
    }
}

pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - i64::from(month <= 2);
    let m = month as i64;
    let d = day as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (m + if m > 2 { -3 } else { 9 }) as i64;
    let doy = (153 * mp + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146097 + doe - 719468
}

pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = mp + if mp < 10 { 3 } else { -9 }; // [1, 12]
    ((y + i64::from(m <= 2)) as i32, m as u32, d as u32)
}

/// A compact human string for logs: `14:03:22`.
pub fn now_clock() -> String {
    let (_, _, _, hour, minute, second) = local_parts();
    format!("{hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_days() {
        for d in [-1000, 0, 1, 20_000, 23_000] {
            let date = LocalDate::from_days(d);
            assert_eq!(date.to_days(), d);
        }
    }

    #[test]
    fn known_dates() {
        let epoch = LocalDate::from_days(0);
        assert_eq!((epoch.year, epoch.month, epoch.day), (1970, 1, 1));
        assert_eq!(epoch.weekday_short(), "Thu");
    }
}
