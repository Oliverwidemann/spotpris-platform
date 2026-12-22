//! `spotpris-backtest`: walk-forward over prishistorikken. Se `docs/backtest.md`.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use clap::Parser;
use serde::Serialize;
use spotpris_core::prices::{price_path, read_prices};

use spotpris_backtest::history::History;
use spotpris_backtest::leak::{self, CheatedDays};
use spotpris_backtest::report::{self, Summary};
use spotpris_backtest::trainer::PythonTrainer;
use spotpris_backtest::walk::{self, Day, WindowResult};

#[derive(Parser)]
#[command(about = "Walk-forward-backtest af DK1-modellen")]
struct Args {
    /// Mappen med prices/DK1.parquet. Der læses kun fra den.
    #[arg(long, env = "DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// Arbejdsmappe til træningen. Må ikke være datamappen.
    #[arg(long)]
    scratch: PathBuf,
    /// Hvor resultaterne skrives.
    #[arg(long, default_value = "backtest/resultater")]
    out: PathBuf,
    /// Første testdag.
    #[arg(long, default_value = "2021-01-01")]
    from: NaiveDate,
    /// Sidste testdag. Standard: sidste hele døgn i prisfilen.
    #[arg(long)]
    to: Option<NaiveDate>,
    /// Hvor mange måneder hver model bruges, før der trænes igen.
    #[arg(long, default_value_t = 1)]
    window_months: u32,
    /// Første træningsdag (som i den rigtige model).
    #[arg(long, default_value = "2019-11-01")]
    train_start: NaiveDate,
    /// Kommandoen, der starter Python med spotpris_model installeret.
    #[arg(long, default_value = "uv run python")]
    python: String,
    /// Læg støj på 1e-9 på træningspriserne for at måle, hvor meget tallene flytter sig.
    #[arg(long)]
    noise_seed: Option<u64>,
    /// Kør også den bevidst forkerte variant (cirka dobbelt så lang tid).
    #[arg(long)]
    leak: bool,
}

/// `samlet.json`.
#[derive(Serialize)]
struct Report {
    from: NaiveDate,
    to: NaiveDate,
    train_start: NaiveDate,
    window_months: u32,
    noise_seed: Option<u64>,
    skipped_days: Vec<NaiveDate>,
    total: Summary,
    years: Vec<Summary>,
    uncertainty: Vec<report::Uncertainty>,
}

/// `laekage/SNYD-resultater.json`.
#[derive(Serialize)]
struct LeakReport {
    warning: &'static str,
    /// De rigtige tal på de samme timer, til sammenligning.
    honest_mae: f64,
    cheated: Vec<LeakVariant>,
}

#[derive(Serialize)]
struct LeakVariant {
    variant: &'static str,
    mae_snydt: f64,
    rmse_snydt: f64,
    batteri_snydt_eur: f64,
    /// Hvor meget lavere den snydte MAE er end den rigtige, i procent.
    ser_bedre_ud_pct: f64,
    years: Vec<(String, f64)>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let path = price_path(&args.data_dir, "DK1");
    let history = History::new(read_prices(&path)?);
    let to = match args.to {
        Some(to) => to,
        None => history
            .last_complete_day()
            .context("ingen hele døgn i prisfilen")?,
    };
    let trainer = PythonTrainer::new(
        &args.python,
        &args.scratch,
        &args.data_dir,
        args.train_start,
        args.noise_seed,
    )?;
    let windows = walk::windows(args.from, to, args.window_months)?;

    let mut results: Vec<WindowResult> = Vec::new();
    for (i, &window) in windows.iter().enumerate() {
        let result =
            walk::run_window(&history, window, &mut |known| trainer.train(known.prices()))?;
        let summary = report::summarize(String::new(), &result.days);
        eprintln!(
            "[{}/{}] {} - {}: model {:.2}, i går {:.2}, D-7 {:.2}",
            i + 1,
            windows.len(),
            window.start,
            window.end,
            summary.mae_model,
            summary.mae_d1,
            summary.mae_d7
        );
        results.push(result);
    }

    let days: Vec<&Day> = results.iter().flat_map(|r| &r.days).collect();
    ensure!(!days.is_empty(), "ingen dage kunne evalueres");
    let total = report::summarize("samlet".into(), days.iter().copied());
    let years = report::by_year(&days);
    report::write_windows(&args.out.join("vinduer.csv"), &results)?;
    report::write_years(&args.out.join("aar.csv"), &years, &total)?;
    let honest_mae = total.mae_model;
    println!(
        "samlet {} - {to}: model {:.2}, i går {:.2}, D-7 {:.2} EUR/MWh ({} timer)",
        args.from, total.mae_model, total.mae_d1, total.mae_d7, total.hours
    );
    report::write_json(
        &args.out.join("samlet.json"),
        &Report {
            from: args.from,
            to,
            train_start: args.train_start,
            window_months: args.window_months,
            noise_seed: args.noise_seed,
            skipped_days: results.iter().flat_map(|r| r.skipped.clone()).collect(),
            uncertainty: report::all_uncertainty(&days),
            total,
            years,
        },
    )?;

    if args.leak {
        let mut per_window = Vec::new();
        for (i, &window) in windows.iter().enumerate() {
            eprintln!("[snyd {}/{}] {}", i + 1, windows.len(), window.start);
            let cheated = leak::run_window(&history, window, &mut |prices| trainer.train(prices))?;
            per_window.extend(cheated.0);
        }
        eprintln!("[snyd] én model trænet på alt til og med {to}");
        let model = trainer.train(history.deliberate_leak_through(to))?;
        let everything = windows
            .iter()
            .flat_map(|&window| leak::score(&history, window, &model).0)
            .collect();
        let report = LeakReport {
            warning: "SNYD MED VILJE: modellerne har set facit. Tallene må ikke bruges.",
            honest_mae,
            cheated: vec![
                leak_variant(
                    "SNYD: testmåneden med i træningen",
                    CheatedDays(per_window),
                    honest_mae,
                ),
                leak_variant(
                    "SNYD: én model trænet på hele perioden",
                    CheatedDays(everything),
                    honest_mae,
                ),
            ],
        };
        for variant in &report.cheated {
            println!(
                "{}: {:.2} mod rigtigt {honest_mae:.2} (ser {:.1} % bedre ud)",
                variant.variant, variant.mae_snydt, variant.ser_bedre_ud_pct
            );
        }
        report::write_json(
            &args.out.join("laekage").join("SNYD-resultater.json"),
            &report,
        )?;
    }
    Ok(())
}

fn leak_variant(variant: &'static str, cheated: CheatedDays, honest_mae: f64) -> LeakVariant {
    let days: Vec<&Day> = cheated.0.iter().collect();
    let total = report::summarize("samlet".into(), days.iter().copied());
    LeakVariant {
        variant,
        mae_snydt: total.mae_model,
        rmse_snydt: total.rmse_model,
        batteri_snydt_eur: total.battery_eur.model,
        ser_bedre_ud_pct: (1.0 - total.mae_model / honest_mae) * 100.0,
        years: report::by_year(&days)
            .into_iter()
            .map(|year| (year.period, year.mae_model))
            .collect(),
    }
}
