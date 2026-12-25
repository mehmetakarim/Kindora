//! Haftalık süre çizelgesi (P1.F, ADR-0017).
//!
//! Her gün için isteğe bağlı iki kural: günlük limit ve izinli saat
//! aralıkları. Kural yoksa politikanın genel `daily_limit_secs` değeri geçerli
//! olur ve saat kısıtı yoktur.
//!
//! - Aralıklar yerel duvar saatiyle `[başlangıç, bitiş)` dakikalarıdır
//!   (0…1440); sıralı, çakışmasız, günde en çok
//!   [`MAX_ALLOWED_WINDOWS_PER_DAY`]. Gece yarısını aşan aralık iki güne
//!   bölünerek yazılır.
//! - `windows = Some(boş)`: o gün izinli saat yok.
//! - Yapı sabit boyutludur (`Copy`): bozuk veri en çok 7 × 4 aralık taşır.

use crate::calendar::LocalDate;
use ipc_protocol::{DayKind, MAX_ALLOWED_WINDOWS_PER_DAY, MINUTES_PER_DAY};

pub const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// 0 = Pazartesi … 6 = Pazar. 1970-01-01 Perşembedir.
pub fn weekday_index(day: LocalDate) -> usize {
    (day.to_days() + 3).rem_euclid(7) as usize
}

pub fn day_kind(weekday: usize) -> DayKind {
    if weekday >= 5 {
        DayKind::Weekend
    } else {
        DayKind::Weekday
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Windows {
    len: u8,
    items: [(u16, u16); MAX_ALLOWED_WINDOWS_PER_DAY],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleError {
    TooManyWindows,
    BadWindow,
    Overlap,
    BadTime,
    UnknownDay,
}

impl std::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ScheduleError::TooManyWindows => "too many allowed windows for a day",
            ScheduleError::BadWindow => "window must satisfy start < end <= 24:00",
            ScheduleError::Overlap => "windows must be sorted and must not overlap",
            ScheduleError::BadTime => "time must be HH:MM",
            ScheduleError::UnknownDay => "unknown day name",
        })
    }
}

impl Windows {
    pub const EMPTY: Windows = Windows {
        len: 0,
        items: [(0, 0); MAX_ALLOWED_WINDOWS_PER_DAY],
    };

    pub fn new(pairs: &[(u16, u16)]) -> Result<Self, ScheduleError> {
        if pairs.len() > MAX_ALLOWED_WINDOWS_PER_DAY {
            return Err(ScheduleError::TooManyWindows);
        }
        let mut w = Windows::EMPTY;
        let mut prev_end = 0u16;
        for (i, &(a, b)) in pairs.iter().enumerate() {
            if a >= b || b > MINUTES_PER_DAY {
                return Err(ScheduleError::BadWindow);
            }
            if i > 0 && a < prev_end {
                return Err(ScheduleError::Overlap);
            }
            prev_end = b;
            w.items[i] = (a, b);
        }
        w.len = pairs.len() as u8;
        Ok(w)
    }

    pub fn as_slice(&self) -> &[(u16, u16)] {
        &self.items[..usize::from(self.len)]
    }

    /// `second` (0…86399) anını içeren aralığın bitiş dakikası.
    pub fn containing(&self, second: u32) -> Option<u16> {
        self.as_slice()
            .iter()
            .find(|(a, b)| second >= u32::from(*a) * 60 && second < u32::from(*b) * 60)
            .map(|(_, b)| *b)
    }

    /// `second` anından sonra başlayan ilk aralığın başlangıç dakikası.
    pub fn next_start_after(&self, second: u32) -> Option<u16> {
        self.as_slice()
            .iter()
            .map(|(a, _)| *a)
            .find(|a| u32::from(*a) * 60 > second)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DayRule {
    /// `None`: politikanın genel günlük limiti.
    pub limit_secs: Option<u32>,
    /// `None`: saat kısıtı yok.
    pub windows: Option<Windows>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WeekSchedule {
    /// 0 = Pazartesi … 6 = Pazar.
    pub days: [DayRule; 7],
}

impl WeekSchedule {
    pub const NONE: WeekSchedule = WeekSchedule {
        days: [DayRule {
            limit_secs: None,
            windows: None,
        }; 7],
    };

    pub fn is_none(&self) -> bool {
        *self == WeekSchedule::NONE
    }

    pub fn rule_for(&self, day: LocalDate) -> &DayRule {
        &self.days[weekday_index(day)]
    }

    /// Kanonik JSON parçası (7 günlük dizi; alan sırası sabit).
    pub fn canonical_json(&self) -> String {
        let days: Vec<String> = self
            .days
            .iter()
            .map(|d| {
                let limit = d
                    .limit_secs
                    .map_or_else(|| "null".to_owned(), |l| l.to_string());
                let windows = d.windows.map_or_else(
                    || "null".to_owned(),
                    |w| {
                        let items: Vec<String> = w
                            .as_slice()
                            .iter()
                            .map(|(a, b)| format!("[{a},{b}]"))
                            .collect();
                        format!("[{}]", items.join(","))
                    },
                );
                format!("{{\"limit_secs\":{limit},\"windows\":{windows}}}")
            })
            .collect();
        format!("[{}]", days.join(","))
    }
}

/// `HH:MM` → dakika. `24:00` yalnız bitiş olarak anlamlıdır (1440).
pub fn parse_hhmm(s: &str) -> Result<u16, ScheduleError> {
    let b = s.as_bytes();
    let ok = b.len() == 5 && b[2] == b':' && [0, 1, 3, 4].iter().all(|i| b[*i].is_ascii_digit());
    if !ok {
        return Err(ScheduleError::BadTime);
    }
    let h: u16 = s[0..2].parse().map_err(|_| ScheduleError::BadTime)?;
    let m: u16 = s[3..5].parse().map_err(|_| ScheduleError::BadTime)?;
    if m > 59 || h > 24 || (h == 24 && m != 0) {
        return Err(ScheduleError::BadTime);
    }
    Ok(h * 60 + m)
}

pub fn parse_windows(pairs: &[[String; 2]]) -> Result<Windows, ScheduleError> {
    if pairs.len() > MAX_ALLOWED_WINDOWS_PER_DAY {
        return Err(ScheduleError::TooManyWindows);
    }
    let mut v = Vec::with_capacity(pairs.len());
    for [a, b] in pairs {
        v.push((parse_hhmm(a)?, parse_hhmm(b)?));
    }
    Windows::new(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> LocalDate {
        LocalDate::parse(s).unwrap()
    }

    #[test]
    fn weekdays_are_computed_from_the_calendar_date() {
        assert_eq!(weekday_index(d("1970-01-01")), 3); // Perşembe
        assert_eq!(weekday_index(d("2026-12-25")), 4); // Cuma
        assert_eq!(weekday_index(d("2026-12-26")), 5); // Cumartesi
        assert_eq!(weekday_index(d("2026-12-27")), 6); // Pazar
        assert_eq!(weekday_index(d("2026-12-28")), 0); // Pazartesi
        assert_eq!(weekday_index(d("2024-02-29")), 3); // artık yıl, Perşembe
        assert_eq!(day_kind(4), DayKind::Weekday);
        assert_eq!(day_kind(5), DayKind::Weekend);
        assert_eq!(day_kind(6), DayKind::Weekend);
    }

    #[test]
    fn times_and_windows_are_validated() {
        assert_eq!(parse_hhmm("00:00"), Ok(0));
        assert_eq!(parse_hhmm("07:30"), Ok(450));
        assert_eq!(parse_hhmm("24:00"), Ok(1440));
        for bad in [
            "24:01", "25:00", "7:30", "07:60", "0730", "ab:cd", "", "07:3",
        ] {
            assert_eq!(parse_hhmm(bad), Err(ScheduleError::BadTime), "{bad}");
        }
        assert!(Windows::new(&[(420, 480), (480, 1260)]).is_ok());
        assert_eq!(Windows::new(&[(480, 480)]), Err(ScheduleError::BadWindow));
        assert_eq!(Windows::new(&[(480, 1441)]), Err(ScheduleError::BadWindow));
        assert_eq!(
            Windows::new(&[(600, 700), (650, 800)]),
            Err(ScheduleError::Overlap)
        );
        assert_eq!(
            Windows::new(&[(600, 700), (100, 200)]),
            Err(ScheduleError::Overlap)
        );
        assert_eq!(
            Windows::new(&[(0, 1), (2, 3), (4, 5), (6, 7), (8, 9)]),
            Err(ScheduleError::TooManyWindows)
        );
    }

    #[test]
    fn window_lookup_uses_half_open_ranges() {
        let w = Windows::new(&[(420, 480), (960, 1260)]).unwrap();
        assert_eq!(w.containing(420 * 60 - 1), None);
        assert_eq!(w.containing(420 * 60), Some(480));
        assert_eq!(w.containing(480 * 60 - 1), Some(480));
        assert_eq!(w.containing(480 * 60), None);
        assert_eq!(w.next_start_after(0), Some(420));
        assert_eq!(w.next_start_after(420 * 60), Some(960));
        assert_eq!(w.next_start_after(960 * 60), None);
        assert_eq!(Windows::EMPTY.containing(0), None);
        assert_eq!(Windows::EMPTY.next_start_after(0), None);
    }

    #[test]
    fn canonical_json_is_stable() {
        let mut s = WeekSchedule::NONE;
        assert!(s.is_none());
        s.days[0].limit_secs = Some(3600);
        s.days[5].windows = Some(Windows::new(&[(540, 1320)]).unwrap());
        s.days[6].windows = Some(Windows::EMPTY);
        assert!(!s.is_none());
        assert_eq!(
            s.canonical_json(),
            "[{\"limit_secs\":3600,\"windows\":null},{\"limit_secs\":null,\"windows\":null},{\"limit_secs\":null,\"windows\":null},{\"limit_secs\":null,\"windows\":null},{\"limit_secs\":null,\"windows\":null},{\"limit_secs\":null,\"windows\":[[540,1320]]},{\"limit_secs\":null,\"windows\":[]}]"
        );
    }
}
