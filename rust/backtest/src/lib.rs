//! Walk-forward-backtest af prismodellen. Metode og resultater står i `docs/backtest.md`.
//!
//! - [`history`] - hvem må se hvilke priser (værnet mod look-ahead)
//! - [`walk`] - gennemløbet af historikken vindue for vindue
//! - [`trainer`] - træning i Python i en scratch-mappe
//! - [`leak`] - den bevidst forkerte variant
//! - [`stats`] - MAE, RMSE og blok-bootstrap
//! - [`battery`] - det simple batteri
//! - [`report`] - resultatfilerne

pub mod battery;
pub mod history;
pub mod leak;
pub mod report;
pub mod stats;
pub mod trainer;
pub mod walk;
