//! Bikram Sambat (BS) <-> Gregorian (AD) calendar engine.
//!
//! BS month lengths are irregular (29-32 days) and follow no formula, so this
//! engine is purely table-driven over an embedded, verified dataset
//! (see `calendar_data.rs`). Supported range:
//!   BS 1975-01-01 ..= 2100-12-30  ==  AD 1918-04-13 ..= 2044-04-12
//! Anything outside returns `CalError::OutOfRange` — never a guessed date.
//!
//! Canonical storage rule for the whole app: instants are stored as UTC
//! milliseconds; *civil dates* are stored as AD (year, month, day) plus the
//! user's original input system (`entered_as`) so recurring BS events keep
//! their BS day-of-month. All-day events are stored as civil dates, never as
//! UTC timestamps, so they cannot drift across timezones.

use crate::calendar_data::{BS_MONTH_DAYS, MAX_BS_YEAR, MIN_BS_YEAR};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BsDate {
    pub year: i32,
    pub month: u32, // 1..=12
    pub day: u32,   // 1..=days_in_month
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AdDate {
    pub year: i32,
    pub month: u32, // 1..=12
    pub day: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalError {
    OutOfRange,
    InvalidBsDate,
    InvalidAdDate,
}

/// Epoch anchor: BS 1975-01-01 == AD 1918-04-13 (a Saturday).
const EPOCH_AD: AdDate = AdDate { year: 1918, month: 4, day: 13 };

pub const BS_MONTHS_EN: [&str; 12] = [
    "Baisakh", "Jestha", "Ashadh", "Shrawan", "Bhadra", "Ashwin",
    "Kartik", "Mangsir", "Poush", "Magh", "Falgun", "Chaitra",
];
pub const BS_MONTHS_NE: [&str; 12] = [
    "बैशाख", "जेठ", "असार", "साउन", "भदौ", "असोज",
    "कात्तिक", "मंसिर", "पुस", "माघ", "फागुन", "चैत",
];
pub const WEEKDAYS_EN: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];
pub const WEEKDAYS_NE: [&str; 7] = [
    "आइतबार", "सोमबार", "मङ्गलबार", "बुधबार", "बिहीबार", "शुक्रबार", "शनिबार",
];

pub fn days_in_bs_month(year: i32, month: u32) -> Result<u32, CalError> {
    if !(MIN_BS_YEAR..=MAX_BS_YEAR).contains(&year) || !(1..=12).contains(&month) {
        return Err(CalError::OutOfRange);
    }
    Ok(BS_MONTH_DAYS[(year - MIN_BS_YEAR) as usize][(month - 1) as usize] as u32)
}

pub fn days_in_bs_year(year: i32) -> Result<u32, CalError> {
    let mut total = 0;
    for m in 1..=12 {
        total += days_in_bs_month(year, m)?;
    }
    Ok(total)
}

fn is_ad_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_ad_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_ad_leap(y) { 29 } else { 28 },
        _ => 0,
    }
}

/// Days since AD 0001-01-01 (proleptic Gregorian), for a *valid* AD date.
fn ad_to_ordinal(d: AdDate) -> i64 {
    let y = (d.year - 1) as i64;
    let mut days = y * 365 + y / 4 - y / 100 + y / 400;
    for m in 1..d.month {
        days += days_in_ad_month(d.year, m) as i64;
    }
    days + (d.day as i64 - 1)
}

fn ad_from_ordinal(mut n: i64) -> AdDate {
    // Civil-from-days algorithm (Howard Hinnant), shifted to our ordinal base.
    // Convert ordinal (days since 0001-01-01) to days since 1970-01-01 first:
    let unix = n - 719_162; // ordinal of 1970-01-01
    let z = unix + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y } as i32;
    n = n; // silence: ordinal fully consumed above
    AdDate { year, month, day }
}

/// Days since BS 1975-01-01 for a *valid* BS date.
fn bs_to_day_index(d: BsDate) -> Result<i64, CalError> {
    if d.month < 1 || d.month > 12 || d.day < 1 || d.day > days_in_bs_month(d.year, d.month)? {
        return Err(CalError::InvalidBsDate);
    }
    let mut idx: i64 = 0;
    for y in MIN_BS_YEAR..d.year {
        idx += days_in_bs_year(y)? as i64;
    }
    for m in 1..d.month {
        idx += days_in_bs_month(d.year, m)? as i64;
    }
    Ok(idx + (d.day as i64 - 1))
}

fn bs_from_day_index(mut idx: i64) -> Result<BsDate, CalError> {
    if idx < 0 {
        return Err(CalError::OutOfRange);
    }
    let mut year = MIN_BS_YEAR;
    loop {
        let yd = days_in_bs_year(year)? as i64;
        if idx < yd {
            break;
        }
        idx -= yd;
        year += 1;
        if year > MAX_BS_YEAR {
            return Err(CalError::OutOfRange);
        }
    }
    let mut month = 1;
    loop {
        let md = days_in_bs_month(year, month)? as i64;
        if idx < md {
            break;
        }
        idx -= md;
        month += 1;
    }
    Ok(BsDate { year, month, day: (idx + 1) as u32 })
}

pub fn bs_to_ad(d: BsDate) -> Result<AdDate, CalError> {
    let idx = bs_to_day_index(d)?;
    Ok(ad_from_ordinal(ad_to_ordinal(EPOCH_AD) + idx))
}

pub fn ad_to_bs(d: AdDate) -> Result<BsDate, CalError> {
    if d.month < 1 || d.month > 12 || d.day < 1 || d.day > days_in_ad_month(d.year, d.month) {
        return Err(CalError::InvalidAdDate);
    }
    let idx = ad_to_ordinal(d) - ad_to_ordinal(EPOCH_AD);
    bs_from_day_index(idx)
}

/// Weekday: 0 = Sunday .. 6 = Saturday.
pub fn bs_weekday(d: BsDate) -> Result<u32, CalError> {
    // Epoch BS 1975-01-01 (AD 1918-04-13) was a Saturday (6).
    let idx = bs_to_day_index(d)?;
    Ok(((6 + idx) % 7) as u32)
}

pub fn ad_weekday(d: AdDate) -> u32 {
    // Ordinal 0 == AD 0001-01-01 == Monday (1). Shift so 0 = Sunday.
    (((ad_to_ordinal(d) % 7) + 1) % 7) as u32
}

const NE_DIGITS: [char; 10] = ['०', '१', '२', '३', '४', '५', '६', '७', '८', '९'];

pub fn to_nepali_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c.to_digit(10) {
            Some(n) => NE_DIGITS[n as usize],
            None => c,
        })
        .collect()
}

/// "२०८३ मंसिर ४" style long Nepali format.
pub fn format_bs_ne(d: BsDate) -> String {
    to_nepali_digits(&format!("{} {} {}", d.year, BS_MONTHS_NE[(d.month - 1) as usize], d.day))
}

/// "4 Mangsir 2083" style English format.
pub fn format_bs_en(d: BsDate) -> String {
    format!("{} {} {}", d.day, BS_MONTHS_EN[(d.month - 1) as usize], d.year)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bs(y: i32, m: u32, d: u32) -> BsDate { BsDate { year: y, month: m, day: d } }
    fn ad(y: i32, m: u32, d: u32) -> AdDate { AdDate { year: y, month: m, day: d } }

    #[test]
    fn golden_dates_from_independent_sources() {
        // nepdate crate docs: BS 2081-04-15 == AD 2024-07-30 (Tuesday)
        assert_eq!(bs_to_ad(bs(2081, 4, 15)).unwrap(), ad(2024, 7, 30));
        assert_eq!(ad_to_bs(ad(2024, 7, 30)).unwrap(), bs(2081, 4, 15));
        assert_eq!(bs_weekday(bs(2081, 4, 15)).unwrap(), 2); // Tuesday
        // adtobs crate docs: BS 2080-08-13 == AD 2023-11-29
        assert_eq!(bs_to_ad(bs(2080, 8, 13)).unwrap(), ad(2023, 11, 29));
        assert_eq!(ad_to_bs(ad(2023, 11, 29)).unwrap(), bs(2080, 8, 13));
        // @inicrea/bikram-sambat-core README: AD 2026-08-20 == BS 2083-05-04
        assert_eq!(ad_to_bs(ad(2026, 8, 20)).unwrap(), bs(2083, 5, 4));
        // Epoch anchor and range edges
        assert_eq!(bs_to_ad(bs(1975, 1, 1)).unwrap(), ad(1918, 4, 13));
        assert_eq!(ad_to_bs(ad(1918, 4, 13)).unwrap(), bs(1975, 1, 1));
        assert_eq!(bs_to_ad(bs(2100, 12, 30)).unwrap(), ad(2044, 4, 12));
    }

    #[test]
    fn month_and_year_boundaries() {
        // Last day of BS 2083 (365-day year) rolls to BS 2084-01-01
        let last = bs(2083, 12, days_in_bs_month(2083, 12).unwrap());
        let next_ad = bs_to_ad(bs(2084, 1, 1)).unwrap();
        assert_eq!(ad_to_bs(next_ad).unwrap(), bs(2084, 1, 1));
        assert_eq!(bs_to_day_index(next_ad_bs(next_ad)).unwrap(), bs_to_day_index(last).unwrap() + 1);
        // AD leap day: 2024-02-29 exists in BS
        let leap = ad_to_bs(ad(2024, 2, 29)).unwrap();
        assert_eq!(bs_to_ad(leap).unwrap(), ad(2024, 2, 29));
    }

    fn next_ad_bs(d: AdDate) -> BsDate { ad_to_bs(d).unwrap() }

    #[test]
    fn full_range_round_trip() {
        // Every BS day in the supported range must round-trip exactly.
        let mut idx = 0i64;
        loop {
            match bs_from_day_index(idx) {
                Ok(b) => {
                    let a = bs_to_ad(b).unwrap();
                    assert_eq!(ad_to_bs(a).unwrap(), b, "round-trip failed at {b:?}");
                    assert_eq!(bs_weekday(b).unwrap(), ad_weekday(a));
                    idx += 1;
                }
                Err(_) => break,
            }
        }
        assert_eq!(idx, 46_022, "dataset must cover exactly 46,022 days");
    }

    #[test]
    fn out_of_range_and_invalid_are_errors_not_guesses() {
        assert_eq!(ad_to_bs(ad(1918, 4, 12)), Err(CalError::OutOfRange));
        assert_eq!(ad_to_bs(ad(2044, 4, 13)), Err(CalError::OutOfRange));
        assert_eq!(bs_to_ad(bs(2081, 9, 30)), Err(CalError::InvalidBsDate)); // Poush 2081 has 29 days
        assert_eq!(ad_to_bs(ad(2023, 2, 29)), Err(CalError::InvalidAdDate)); // 2023 not leap
    }

    #[test]
    fn nepali_formatting() {
        assert_eq!(format_bs_ne(bs(2083, 8, 4)), "२०८३ मंसिर ४");
        assert_eq!(format_bs_en(bs(2083, 8, 4)), "4 Mangsir 2083");
        assert_eq!(to_nepali_digits("2083-08-04"), "२०८३-०८-०४");
    }
}
