//! Henter day-ahead-priser fra Energinet og gemmer timepriser i Parquet.

mod api;
mod parse;
mod update;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Days, NaiveDate, Timelike, Utc};
use clap::{Parser, ValueEnum};
use spotpris_core::prices::{Price, price_path, read_prices};
use spotpris_core::time::{local_date, local_hour, local_midnight_utc};

/// Historikken starter her (dansk tid).
const HISTORY_START: NaiveDate = NaiveDate::from_ymd_opt(2019, 1, 1).unwrap();
/// Fra denne dato findes priserne kun i `DayAheadPrices` (kvarterer).
const QUARTER_START: NaiveDate = NaiveDate::from_ymd_opt(2025, 10, 1).unwrap();
/// Så mange dage før filens sidste time hentes igen, så rettelser kommer med.
const OVERLAP_DAYS: Days = Days::new(3);
/// Efter denne danske klokketime burde morgendagens priser være offentliggjort.
const PUBLISHED_BY_HOUR: u32 = 14;

#[derive(Clone, Copy, ValueEnum)]
enum Area {
    #[value(name = "DK1")]
    Dk1,
    #[value(name = "DK2")]
    Dk2,
}

impl Area {
    fn name(self) -> &'static str {
        match self {
            Area::Dk1 => "DK1",
            Area::Dk2 => "DK2",
        }
    }
}

/// Henter day-ahead-priser fra Energi Data Service til $DATA_DIR/prices/.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Prisområde; kan gentages.
    #[arg(long = "area", value_enum, default_value = "DK1")]
    areas: Vec<Area>,
    /// Første dato (dansk tid). Uden den fortsættes fra filens slutning, ellers 2019-01-01.
    #[arg(long)]
    from: Option<NaiveDate>,
    /// Dato, der hentes op til, ikke med (dansk tid). Standard: i overmorgen.
    #[arg(long)]
    to: Option<NaiveDate>,
    /// Time (UTC, fx 2024-03-01T13:00:00Z), der må mangle, fordi Energinet ikke har den;
    /// kan gentages. Se docs/drift.md.
    #[arg(long = "allow-gap", value_name = "ISO-TID", value_parser = parse_hour)]
    allow_gaps: Vec<DateTime<Utc>>,
    /// Tillad at starte en ny fil senere end 2019-01-01. Historikken bliver så for kort
    /// til at træne modellen rigtigt.
    #[arg(long)]
    allow_partial_history: bool,
    /// Mappen med data.
    #[arg(long, env = "DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let today = local_date(Utc::now());
    let to = args.to.unwrap_or(today + Days::new(2));
    let agent = api::agent();

    let mut failed = false;
    for &area in &args.areas {
        // Fejler ét område, forsøges de andre stadig.
        if let Err(error) = run(&agent, &args, area.name(), to, today) {
            eprintln!("FEJL {}: {error:#}", area.name());
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn parse_hour(text: &str) -> Result<DateTime<Utc>> {
    let time: DateTime<Utc> = text
        .parse()
        .with_context(|| format!("{text:?} er ikke en tid som 2024-03-01T13:00:00Z"))?;
    ensure!(
        time.minute() == 0 && time.second() == 0 && time.nanosecond() == 0,
        "{text:?} er ikke en hel time"
    );
    Ok(time)
}

/// Første dato, der skal hentes. `last` er datoen for filens sidste time, hvis filen findes.
fn start_date(
    from: Option<NaiveDate>,
    to: NaiveDate,
    last: Option<NaiveDate>,
    allow_partial_history: bool,
) -> Result<NaiveDate> {
    let from = from.unwrap_or_else(|| match last {
        Some(last) => (last.min(to) - OVERLAP_DAYS).max(HISTORY_START),
        None => HISTORY_START,
    });
    ensure!(
        from >= HISTORY_START,
        "--from må ikke være før {HISTORY_START}"
    );
    ensure!(from < to, "--from ({from}) skal være før --to ({to})");
    ensure!(
        last.is_some() || from == HISTORY_START || allow_partial_history,
        "der er ingen prisfil, og --from {from} giver for kort historik. Udelad --from, \
         eller tilføj --allow-partial-history"
    );
    Ok(from)
}

/// Sandt, når klokken er efter 14 i Danmark, og morgendagens priser ikke alle er hentet.
fn tomorrow_is_late(prices: &[Price], now: DateTime<Utc>) -> bool {
    let tomorrow = local_date(now) + Days::new(1);
    let start = local_midnight_utc(tomorrow);
    let end = local_midnight_utc(tomorrow + Days::new(1));
    local_hour(now) >= PUBLISHED_BY_HOUR && !update::missing_hours(prices, start, end).is_empty()
}

fn run(
    agent: &ureq::Agent,
    args: &Args,
    area: &str,
    to: NaiveDate,
    today: NaiveDate,
) -> Result<()> {
    // Holdes, til filen er skrevet, så to kørsler ikke overskriver hinanden.
    let _lock = update::lock_area(&args.data_dir, area)?;
    let path = price_path(&args.data_dir, area);
    let existing = if path.try_exists()? {
        read_prices(&path)?
    } else {
        Vec::new()
    };

    let last = existing.last().map(|p| local_date(p.hour_utc));
    let from = start_date(args.from, to, last, args.allow_partial_history)?;
    println!("{area}: henter {from} til {to} (ikke med)");

    let mut parts = Vec::new();
    if from < QUARTER_START {
        let end = to.min(QUARTER_START);
        let json = api::fetch(agent, "Elspotprices", area, from, end)?;
        parts.push(parse::hourly(&json)?);
    }
    if to > QUARTER_START {
        let start = from.max(QUARTER_START);
        let json = api::fetch(agent, "DayAheadPrices", area, start, to)?;
        parts.push(parse::quarterly(&json)?);
    }

    let mut new = Vec::new();
    for part in parts {
        if !part.null_hours.is_empty() {
            eprintln!(
                "ADVARSEL {area}: {} timer uden pris (null): {}",
                part.null_hours.len(),
                update::list_hours(&part.null_hours)
            );
        }
        for (hour, count) in &part.incomplete_hours {
            eprintln!("ADVARSEL {area}: {hour} har kun {count} af 4 kvarterer og springes over");
        }
        new.extend(part.prices);
    }

    // Priserne til og med i dag er offentliggjort, så dem kræver vi.
    // Morgendagens kommer først omkring kl. 13 og må gerne mangle.
    let required_end = local_midnight_utc(to.min(today + Days::new(1)));
    let merged = update::update_file(
        &path,
        &existing,
        &new,
        local_midnight_utc(from),
        required_end,
        &args.allow_gaps,
    )?;
    println!(
        "{area}: {} timer i {} ({} nye)",
        merged.len(),
        path.display(),
        merged.len() - existing.len()
    );
    // Kørsler, der bevidst stopper før i morgen, skal ikke advare.
    if to > today + Days::new(1) && tomorrow_is_late(&merged, Utc::now()) {
        eprintln!(
            "ADVARSEL {area}: morgendagens priser mangler, selv om klokken er over \
             {PUBLISHED_BY_HOUR} dansk tid. Kør hentningen igen senere"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn arguments_are_valid() {
        Args::command().debug_assert();
        let args = Args::parse_from(["x", "--area", "DK1", "--area", "DK2"]);
        assert_eq!(args.areas.len(), 2);
        assert_eq!(Args::parse_from(["x"]).areas.len(), 1);
    }

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn a_new_file_needs_the_full_history_or_a_flag() {
        let to = date("2026-01-10");
        let late = date("2025-01-01");

        assert_eq!(start_date(None, to, None, false).unwrap(), HISTORY_START);
        assert_eq!(
            start_date(Some(HISTORY_START), to, None, false).unwrap(),
            HISTORY_START
        );
        let error = start_date(Some(late), to, None, false).unwrap_err();
        assert!(error.to_string().contains("--allow-partial-history"));
        assert_eq!(start_date(Some(late), to, None, true).unwrap(), late);
        // En fil, der findes, må gerne opdateres fra en senere dato.
        assert!(start_date(Some(late), to, Some(date("2025-12-31")), false).is_ok());
    }

    #[test]
    fn warns_only_after_14_when_tomorrow_is_missing() {
        let tomorrow = date("2026-01-02");
        let full: Vec<Price> = (0..24)
            .map(|n| Price {
                hour_utc: local_midnight_utc(tomorrow) + chrono::Duration::hours(n),
                price_eur: 1.0,
            })
            .collect();
        // Dansk vintertid er UTC+1.
        let before: DateTime<Utc> = "2026-01-01T12:59:00Z".parse().unwrap();
        let after: DateTime<Utc> = "2026-01-01T13:00:00Z".parse().unwrap();

        assert!(!tomorrow_is_late(&[], before));
        assert!(tomorrow_is_late(&[], after));
        assert!(tomorrow_is_late(&full[..23], after));
        assert!(!tomorrow_is_late(&full, after));
    }

    #[test]
    fn allow_gap_can_be_repeated_and_takes_whole_hours() {
        let args = Args::parse_from([
            "x",
            "--allow-gap",
            "2024-03-01T13:00:00Z",
            "--allow-gap",
            "2024-03-01T15:00:00+01:00",
        ]);
        assert_eq!(args.allow_gaps.len(), 2);
        assert_eq!(
            args.allow_gaps[1],
            parse_hour("2024-03-01T14:00:00Z").unwrap()
        );
        assert!(parse_hour("2024-03-01T13:30:00Z").is_err());
        assert!(parse_hour("i går").is_err());
    }
}
