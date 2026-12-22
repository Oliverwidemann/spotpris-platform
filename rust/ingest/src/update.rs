//! Fletning af nye priser med den eksisterende fil, og kontrol for huller.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, bail};
use chrono::{DateTime, Duration, Utc};
use spotpris_core::prices::{Price, write_prices};

/// Fletter to serier. Findes en time i begge, vinder den nye værdi.
pub fn merge(existing: &[Price], new: &[Price]) -> Vec<Price> {
    let mut by_hour = BTreeMap::new();
    for price in existing.iter().chain(new) {
        by_hour.insert(price.hour_utc, price.price_eur);
    }
    by_hour
        .into_iter()
        .map(|(hour_utc, price_eur)| Price {
            hour_utc,
            price_eur,
        })
        .collect()
}

/// Alle timer i [start, end), som ikke findes i serien. Serien skal være sorteret.
pub fn missing_hours(
    prices: &[Price],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    let mut missing = Vec::new();
    let mut hour = start;
    let mut rest = prices.iter().skip_while(|p| p.hour_utc < start).peekable();
    while hour < end {
        if rest.next_if(|p| p.hour_utc == hour).is_none() {
            missing.push(hour);
        }
        hour += Duration::hours(1);
    }
    missing
}

/// Fletter og skriver filen, men kun hvis resultatet er uden huller.
///
/// Serien skal være sammenhængende fra den tidligste af `from` og filens første time,
/// til den seneste af `required_end` og sidste time.
pub fn update_file(
    path: &Path,
    existing: &[Price],
    new: &[Price],
    from: DateTime<Utc>,
    required_end: DateTime<Utc>,
) -> Result<Vec<Price>> {
    let merged = merge(existing, new);
    let start = existing.first().map_or(from, |p| p.hour_utc.min(from));
    let end = merged.last().map_or(required_end, |p| {
        required_end.max(p.hour_utc + Duration::hours(1))
    });

    let missing = missing_hours(&merged, start, end);
    if !missing.is_empty() {
        bail!(
            "{} timer mangler (UTC): {}. {} er ikke ændret",
            missing.len(),
            list_hours(&missing),
            path.display()
        );
    }
    write_prices(path, &merged)?;
    Ok(merged)
}

/// De første timer som tekst, så en fejlmeddelelse ikke bliver tusindvis af linjer.
pub fn list_hours(hours: &[DateTime<Utc>]) -> String {
    const SHOWN: usize = 10;
    let mut text: Vec<String> = hours
        .iter()
        .take(SHOWN)
        .map(|h| h.format("%Y-%m-%d %H:%M").to_string())
        .collect();
    if hours.len() > SHOWN {
        text.push(format!("og {} mere", hours.len() - SHOWN));
    }
    text.join(", ")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use spotpris_core::prices::read_prices;

    use super::*;

    fn hour(n: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(n * 3600, 0).unwrap()
    }

    fn series(hours: &[i64], price_eur: f64) -> Vec<Price> {
        hours
            .iter()
            .map(|&n| Price {
                hour_utc: hour(n),
                price_eur,
            })
            .collect()
    }

    #[test]
    fn new_values_win_and_order_is_kept() {
        let merged = merge(&series(&[0, 1, 2], 1.0), &series(&[3, 2], 9.0));

        let values: Vec<f64> = merged.iter().map(|p| p.price_eur).collect();
        assert_eq!(values, [1.0, 1.0, 9.0, 9.0]);
    }

    #[test]
    fn finds_holes_at_the_start_middle_and_end() {
        let prices = series(&[1, 3], 1.0);
        assert_eq!(
            missing_hours(&prices, hour(0), hour(5)),
            [hour(0), hour(2), hour(4)]
        );
    }

    #[test]
    fn running_twice_gives_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("DK1.parquet");
        let new = series(&[0, 1, 2], 1.0);

        update_file(&path, &[], &new, hour(0), hour(3)).unwrap();
        let first = fs::read(&path).unwrap();
        let existing = read_prices(&path).unwrap();
        update_file(&path, &existing, &new[1..], hour(1), hour(3)).unwrap();

        assert_eq!(fs::read(&path).unwrap(), first);
    }

    #[test]
    fn a_hole_leaves_the_existing_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("DK1.parquet");
        let old = series(&[0, 1], 1.0);
        update_file(&path, &[], &old, hour(0), hour(2)).unwrap();
        let before = fs::read(&path).unwrap();

        let error = update_file(&path, &old, &series(&[3], 1.0), hour(1), hour(4));

        assert!(error.unwrap_err().to_string().contains("1 timer mangler"));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_series_that_stops_too_early_is_a_hole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("DK1.parquet");

        assert!(update_file(&path, &[], &series(&[0], 1.0), hour(0), hour(2)).is_err());
        assert!(!path.exists());
    }
}
