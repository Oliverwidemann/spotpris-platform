//! Modellens og baselines fejl over de seneste dage, læst fra evalueringsfilerne.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use chrono::{Days, NaiveDate};
use serde::Deserialize;

use crate::predict::{AREA, parse_date};

const WINDOWS: [(&str, u64); 2] = [("7d", 7), ("30d", 30)];

/// (model, baseline) pr. vindue.
pub type Mae = BTreeMap<&'static str, (f64, f64)>;

#[derive(Deserialize)]
struct Evaluation {
    hours: u32,
    mae_model: f64,
    mae_baseline: f64,
}

/// Datoerne med en evaluering, stigende. Andre filer (fx midlertidige) springes over.
fn evaluation_days(folder: &Path) -> Vec<NaiveDate> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut days: Vec<NaiveDate> = entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name();
            parse_date(name.to_str()?.strip_suffix(".json")?)
        })
        .collect();
    days.sort();
    days
}

fn read_evaluation(path: &Path) -> Result<Evaluation> {
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

/// (model, baseline) pr. vindue, vægtet efter timer.
///
/// Vinduet slutter ved den seneste evaluering, ikke i dag, så et replay også kan aflæses.
pub fn rolling_mae(root: &Path) -> Mae {
    let mut result = Mae::new();
    let folder = root.join("evaluations").join(AREA);
    let days = evaluation_days(&folder);
    let Some(&last) = days.last() else {
        return result;
    };

    let longest = WINDOWS.iter().map(|w| w.1).max().unwrap_or(0);
    let mut evaluations = Vec::new();
    for day in days.into_iter().filter(|d| *d > last - Days::new(longest)) {
        match read_evaluation(&folder.join(format!("{day}.json"))) {
            Ok(evaluation) => evaluations.push((day, evaluation)),
            Err(error) => eprintln!("WARN springer ulæselig evaluering over: {day}: {error}"),
        }
    }

    for (window, length) in WINDOWS {
        let since = last - Days::new(length);
        let mut hours = 0.0;
        let mut model = 0.0;
        let mut baseline = 0.0;
        for (_, e) in evaluations.iter().filter(|(day, _)| *day > since) {
            hours += f64::from(e.hours);
            model += e.mae_model * f64::from(e.hours);
            baseline += e.mae_baseline * f64::from(e.hours);
        }
        if hours > 0.0 {
            result.insert(window, (model / hours, baseline / hours));
        }
    }
    result
}
