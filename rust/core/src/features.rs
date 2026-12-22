//! Modellens input. Skal give præcis det samme som `model/src/spotpris_model/features.py`;
//! testene nederst sammenligner med facitfilerne i `fixtures/features/`.

use std::collections::HashSet;
use std::fmt;

use chrono::{DateTime, Datelike, Days, NaiveDate, TimeDelta, Utc};

use crate::prices::Price;
use crate::time::{local_date, local_hour, local_midnight_utc};

/// Features i den faste rækkefølge fra kontrakten.
pub const FEATURES: [&str; 9] = [
    "hour_dk", "weekday", "month", "holiday", "price_d1", "price_d7", "d1_mean", "d1_min", "d1_max",
];

/// Features for én time. `NaN` betyder, at værdien mangler.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub hour_utc: DateTime<Utc>,
    pub features: [f64; FEATURES.len()],
}

impl Row {
    /// Klokketimen i Danmark.
    pub fn hour_dk(&self) -> u32 {
        self.features[0] as u32
    }

    /// Prisen samme time dagen før: det er også baseline-forudsigelsen.
    pub fn price_d1(&self) -> f64 {
        self.features[4]
    }
}

/// Priserne for dagen før mangler helt eller delvist.
#[derive(Debug)]
pub struct MissingPrices {
    pub date: NaiveDate,
}

impl fmt::Display for MissingPrices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "mangler priser for {}", self.date)
    }
}

impl std::error::Error for MissingPrices {}

/// Påskedag i den gregorianske kalender (den anonyme algoritme, "Meeus/Jones/Butcher").
fn easter(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32)
        .expect("påskedag er altid en gyldig dato i marts eller april")
}

/// Danske helligdage i et år.
pub fn danish_holidays(year: i32) -> HashSet<NaiveDate> {
    let fixed = [(1, 1), (12, 25), (12, 26)];
    let mut days: HashSet<NaiveDate> = fixed
        .iter()
        .filter_map(|&(month, day)| NaiveDate::from_ymd_opt(year, month, day))
        .collect();

    // Skærtorsdag, langfredag, påske, Kristi himmelfart og pinse.
    let easter_day = easter(year);
    let mut offsets = vec![-3, -2, 0, 1, 39, 49, 50];
    if year <= 2023 {
        offsets.push(26); // store bededag, afskaffet fra 2024
    }
    days.extend(offsets.into_iter().map(|n| easter_day + TimeDelta::days(n)));
    days
}

/// UTC-starttider for timerne i et dansk døgn: 23, 24 eller 25 stk.
pub fn local_hours(day: NaiveDate) -> Vec<DateTime<Utc>> {
    let start = local_midnight_utc(day);
    let end = local_midnight_utc(day + Days::new(1));
    let mut hours = Vec::with_capacity(25);
    let mut hour = start;
    while hour < end {
        hours.push(hour);
        hour += TimeDelta::hours(1);
    }
    hours
}

/// Gennemsnit med kompenseret summation (Kahan). pandas regner sådan, og vi vil have de samme
/// bits som Python, så en værdi tæt på en tærskel går samme vej i træerne. Ingen tal giver NaN.
fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0;
    let mut lost = 0.0;
    let mut count = 0;
    for value in values {
        let corrected = value - lost;
        let next = sum + corrected;
        lost = (next - sum) - corrected;
        sum = next;
        count += 1;
    }
    if count == 0 {
        f64::NAN
    } else {
        sum / f64::from(count)
    }
}

/// Features for alle timer på `day` ud fra priser til og med dagen før.
///
/// `prices` skal være sorteret stigende, sådan som `prices::read_prices` leverer dem.
pub fn features_for_date(prices: &[Price], day: NaiveDate) -> Result<Vec<Row>, MissingPrices> {
    let hours = local_hours(day);
    let day_before = day - Days::new(1);
    let week_before = day - Days::new(7);

    // Alt fra den forudsagte dag og frem skæres væk her, så det slet ikke kan lække.
    let first = local_midnight_utc(day - Days::new(8));
    let start = prices.partition_point(|p| p.hour_utc < first);
    let end = prices.partition_point(|p| p.hour_utc < local_midnight_utc(day));
    // (dansk dato, dansk klokketime, pris). NaN springes over ligesom i Python.
    let known: Vec<(NaiveDate, u32, f64)> = prices[start..end]
        .iter()
        .filter(|p| !p.price_eur.is_nan())
        .map(|p| (local_date(p.hour_utc), local_hour(p.hour_utc), p.price_eur))
        .collect();

    // Hver eneste time dagen før skal have en pris.
    let has_price = |hour: DateTime<Utc>| {
        prices[start..end]
            .binary_search_by_key(&hour, |p| p.hour_utc)
            .is_ok_and(|i| !prices[start + i].price_eur.is_nan())
    };
    if !local_hours(day_before).into_iter().all(has_price) {
        return Err(MissingPrices { date: day_before });
    }

    // Prisen på samme lokale time en tidligere dag. Om efteråret findes kl. 02 to gange
    // (gennemsnit), om foråret slet ikke (NaN).
    let price_at = |date: NaiveDate, hour: u32| {
        let same_hour = known.iter().filter(|k| k.0 == date && k.1 == hour);
        mean(same_hour.map(|k| k.2))
    };

    let yesterday = || known.iter().filter(|k| k.0 == day_before).map(|k| k.2);
    let d1_mean = mean(yesterday());
    let d1_min = yesterday().fold(f64::NAN, f64::min);
    let d1_max = yesterday().fold(f64::NAN, f64::max);

    let weekday = f64::from(day.weekday().num_days_from_monday());
    let month = f64::from(day.month());
    let holiday = if danish_holidays(day.year()).contains(&day) {
        1.0
    } else {
        0.0
    };

    let rows = hours
        .into_iter()
        .map(|hour_utc| {
            let hour = local_hour(hour_utc);
            Row {
                hour_utc,
                features: [
                    f64::from(hour),
                    weekday,
                    month,
                    holiday,
                    price_at(day_before, hour),
                    price_at(week_before, hour),
                    d1_mean,
                    d1_min,
                    d1_max,
                ],
            }
        })
        .collect();
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        date: NaiveDate,
        prices: Vec<FixturePrice>,
        rows: Vec<FixtureRow>,
    }

    #[derive(Deserialize)]
    struct FixturePrice {
        hour_utc: DateTime<Utc>,
        price_eur: f64,
    }

    #[derive(Deserialize)]
    struct FixtureRow {
        hour_utc: DateTime<Utc>,
        features: Vec<Option<f64>>,
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn every_fixture_from_python_is_reproduced() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/features");
        let mut files = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let text = fs::read_to_string(&path).unwrap();
            let fixture: Fixture = serde_json::from_str(&text).unwrap();
            let prices: Vec<Price> = fixture
                .prices
                .iter()
                .map(|p| Price {
                    hour_utc: p.hour_utc,
                    price_eur: p.price_eur,
                })
                .collect();

            let rows = features_for_date(&prices, fixture.date).unwrap();

            assert_eq!(rows.len(), fixture.rows.len(), "{path:?}");
            for (row, expected) in rows.iter().zip(&fixture.rows) {
                assert_eq!(row.hour_utc, expected.hour_utc, "{path:?}");
                assert_eq!(expected.features.len(), FEATURES.len(), "{path:?}");
                for (i, (&got, &want)) in row.features.iter().zip(&expected.features).enumerate() {
                    let ok = match want {
                        None => got.is_nan(),
                        Some(want) => (got - want).abs() <= 1e-9,
                    };
                    let name = FEATURES[i];
                    assert!(ok, "{path:?} {} {name}: {got} mod {want:?}", row.hour_utc);
                }
            }
            files += 1;
        }
        assert!(files >= 9, "fandt kun {files} facitfiler");
    }

    #[test]
    fn easter_dates_are_correct() {
        for (year, month, day) in [
            (1943, 4, 25), // seneste mulige
            (2019, 4, 21),
            (2024, 3, 31),
            (2026, 4, 5),
            (2038, 4, 25),
            (2160, 3, 23),
        ] {
            assert_eq!(easter(year), date(year, month, day));
        }
    }

    #[test]
    fn great_prayer_day_is_a_holiday_until_2023() {
        assert!(danish_holidays(2023).contains(&date(2023, 5, 5)));
        assert!(!danish_holidays(2024).contains(&date(2024, 4, 26)));
    }

    #[test]
    fn a_missing_hour_the_day_before_is_an_error() {
        let day = date(2026, 6, 2);
        let mut prices: Vec<Price> = local_hours(date(2026, 6, 1))
            .into_iter()
            .map(|hour_utc| Price {
                hour_utc,
                price_eur: 1.0,
            })
            .collect();
        assert!(features_for_date(&prices, day).is_ok());

        prices.remove(5);

        let error = features_for_date(&prices, day).unwrap_err();
        assert_eq!(error.to_string(), "mangler priser for 2026-06-01");
    }

    #[test]
    fn no_date_the_api_accepts_makes_the_calculation_panic() {
        let mut day = date(1900, 1, 1);
        while day <= date(2200, 12, 31) {
            assert!(features_for_date(&[], day).is_err());
            day = day + Days::new(1);
        }
    }
}
