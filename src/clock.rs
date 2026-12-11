//! Local date/time labels for messages ("Сегодня, 13:21").
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
}
impl Local {
    fn date(self) -> (u16, u16, u16) {
        (self.year, self.month, self.day)
    }
}

/// Unix milliseconds → local wall-clock time using the Windows time zone rules.
pub fn local(unix_ms: u64) -> Option<Local> {
    // FILETIME counts 100 ns intervals since 1601-01-01 (UTC).
    let ticks = unix_ms.checked_mul(10_000)?.checked_add(116_444_736_000_000_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    Some(Local {
        year: local.wYear,
        month: local.wMonth,
        day: local.wDay,
        hour: local.wHour,
        minute: local.wMinute,
    })
}

pub fn describe(time: Local, today: Local, yesterday: Local) -> String {
    let clock = format!("{:02}:{:02}", time.hour, time.minute);
    if time.date() == today.date() {
        crate::lformat!("Сегодня, {}", "Today, {}", clock)
    } else if time.date() == yesterday.date() {
        crate::lformat!("Вчера, {}", "Yesterday, {}", clock)
    } else if crate::i18n::english() {
        format!("{:04}-{:02}-{:02}, {clock}", time.year, time.month, time.day)
    } else {
        format!("{:02}.{:02}.{:04}, {clock}", time.day, time.month, time.year)
    }
}

/// Label for a message sent at `unix_ms`; empty for old messages without a time.
pub fn message_time(unix_ms: u64) -> String {
    if unix_ms == 0 {
        return String::new();
    }
    let now = crate::model::now();
    match (local(unix_ms), local(now), local(now.saturating_sub(86_400_000))) {
        (Some(time), Some(today), Some(yesterday)) => describe(time, today, yesterday),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(year: u16, month: u16, day: u16, hour: u16, minute: u16) -> Local {
        Local { year, month, day, hour, minute }
    }
    #[test]
    fn labels_today_yesterday_and_older_dates() {
        let today = at(2026, 12, 11, 15, 0);
        let yesterday = at(2026, 12, 10, 15, 0);
        assert_eq!(describe(at(2026, 12, 11, 9, 5), today, yesterday), "Сегодня, 09:05");
        assert_eq!(describe(at(2026, 12, 10, 23, 59), today, yesterday), "Вчера, 23:59");
        assert_eq!(describe(at(2026, 1, 2, 7, 30), today, yesterday), "02.01.2026, 07:30");
    }
    #[test]
    fn converts_unix_time_and_skips_messages_without_time() {
        let t = local(1_796_987_510_855).unwrap();
        assert_eq!(t.year, 2026);
        assert_eq!(t.month, 12);
        assert!((10..=11).contains(&t.day));
        assert_eq!(message_time(0), "");
        assert!(!message_time(crate::model::now()).is_empty());
    }
}
