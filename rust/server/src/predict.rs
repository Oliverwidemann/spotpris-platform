//! Forudsigelsen af ét døgn: samme felter i samme rækkefølge som Python-serveren.

use chrono::{Days, NaiveDate, Utc};
use chrono_tz::Europe::Copenhagen;
use serde::Serialize;
use spotpris_core::features::{MissingPrices, features_for_date};
use spotpris_core::prices::Price;

use crate::store::LoadedModel;

pub const AREA: &str = "DK1";

#[derive(Serialize)]
pub struct Prediction {
    area: &'static str,
    date: NaiveDate,
    model_version: String,
    /// Sandt, når modellen har trænet på datoen; så siger tallene intet om, hvor god den er.
    in_sample: bool,
    hours: Vec<Hour>,
}

#[derive(Serialize)]
struct Hour {
    hour_utc: String,
    hour_dk: u32,
    price_eur: f64,
    /// Bliver til `null`, når prisen samme time dagen før ikke findes.
    baseline_eur: Option<f64>,
}

/// I morgen i dansk tid, uanset containerens tidszone.
pub fn tomorrow() -> NaiveDate {
    Utc::now().with_timezone(&Copenhagen).date_naive() + Days::new(1)
}

/// Kun præcis `YYYY-MM-DD` med år 1900-2200. Længere ude løber datoregningen over.
pub fn parse_date(text: &str) -> Option<NaiveDate> {
    let bytes = text.as_bytes();
    let well_formed = bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !well_formed {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    if !(1900..=2200).contains(&year) {
        return None;
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

pub fn predict_day(
    model: &LoadedModel,
    prices: &[Price],
    date: NaiveDate,
) -> Result<Prediction, MissingPrices> {
    let hours = features_for_date(prices, date)?
        .iter()
        .map(|row| Hour {
            hour_utc: row.hour_utc.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            hour_dk: row.hour_dk(),
            price_eur: model.trees.predict(&row.features),
            baseline_eur: Some(row.price_d1()).filter(|price| !price.is_nan()),
        })
        .collect();
    Ok(Prediction {
        area: AREA,
        date,
        model_version: model.version.clone(),
        in_sample: date <= model.train_end,
        hours,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_full_iso_dates_in_range_are_accepted() {
        assert!(parse_date("2026-02-28").is_some());
        for text in [
            "",
            "i-morgen",
            "2025-13-01",
            "2025-02-30",
            "20250915",
            "2025-W38-1",
            "9999-12-31",
            "1899-12-31",
            "2025-9-15",
            "+025-09-15",
            " 2025-09-15",
            "2025-09-15 ",
        ] {
            assert_eq!(parse_date(text), None, "{text:?}");
        }
    }
}
