//! Træning i Python med `python -m spotpris_model.train` i en scratch-mappe.
//!
//! Python får en prisfil, der kun indeholder de priser, den må se. Den kan derfor ikke snyde,
//! heller ikke ved en fejl. Den rigtige `$DATA_DIR` skrives der aldrig i.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use serde::Deserialize;
use spotpris_core::model::Model;
use spotpris_core::prices::{Price, price_path, write_prices};
use spotpris_core::time::local_date;

/// Filen, der viser, at en mappe er vores egen og må overskrives.
const MARKER: &str = ".spotpris-backtest-scratch";

pub struct PythonTrainer {
    /// Fx `["uv", "run", "python"]`.
    python: Vec<String>,
    scratch: PathBuf,
    train_start: NaiveDate,
    /// Frø til bittesmå ændringer af priserne, så træningsstøjen kan måles. `None`: ingen.
    noise_seed: Option<u64>,
}

#[derive(Deserialize)]
struct Pointer {
    version: String,
}

#[derive(Deserialize)]
struct Meta {
    train_end: NaiveDate,
}

impl PythonTrainer {
    /// Afviser en scratch-mappe, der er den rigtige datamappe eller indeholder andres filer.
    pub fn new(
        python: &str,
        scratch: &Path,
        data_dir: &Path,
        train_start: NaiveDate,
        noise_seed: Option<u64>,
    ) -> Result<PythonTrainer> {
        fs::create_dir_all(scratch)
            .with_context(|| format!("kan ikke oprette {}", scratch.display()))?;
        let scratch = scratch.canonicalize()?;
        let data_dir = data_dir
            .canonicalize()
            .with_context(|| format!("kan ikke finde {}", data_dir.display()))?;
        ensure!(
            !scratch.starts_with(&data_dir) && !data_dir.starts_with(&scratch),
            "scratch-mappen må ikke være (eller ligge i) datamappen"
        );
        let marker = scratch.join(MARKER);
        if !marker.exists() {
            ensure!(
                fs::read_dir(&scratch)?.next().is_none(),
                "{} er ikke tom og er ikke en tidligere scratch-mappe",
                scratch.display()
            );
            fs::write(&marker, "")?;
        }

        let python: Vec<String> = python.split_whitespace().map(String::from).collect();
        ensure!(!python.is_empty(), "ingen Python-kommando");
        Ok(PythonTrainer {
            python,
            scratch,
            train_start,
            noise_seed,
        })
    }

    /// Træner på præcis de priser, der gives med.
    pub fn train(&self, prices: &[Price]) -> Result<Model> {
        let train_end = local_date(prices.last().context("ingen priser at træne på")?.hour_utc);
        let prices = match self.noise_seed {
            Some(seed) => add_noise(prices, seed),
            None => prices.to_vec(),
        };
        write_prices(&price_path(&self.scratch, "DK1"), &prices)?;

        let output = Command::new(&self.python[0])
            .args(&self.python[1..])
            .args(["-m", "spotpris_model.train"])
            .args(["--train-start", &self.train_start.to_string()])
            .args(["--train-end", &train_end.to_string()])
            .env("DATA_DIR", &self.scratch)
            .output()
            .with_context(|| format!("kan ikke starte {}", self.python.join(" ")))?;
        ensure!(
            output.status.success(),
            "træningen fejlede:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let models = self.scratch.join("models");
        let pointer: Pointer = read_json(&models.join("current.json"))?;
        let version_dir = models.join(&pointer.version);
        let meta: Meta = read_json(&version_dir.join("meta.json"))?;
        ensure!(
            meta.train_end == train_end,
            "modellen siger, den er trænet til {}, men fik priser til {train_end}",
            meta.train_end
        );
        let model = Model::load(&version_dir.join("model.json"))?;
        // Over 100 træninger ville ellers fylde op.
        fs::remove_dir_all(&version_dir)?;
        Ok(model)
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text =
        fs::read_to_string(path).with_context(|| format!("kan ikke læse {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("fejl i {}", path.display()))
}

/// Lægger højst 1e-9 til eller trækker det fra hver pris. Det betyder intet for økonomien, men
/// flytter enkelte splits i træerne (se `docs/eksperimenter.md`).
fn add_noise(prices: &[Price], seed: u64) -> Vec<Price> {
    let mut random = crate::stats::Random::new(seed);
    prices
        .iter()
        .map(|p| Price {
            hour_utc: p.hour_utc,
            price_eur: p.price_eur + (random.unit() * 2.0 - 1.0) * 1e-9,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_data_directory_is_never_used_as_scratch() {
        let data = tempfile::tempdir().unwrap();
        let start = NaiveDate::from_ymd_opt(2019, 11, 1).unwrap();
        let new = |scratch: &Path| PythonTrainer::new("python", scratch, data.path(), start, None);

        assert!(new(data.path()).is_err());
        assert!(new(&data.path().join("scratch")).is_err());

        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("vigtig.txt"), "behold").unwrap();
        assert!(new(other.path()).is_err());

        let fresh = tempfile::tempdir().unwrap();
        assert!(new(fresh.path()).is_ok());
        // Anden gang er mappen kendt på markøren.
        assert!(new(fresh.path()).is_ok());
    }
}
