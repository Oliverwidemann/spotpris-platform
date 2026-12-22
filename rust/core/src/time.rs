//! Dansk tid. Alt gemmes i UTC, men datoer (døgn) regnes i Europe/Copenhagen.

use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, TimeZone, Timelike, Utc};
use chrono_tz::Europe::Copenhagen;

/// UTC-tidspunktet, hvor en dansk dato begynder (kl. 00:00 dansk tid).
pub fn local_midnight_utc(date: NaiveDate) -> DateTime<Utc> {
    let midnight = date.and_time(NaiveTime::MIN);
    // Siden 1980 skifter uret kl. 02-03, så midnat findes præcis én gang. Under 2. verdenskrig
    // skete det også ved midnat: så begynder døgnet ved den første time, der findes.
    let local = Copenhagen
        .from_local_datetime(&midnight)
        .earliest()
        .or_else(|| {
            Copenhagen
                .from_local_datetime(&(midnight + TimeDelta::hours(1)))
                .earliest()
        })
        .expect("enten kl. 00 eller kl. 01 findes i Europe/Copenhagen");
    local.with_timezone(&Utc)
}

/// Den danske dato, som et UTC-tidspunkt falder på.
pub fn local_date(time: DateTime<Utc>) -> NaiveDate {
    time.with_timezone(&Copenhagen).date_naive()
}

/// Klokketimen (0-23) i Danmark.
pub fn local_hour(time: DateTime<Utc>) -> u32 {
    time.with_timezone(&Copenhagen).hour()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hours_in_day(year: i32, month: u32, day: u32) -> i64 {
        let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let next = date.succ_opt().unwrap();
        (local_midnight_utc(next) - local_midnight_utc(date)).num_hours()
    }

    #[test]
    fn summer_and_winter_time_change_the_length_of_the_day() {
        assert_eq!(hours_in_day(2026, 3, 29), 23);
        assert_eq!(hours_in_day(2026, 10, 25), 25);
        assert_eq!(hours_in_day(2026, 6, 1), 24);
    }

    #[test]
    fn midnight_is_offset_from_utc() {
        let winter = local_midnight_utc(NaiveDate::from_ymd_opt(2019, 1, 1).unwrap());
        assert_eq!(winter.to_rfc3339(), "2018-12-31T23:00:00+00:00");
        let summer = local_midnight_utc(NaiveDate::from_ymd_opt(2025, 10, 1).unwrap());
        assert_eq!(summer.to_rfc3339(), "2025-09-30T22:00:00+00:00");
        assert_eq!(
            local_date(summer),
            NaiveDate::from_ymd_opt(2025, 10, 1).unwrap()
        );
    }
}
