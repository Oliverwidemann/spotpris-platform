//! Fletning af nye priser med den eksisterende fil, kontrol for huller og fillåsen.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use spotpris_core::prices::{Price, atomic_write, write_prices};

/// Låser et prisområde, til den returnerede fil droppes. Uden den kan et langsomt backfill
/// læse filen, vente på API'et og bagefter overskrive det, en anden kørsel nåede at gemme.
pub fn lock_area(data_dir: &Path, area: &str) -> Result<File> {
    let dir = data_dir.join("prices");
    fs::create_dir_all(&dir).with_context(|| format!("kan ikke oprette {}", dir.display()))?;
    let path = dir.join(format!(".{area}.lock"));
    let file = File::options()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("kan ikke åbne {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            println!("{area}: venter på en anden kørsel");
            file.lock()?;
        }
        Err(TryLockError::Error(error)) => {
            return Err(error).with_context(|| format!("kan ikke låse {}", path.display()));
        }
    }
    Ok(file)
}

/// Huller, der tidligere er accepteret med `--allow-gap`: én time pr. linje.
fn read_gaps(path: &Path) -> Result<BTreeSet<DateTime<Utc>>> {
    if !path.try_exists()? {
        return Ok(BTreeSet::new());
    }
    fs::read_to_string(path)?
        .lines()
        .map(|line| {
            line.parse()
                .with_context(|| format!("ugyldig linje i {}: {line:?}", path.display()))
        })
        .collect()
}

fn write_gaps(path: &Path, gaps: &[DateTime<Utc>]) -> Result<()> {
    if gaps.is_empty() {
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    let text: String = gaps.iter().map(|h| iso(*h) + "\n").collect();
    atomic_write(path, |mut file| Ok(file.write_all(text.as_bytes())?))
}

fn iso(hour: DateTime<Utc>) -> String {
    hour.to_rfc3339_opts(SecondsFormat::Secs, true)
}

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

/// Fletter og skriver filen, men kun hvis resultatet er uden uaccepterede huller.
///
/// Serien skal være sammenhængende fra den tidligste af `from` og filens første time,
/// til den seneste af `required_end` og sidste time.
/// Timerne i `allow_gaps` må mangle; de huskes i `<område>.gaps` ved siden af filen.
pub fn update_file(
    path: &Path,
    existing: &[Price],
    new: &[Price],
    from: DateTime<Utc>,
    required_end: DateTime<Utc>,
    allow_gaps: &[DateTime<Utc>],
) -> Result<Vec<Price>> {
    let merged = merge(existing, new);
    let start = existing.first().map_or(from, |p| p.hour_utc.min(from));
    let end = merged.last().map_or(required_end, |p| {
        required_end.max(p.hour_utc + Duration::hours(1))
    });

    let gaps_path = path.with_extension("gaps");
    let mut allowed = read_gaps(&gaps_path)?;
    allowed.extend(allow_gaps);
    let (accepted, missing): (Vec<_>, Vec<_>) = missing_hours(&merged, start, end)
        .into_iter()
        .partition(|hour| allowed.contains(hour));
    if !missing.is_empty() {
        bail!(
            "{} timer mangler (UTC): {}. {} er ikke ændret. \
             Er hullet permanent hos Energinet, så se --allow-gap i docs/drift.md",
            missing.len(),
            list_hours(&missing),
            path.display()
        );
    }
    write_prices(path, &merged)?;
    // Har Energinet siden udfyldt et hul, forsvinder det fra listen.
    write_gaps(&gaps_path, &accepted)?;
    if !accepted.is_empty() {
        eprintln!(
            "ADVARSEL: {} har {} accepterede huller: {}",
            path.display(),
            accepted.len(),
            list_hours(&accepted)
        );
    }
    Ok(merged)
}

/// De første timer som tekst, så en fejlmeddelelse ikke bliver tusindvis af linjer.
pub fn list_hours(hours: &[DateTime<Utc>]) -> String {
    const SHOWN: usize = 10;
    let mut text: Vec<String> = hours.iter().take(SHOWN).map(|h| iso(*h)).collect();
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

        update_file(&path, &[], &new, hour(0), hour(3), &[]).unwrap();
        let first = fs::read(&path).unwrap();
        let existing = read_prices(&path).unwrap();
        update_file(&path, &existing, &new[1..], hour(1), hour(3), &[]).unwrap();

        assert_eq!(fs::read(&path).unwrap(), first);
    }

    #[test]
    fn a_hole_leaves_the_existing_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("DK1.parquet");
        let old = series(&[0, 1], 1.0);
        update_file(&path, &[], &old, hour(0), hour(2), &[]).unwrap();
        let before = fs::read(&path).unwrap();

        let error = update_file(&path, &old, &series(&[3], 1.0), hour(1), hour(4), &[]);

        assert!(error.unwrap_err().to_string().contains("1 timer mangler"));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_series_that_stops_too_early_is_a_hole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("DK1.parquet");

        assert!(update_file(&path, &[], &series(&[0], 1.0), hour(0), hour(2), &[]).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn an_allowed_gap_is_remembered_until_it_is_filled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("DK1.parquet");
        let gaps = dir.path().join("DK1.gaps");
        let new = series(&[0, 2], 1.0);

        // Kun den nævnte time må mangle.
        assert!(update_file(&path, &[], &new, hour(0), hour(4), &[hour(1)]).is_err());
        let merged = update_file(&path, &[], &new, hour(0), hour(3), &[hour(1)]).unwrap();
        assert_eq!(fs::read_to_string(&gaps).unwrap(), "1970-01-01T01:00:00Z\n");

        // Næste kørsel behøver ikke flaget.
        let merged =
            update_file(&path, &merged, &series(&[3], 1.0), hour(2), hour(4), &[]).unwrap();
        assert_eq!(merged.len(), 3);

        update_file(&path, &merged, &series(&[1], 1.0), hour(1), hour(4), &[]).unwrap();
        assert!(!gaps.exists());
    }

    #[test]
    fn the_area_stays_locked_until_the_file_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_area(dir.path(), "DK1").unwrap();
        let other = File::open(dir.path().join("prices").join(".DK1.lock")).unwrap();

        assert!(matches!(other.try_lock(), Err(TryLockError::WouldBlock)));
        // Et andet område låses uafhængigt.
        lock_area(dir.path(), "DK2").unwrap();
        drop(lock);
        other.try_lock().unwrap();
    }
}
