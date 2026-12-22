//! Opsummering og resultatfiler. Filerne indeholder kun fejlmål og overskud, ingen priser.

use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{Datelike, NaiveDate};
use serde::Serialize;
use spotpris_core::prices::atomic_write;

use crate::battery;
use crate::stats::{Block, Errors, Interval, block_bootstrap, month, week};
use crate::walk::{Day, WindowResult};

/// Antal gentræk i bootstrap, og frøet så tallene kan gentages.
const DRAWS: usize = 10_000;
const SEED: u64 = 42;

/// Batteriets overskud i EUR for en periode.
#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Profit {
    pub model: f64,
    pub d1: f64,
    pub d7: f64,
    pub perfect: f64,
}

/// Batteriet for ét døgn.
pub fn day_profit(day: &Day) -> Profit {
    let actual: Vec<f64> = day.hours.iter().map(|h| h.actual).collect();
    let earn = |forecast: Vec<f64>| battery::settle(&battery::plan(&forecast), &actual);
    Profit {
        model: earn(day.hours.iter().map(|h| h.model).collect()),
        d1: earn(day.hours.iter().map(|h| h.d1).collect()),
        d7: earn(day.hours.iter().map(|h| h.d7).collect()),
        perfect: earn(actual.clone()),
    }
}

/// Tallene for et udsnit af dagene (et vindue, et år eller det hele).
#[derive(Debug, Serialize)]
pub struct Summary {
    pub period: String,
    pub days: usize,
    pub hours: usize,
    pub mae_model: f64,
    pub mae_d1: f64,
    pub mae_d7: f64,
    pub rmse_model: f64,
    pub rmse_d1: f64,
    pub rmse_d7: f64,
    pub battery_eur: Profit,
}

pub fn summarize<'a>(period: String, days: impl IntoIterator<Item = &'a Day>) -> Summary {
    let (mut model, mut d1, mut d7) = (Errors::default(), Errors::default(), Errors::default());
    let mut profit = Profit::default();
    let mut count = 0;
    for day in days {
        count += 1;
        for hour in &day.hours {
            model.add(hour.model, hour.actual);
            d1.add(hour.d1, hour.actual);
            d7.add(hour.d7, hour.actual);
        }
        let today = day_profit(day);
        profit.model += today.model;
        profit.d1 += today.d1;
        profit.d7 += today.d7;
        profit.perfect += today.perfect;
    }
    Summary {
        period,
        days: count,
        hours: model.count,
        mae_model: model.mae(),
        mae_d1: d1.mae(),
        mae_d7: d7.mae(),
        rmse_model: model.rmse(),
        rmse_d1: d1.rmse(),
        rmse_d7: d7.rmse(),
        battery_eur: profit,
    }
}

/// Et år ad gangen, i rækkefølge.
pub fn by_year(days: &[&Day]) -> Vec<Summary> {
    days.chunk_by(|a, b| a.date.year() == b.date.year())
        .map(|year| summarize(year[0].date.year().to_string(), year.iter().copied()))
        .collect()
}

/// Bootstrap-intervaller. Positivt tal betyder altid, at modellen er bedst.
#[derive(Debug, Serialize)]
pub struct Uncertainty {
    pub period: String,
    /// "uge" eller "måned".
    pub block: &'static str,
    /// MAE(samme pris som i går) minus MAE(model), EUR/MWh.
    pub mae_d1_minus_model: Option<Interval>,
    pub mae_d7_minus_model: Option<Interval>,
    /// Batteriets overskud med modellen minus med "i går", EUR pr. døgn.
    pub battery_model_minus_d1: Option<Interval>,
}

fn uncertainty(
    period: String,
    days: &[&Day],
    block: fn(NaiveDate) -> Block,
    block_name: &'static str,
) -> Uncertainty {
    let mae_gain = |baseline: fn(&crate::walk::Hour) -> f64| {
        let values = days.iter().map(|day| {
            let gain: f64 = day
                .hours
                .iter()
                .map(|h| (baseline(h) - h.actual).abs() - (h.model - h.actual).abs())
                .sum();
            (block(day.date), gain, day.hours.len() as f64)
        });
        block_bootstrap(values, DRAWS, SEED)
    };
    let battery = days.iter().map(|day| {
        let profit = day_profit(day);
        (block(day.date), profit.model - profit.d1, 1.0)
    });
    Uncertainty {
        period,
        block: block_name,
        mae_d1_minus_model: mae_gain(|h| h.d1),
        mae_d7_minus_model: mae_gain(|h| h.d7),
        battery_model_minus_d1: block_bootstrap(battery, DRAWS, SEED),
    }
}

/// Uge-blokke for hele perioden og hvert år, og måneds-blokke for hele perioden.
pub fn all_uncertainty(days: &[&Day]) -> Vec<Uncertainty> {
    let mut result = vec![
        uncertainty("samlet".into(), days, week, "uge"),
        uncertainty("samlet".into(), days, month, "måned"),
    ];
    for year in days.chunk_by(|a, b| a.date.year() == b.date.year()) {
        result.push(uncertainty(
            year[0].date.year().to_string(),
            year,
            week,
            "uge",
        ));
    }
    result
}

/// Fælles kolonner for vinduer og år.
const COLUMNS: &str = "dage,timer,mae_model,mae_i_gaar,mae_d7,rmse_model,rmse_i_gaar,rmse_d7,\
batteri_model_eur,batteri_i_gaar_eur,batteri_d7_eur,batteri_perfekt_eur";

fn row(s: &Summary) -> String {
    let p = s.battery_eur;
    format!(
        "{},{},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.2},{:.2},{:.2},{:.2}",
        s.days,
        s.hours,
        s.mae_model,
        s.mae_d1,
        s.mae_d7,
        s.rmse_model,
        s.rmse_d1,
        s.rmse_d7,
        p.model,
        p.d1,
        p.d7,
        p.perfect
    )
}

pub fn write_text(path: &Path, text: &str) -> Result<()> {
    atomic_write(path, |mut file| Ok(file.write_all(text.as_bytes())?))
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string_pretty(value).context("kan ikke lave JSON")?;
    write_text(path, &(text + "\n"))
}

pub fn write_windows(path: &Path, windows: &[WindowResult]) -> Result<()> {
    let mut text = format!("start,slut,traenet_til,sprunget_over,{COLUMNS}\n");
    for result in windows {
        let summary = summarize(String::new(), &result.days);
        text += &format!(
            "{},{},{},{},{}\n",
            result.window.start,
            result.window.end,
            result.train_end,
            result.skipped.len(),
            row(&summary)
        );
    }
    write_text(path, &text)
}

pub fn write_years(path: &Path, years: &[Summary], total: &Summary) -> Result<()> {
    let mut text = format!("periode,{COLUMNS}\n");
    for summary in years.iter().chain([total]) {
        text += &format!("{},{}\n", summary.period, row(summary));
    }
    write_text(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::Hour;

    fn day(year: i32, error: f64) -> Day {
        let hour = |actual: f64| Hour {
            actual,
            model: actual + error,
            d1: actual + 2.0 * error,
            d7: actual,
        };
        Day {
            date: NaiveDate::from_ymd_opt(year, 6, 1).unwrap(),
            hours: vec![hour(10.0), hour(100.0)],
        }
    }

    #[test]
    fn years_are_summarized_separately() {
        let days = [day(2021, 1.0), day(2022, 3.0)];
        let days: Vec<&Day> = days.iter().collect();

        let years = by_year(&days);

        assert_eq!(years.len(), 2);
        assert_eq!((years[0].mae_model, years[0].mae_d1), (1.0, 2.0));
        assert_eq!((years[1].mae_model, years[1].mae_d1), (3.0, 6.0));
        assert_eq!(summarize("alt".into(), days).mae_model, 2.0);
    }
}
