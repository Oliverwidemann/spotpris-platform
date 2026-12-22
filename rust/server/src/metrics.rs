//! Prometheus-målinger. MAE og seneste pris aflæses fra filerne ved hver skrabning.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{Days, NaiveDate};
use prometheus::{
    Encoder, Gauge, GaugeVec, HistogramOpts, HistogramVec, IntCounterVec, Opts, Registry,
    TextEncoder,
};
use serde::Deserialize;

use crate::predict::{AREA, parse_date};
use crate::store::Store;

const BUCKETS: [f64; 11] = [
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5,
];
const WINDOWS: [(&str, u64); 2] = [("7d", 7), ("30d", 30)];

/// Tællerne, der lever lige så længe som processen.
pub struct Metrics {
    registry: Registry,
    requests: IntCounterVec,
    duration: HistogramVec,
}

#[derive(Deserialize)]
struct Evaluation {
    hours: u32,
    mae_model: f64,
    mae_baseline: f64,
}

impl Metrics {
    pub fn new() -> Result<Metrics> {
        let registry = Registry::new();
        let requests = IntCounterVec::new(
            Opts::new("http_requests_total", "Antal kald"),
            &["route", "status"],
        )?;
        let duration = HistogramVec::new(
            HistogramOpts::new("http_request_duration_seconds", "Svartid")
                .buckets(BUCKETS.to_vec()),
            &["route"],
        )?;
        registry.register(Box::new(requests.clone()))?;
        registry.register(Box::new(duration.clone()))?;
        // process_resident_memory_bytes m.fl. læses fra /proc, som kun findes på Linux.
        #[cfg(target_os = "linux")]
        registry.register(Box::new(
            prometheus::process_collector::ProcessCollector::for_self(),
        ))?;
        Ok(Metrics {
            registry,
            requests,
            duration,
        })
    }

    pub fn observe(&self, route: &str, status: u16, elapsed: Duration) {
        self.requests
            .with_label_values(&[route, &status.to_string()])
            .inc();
        self.duration
            .with_label_values(&[route])
            .observe(elapsed.as_secs_f64());
    }

    /// Teksten til `/metrics`.
    pub fn render(&self, store: &Store) -> Result<Vec<u8>> {
        let mut families = self.registry.gather();
        families.extend(data_registry(store)?.gather());
        let mut text = Vec::new();
        TextEncoder::new()
            .encode(&families, &mut text)
            .context("kan ikke skrive målingerne")?;
        Ok(text)
    }
}

/// Et nyt register pr. skrabning: uden data udelades serien, så en alarm ikke læser
/// et opdigtet nul.
fn data_registry(store: &Store) -> Result<Registry> {
    let registry = Registry::new();
    let model = GaugeVec::new(
        Opts::new("model_mae_eur", "Modellens MAE i EUR/MWh"),
        &["window"],
    )?;
    let baseline = GaugeVec::new(
        Opts::new("baseline_mae_eur", "MAE for samme pris som i går"),
        &["window"],
    )?;
    for (window, (mae_model, mae_baseline)) in rolling_mae(store.root()) {
        model.with_label_values(&[window]).set(mae_model);
        baseline.with_label_values(&[window]).set(mae_baseline);
    }
    registry.register(Box::new(model))?;
    registry.register(Box::new(baseline))?;

    if let Some(last) = store.prices().as_ref().and_then(|prices| prices.last()) {
        let latest = Gauge::new(
            "latest_price_timestamp_seconds",
            "Start på den seneste time med en pris",
        )?;
        latest.set(last.hour_utc.timestamp() as f64);
        registry.register(Box::new(latest))?;
    }
    Ok(registry)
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
fn rolling_mae(root: &Path) -> BTreeMap<&'static str, (f64, f64)> {
    let mut result = BTreeMap::new();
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
