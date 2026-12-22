//! Fra API'ets JSON til timepriser.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, NaiveDateTime, Timelike, Utc};
use serde::Deserialize;
use spotpris_core::prices::Price;

#[derive(Deserialize)]
struct Response<T> {
    /// Antal rækker, API'et fandt. Bruges til at opdage afkortede svar.
    total: Option<usize>,
    records: Vec<T>,
}

#[derive(Deserialize)]
struct HourRecord {
    #[serde(rename = "HourUTC")]
    time: NaiveDateTime,
    #[serde(rename = "SpotPriceEUR")]
    price: Option<f64>,
}

#[derive(Deserialize)]
struct QuarterRecord {
    #[serde(rename = "TimeUTC")]
    time: NaiveDateTime,
    #[serde(rename = "DayAheadPriceEUR")]
    price: Option<f64>,
}

/// Timepriser plus det, der ikke kunne blive til en timepris.
#[derive(Debug, Default)]
pub struct Parsed {
    pub prices: Vec<Price>,
    /// Timer, hvor API'et har en række uden pris.
    pub null_hours: Vec<DateTime<Utc>>,
    /// Timer med færre end 4 kvarterer, og hvor mange de havde.
    pub incomplete_hours: Vec<(DateTime<Utc>, usize)>,
}

fn records<T: for<'de> Deserialize<'de>>(json: &str) -> Result<Vec<T>> {
    let response: Response<T> =
        serde_json::from_str(json).context("uventet svar fra Energi Data Service")?;
    if let Some(total) = response.total {
        ensure!(
            total == response.records.len(),
            "svaret er afkortet: {} af {total} rækker",
            response.records.len()
        );
    }
    Ok(response.records)
}

/// `Elspotprices`: én række pr. time.
pub fn hourly(json: &str) -> Result<Parsed> {
    let mut hours: BTreeMap<DateTime<Utc>, Option<f64>> = BTreeMap::new();
    for record in records::<HourRecord>(json)? {
        let time = record.time.and_utc();
        ensure!(
            time.minute() == 0 && time.second() == 0,
            "{time} er ikke en hel time"
        );
        ensure!(
            hours.insert(time, record.price).is_none(),
            "API'et har {time} to gange"
        );
    }

    let mut parsed = Parsed::default();
    for (hour_utc, price) in hours {
        match price {
            Some(price_eur) => parsed.prices.push(Price {
                hour_utc,
                price_eur,
            }),
            None => parsed.null_hours.push(hour_utc),
        }
    }
    Ok(parsed)
}

/// Afrunder til 8 decimaler. Kvartererne har højst 6, så gennemsnittet af fire har højst 8,
/// og afrundingen fjerner kun støj fra float-regningen. Python-importen gør det samme,
/// så de to filer bliver bit-ens.
fn round_price(value: f64) -> f64 {
    (value * 1e8).round() / 1e8
}

/// `DayAheadPrices`: fire kvarterer pr. time, som bliver til et gennemsnit.
pub fn quarterly(json: &str) -> Result<Parsed> {
    let mut quarters: BTreeMap<DateTime<Utc>, Option<f64>> = BTreeMap::new();
    for record in records::<QuarterRecord>(json)? {
        let time = record.time.and_utc();
        ensure!(
            time.minute() % 15 == 0 && time.second() == 0,
            "{time} er ikke et kvarter"
        );
        ensure!(
            quarters.insert(time, record.price).is_none(),
            "API'et har {time} to gange"
        );
    }

    let mut hours: BTreeMap<DateTime<Utc>, Vec<Option<f64>>> = BTreeMap::new();
    for (time, price) in quarters {
        let hour = time - chrono::Duration::minutes(i64::from(time.minute()));
        hours.entry(hour).or_default().push(price);
    }

    let mut parsed = Parsed::default();
    for (hour_utc, values) in hours {
        if values.iter().any(Option::is_none) {
            parsed.null_hours.push(hour_utc);
        } else if values.len() < 4 {
            parsed.incomplete_hours.push((hour_utc, values.len()));
        } else {
            let sum: f64 = values.iter().flatten().sum();
            parsed.prices.push(Price {
                hour_utc,
                price_eur: round_price(sum / 4.0),
            });
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quarter(time: &str, price: &str) -> String {
        format!(r#"{{"TimeUTC":"{time}","DayAheadPriceEUR":{price}}}"#)
    }

    fn response(rows: &[String]) -> String {
        format!(
            r#"{{"total":{},"records":[{}]}}"#,
            rows.len(),
            rows.join(",")
        )
    }

    #[test]
    fn hourly_rows_are_sorted_and_nulls_reported() {
        let json = r#"{"records":[
            {"HourUTC":"2025-01-01T01:00:00","SpotPriceEUR":2.5,"SpotPriceDKK":18.6},
            {"HourUTC":"2025-01-01T00:00:00","SpotPriceEUR":1.5},
            {"HourUTC":"2025-01-01T02:00:00","SpotPriceEUR":null}]}"#;

        let parsed = hourly(json).unwrap();

        let values: Vec<f64> = parsed.prices.iter().map(|p| p.price_eur).collect();
        assert_eq!(values, [1.5, 2.5]);
        assert_eq!(parsed.null_hours.len(), 1);
    }

    #[test]
    fn four_quarters_become_their_average() {
        // Nyeste først, som API'et svarer.
        let rows = [
            quarter("2025-12-01T00:45:00", "4"),
            quarter("2025-12-01T00:30:00", "3"),
            quarter("2025-12-01T00:15:00", "2"),
            quarter("2025-12-01T00:00:00", "-1"),
        ];

        let parsed = quarterly(&response(&rows)).unwrap();

        assert_eq!(parsed.prices.len(), 1);
        assert_eq!(parsed.prices[0].price_eur, 2.0);
        assert_eq!(
            parsed.prices[0].hour_utc.to_rfc3339(),
            "2025-12-01T00:00:00+00:00"
        );
    }

    #[test]
    fn averages_are_rounded_to_8_decimals() {
        let rows = ["134.229996", "144.259995", "159.839996", "0.000001"]
            .iter()
            .enumerate()
            .map(|(i, price)| quarter(&format!("2025-12-01T00:{:02}:00", i * 15), price))
            .collect::<Vec<_>>();

        let parsed = quarterly(&response(&rows)).unwrap();

        assert_eq!(parsed.prices[0].price_eur, 109.582497);
    }

    #[test]
    fn incomplete_and_null_hours_are_not_averaged() {
        let rows = [
            quarter("2025-12-01T00:00:00", "1"),
            quarter("2025-12-01T00:15:00", "1"),
            quarter("2025-12-01T00:30:00", "1"),
            quarter("2025-12-01T01:00:00", "1"),
            quarter("2025-12-01T01:15:00", "null"),
            quarter("2025-12-01T01:30:00", "1"),
            quarter("2025-12-01T01:45:00", "1"),
        ];

        let parsed = quarterly(&response(&rows)).unwrap();

        assert!(parsed.prices.is_empty());
        assert_eq!(parsed.incomplete_hours[0].1, 3);
        assert_eq!(parsed.null_hours.len(), 1);
    }

    #[test]
    fn duplicates_and_truncated_answers_are_errors() {
        let row = quarter("2025-12-01T00:00:00", "1");
        assert!(quarterly(&response(&[row.clone(), row.clone()])).is_err());
        let truncated = format!(r#"{{"total":2,"records":[{row}]}}"#);
        assert!(quarterly(&truncated).is_err());
    }
}
