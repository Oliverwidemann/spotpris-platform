//! Prometheus-målinger. MAE og seneste pris kommer fra filerne, som `Store` har læst.

use std::time::Duration;

use anyhow::{Context, Result};
use prometheus::{
    Encoder, Gauge, GaugeVec, HistogramOpts, HistogramVec, IntCounterVec, Opts, Registry,
    TextEncoder,
};

use crate::store::Store;

const BUCKETS: [f64; 11] = [
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5,
];

/// Tællerne, der lever lige så længe som processen.
pub struct Metrics {
    registry: Registry,
    requests: IntCounterVec,
    duration: HistogramVec,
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
    for (&window, &(mae_model, mae_baseline)) in store.mae().iter() {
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
