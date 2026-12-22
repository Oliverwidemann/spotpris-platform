//! Fejlmål og blok-bootstrap.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};

/// Lille, forudsigelig tilfældighedsgenerator (SplitMix64), så resultaterne kan gentages.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Random {
        Random(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Et tal i [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Summen af fejl, fra hvilken MAE og RMSE regnes.
#[derive(Debug, Default, Clone, Copy)]
pub struct Errors {
    pub count: usize,
    absolute: f64,
    squared: f64,
}

impl Errors {
    pub fn add(&mut self, forecast: f64, actual: f64) {
        let error = forecast - actual;
        self.count += 1;
        self.absolute += error.abs();
        self.squared += error * error;
    }

    pub fn mae(&self) -> f64 {
        self.absolute / self.count as f64
    }

    pub fn rmse(&self) -> f64 {
        (self.squared / self.count as f64).sqrt()
    }
}

/// En blok-nøgle: dage med samme nøgle trækkes samlet.
pub type Block = (i32, u32);

pub fn week(date: NaiveDate) -> Block {
    (date.iso_week().year(), date.iso_week().week())
}

pub fn month(date: NaiveDate) -> Block {
    (date.year(), date.month())
}

/// Et 95 %-interval for en gennemsnitlig forskel.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Interval {
    pub mean: f64,
    pub low: f64,
    pub high: f64,
    pub blocks: usize,
}

impl Interval {
    /// Sandt, når nul ligger uden for intervallet.
    pub fn excludes_zero(&self) -> bool {
        self.low > 0.0 || self.high < 0.0
    }
}

/// Blok-bootstrap af `sum(værdi) / sum(vægt)`.
///
/// Timefejl hænger sammen (en dyr uge er svær hele ugen), så enkelte timer kan ikke trækkes
/// hver for sig; det ville give alt for smalle intervaller. Derfor trækkes hele blokke med
/// tilbagelægning, og de midterste 95 % af gennemsnittene er intervallet.
pub fn block_bootstrap(
    values: impl Iterator<Item = (Block, f64, f64)>,
    draws: usize,
    seed: u64,
) -> Option<Interval> {
    let mut blocks: BTreeMap<Block, (f64, f64)> = BTreeMap::new();
    for (block, value, weight) in values {
        let entry = blocks.entry(block).or_default();
        entry.0 += value;
        entry.1 += weight;
    }
    let blocks: Vec<(f64, f64)> = blocks.into_values().collect();
    if blocks.len() < 2 || draws == 0 {
        return None;
    }

    let total = blocks
        .iter()
        .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    let mut random = Random::new(seed);
    let mut means: Vec<f64> = (0..draws)
        .map(|_| {
            let (mut value, mut weight) = (0.0, 0.0);
            for _ in 0..blocks.len() {
                let pick = blocks[(random.next_u64() % blocks.len() as u64) as usize];
                value += pick.0;
                weight += pick.1;
            }
            value / weight
        })
        .collect();
    means.sort_by(f64::total_cmp);
    let at = |share: f64| means[((draws - 1) as f64 * share).round() as usize];
    Some(Interval {
        mean: total.0 / total.1,
        low: at(0.025),
        high: at(0.975),
        blocks: blocks.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mae_and_rmse() {
        let mut errors = Errors::default();
        errors.add(1.0, 4.0);
        errors.add(5.0, 4.0);
        assert_eq!(errors.mae(), 2.0);
        assert_eq!(errors.rmse(), 5.0_f64.sqrt());
    }

    #[test]
    fn identical_blocks_give_a_zero_width_interval() {
        let values = (0..10).map(|w| ((2026, w), 48.0, 24.0));
        let interval = block_bootstrap(values, 500, 1).unwrap();
        assert_eq!(
            (interval.mean, interval.low, interval.high),
            (2.0, 2.0, 2.0)
        );
        assert!(interval.excludes_zero());
    }

    #[test]
    fn noise_around_zero_is_not_significant() {
        let values = (0..100).map(|w| ((2026, w), if w % 2 == 0 { 1.0 } else { -1.0 }, 1.0));
        let interval = block_bootstrap(values, 2000, 1).unwrap();
        assert!(interval.low < 0.0 && interval.high > 0.0);
        assert!(!interval.excludes_zero());
    }

    #[test]
    fn one_block_is_not_enough() {
        assert!(block_bootstrap([((2026, 1), 1.0, 1.0)].into_iter(), 100, 1).is_none());
    }
}
