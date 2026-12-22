//! Henter day-ahead-priser fra Energinet og gemmer timepriser i Parquet.

mod api;
mod parse;
mod update;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, ensure};
use chrono::{Days, NaiveDate, Utc};
use clap::{Parser, ValueEnum};
use spotpris_core::prices::{price_path, read_prices};
use spotpris_core::time::{local_date, local_midnight_utc};

/// Historikken starter her (dansk tid).
const HISTORY_START: NaiveDate = NaiveDate::from_ymd_opt(2019, 1, 1).unwrap();
/// Fra denne dato findes priserne kun i `DayAheadPrices` (kvarterer).
const QUARTER_START: NaiveDate = NaiveDate::from_ymd_opt(2025, 10, 1).unwrap();
/// Så mange dage før filens sidste time hentes igen, så rettelser kommer med.
const OVERLAP_DAYS: Days = Days::new(3);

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
    for area in args.areas {
        // Fejler ét område, forsøges de andre stadig.
        if let Err(error) = run(&agent, &args.data_dir, area.name(), args.from, to, today) {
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

fn run(
    agent: &ureq::Agent,
    data_dir: &Path,
    area: &str,
    from: Option<NaiveDate>,
    to: NaiveDate,
    today: NaiveDate,
) -> Result<()> {
    let path = price_path(data_dir, area);
    let existing = if path.try_exists()? {
        read_prices(&path)?
    } else {
        Vec::new()
    };

    let from = from.unwrap_or_else(|| match existing.last() {
        Some(last) => (local_date(last.hour_utc).min(to) - OVERLAP_DAYS).max(HISTORY_START),
        None => HISTORY_START,
    });
    ensure!(
        from >= HISTORY_START,
        "--from må ikke være før {HISTORY_START}"
    );
    ensure!(from < to, "--from ({from}) skal være før --to ({to})");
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
    )?;
    println!(
        "{area}: {} timer i {} ({} nye)",
        merged.len(),
        path.display(),
        merged.len() - existing.len()
    );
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
}
