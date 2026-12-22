//! Walk-forward: del testperioden i vinduer. For hvert vindue trænes en model på det, der var
//! kendt, da vinduet begyndte, og derefter forudsiges én dag ad gangen.

use anyhow::{Context, Result, ensure};
use chrono::{Datelike, Days, Months, NaiveDate};
use spotpris_core::model::Model;

use crate::history::{History, KnownPrices};

/// Et testvindue, begge datoer med.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

/// Én time med facit og de tre forudsigelser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hour {
    pub actual: f64,
    pub model: f64,
    /// Samme pris som i går.
    pub d1: f64,
    /// Samme pris som for en uge siden.
    pub d7: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub date: NaiveDate,
    /// Kun timer, hvor begge baselines findes, så alle tre måles på det samme.
    pub hours: Vec<Hour>,
}

/// Resultatet for ét vindue.
pub struct WindowResult {
    pub window: Window,
    /// Den sidste dato, modellen kunne være trænet på.
    pub train_end: NaiveDate,
    pub days: Vec<Day>,
    /// Dage uden priser nok til at forudsige eller give karakter.
    pub skipped: Vec<NaiveDate>,
}

/// Deler `from`..=`to` i vinduer på `months` kalendermåneder. Det sidste kan være kortere.
pub fn windows(from: NaiveDate, to: NaiveDate, months: u32) -> Result<Vec<Window>> {
    ensure!(months > 0, "et vindue skal være mindst én måned");
    ensure!(from <= to, "testperioden slutter, før den begynder");
    let first_of_month = from.with_day(1).context("ugyldig dato")?;
    let mut windows = Vec::new();
    let mut start = from;
    let mut step = 1;
    while start <= to {
        let next = first_of_month
            .checked_add_months(Months::new(step * months))
            .context("datoen løber over")?;
        windows.push(Window {
            start,
            end: (next - Days::new(1)).min(to),
        });
        start = next;
        step += 1;
    }
    Ok(windows)
}

/// Forudsiger alle timer i `known.day()`.
pub fn forecast(model: &Model, known: &KnownPrices) -> Option<Vec<(f64, f64, f64)>> {
    let rows = known.features().ok()?;
    let forecasts = rows.iter().map(|row| {
        // features[4] er price_d1, features[5] er price_d7 (se docs/kontrakter.md).
        (
            model.predict(&row.features),
            row.features[4],
            row.features[5],
        )
    });
    Some(forecasts.collect())
}

/// Lægger forudsigelser og facit sammen. Facit kommer først ind her, efter forudsigelsen.
pub fn score_day(history: &History, model: &Model, known: &KnownPrices) -> Option<Day> {
    let forecasts = forecast(model, known)?;
    let actual = history.actual_prices(known.day())?;
    let hours = forecasts
        .into_iter()
        .zip(actual)
        .filter(|((_, d1, d7), _)| !d1.is_nan() && !d7.is_nan())
        .map(|((model, d1, d7), actual)| Hour {
            actual,
            model,
            d1,
            d7,
        })
        .collect();
    Some(Day {
        date: known.day(),
        hours,
    })
}

/// Kører ét vindue. `train` får kun det, der var kendt ved vinduets start.
pub fn run_window(
    history: &History,
    window: Window,
    train: &mut dyn FnMut(&KnownPrices) -> Result<Model>,
) -> Result<WindowResult> {
    let at_start = history.known_before(window.start);
    let train_end = at_start
        .last_known_date()
        .with_context(|| format!("ingen priser før {}", window.start))?;
    let model = train(&at_start).with_context(|| format!("træning før {}", window.start))?;

    let mut days = Vec::new();
    let mut skipped = Vec::new();
    let mut date = window.start;
    while date <= window.end {
        match score_day(history, &model, &history.known_before(date)) {
            Some(day) => days.push(day),
            None => skipped.push(date),
        }
        date = date + Days::new(1);
    }
    Ok(WindowResult {
        window,
        train_end,
        days,
        skipped,
    })
}
