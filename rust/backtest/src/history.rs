//! Værnet mod look-ahead.
//!
//! [`History`] ejer alle priser, men dens liste er privat. Den ærlige del af motoren får kun en
//! [`KnownPrices`] for en leveringsdag D, og den indeholder kun priser for danske datoer før D:
//! det, man kendte kl. 12 dagen før. (Priserne for D-1 blev offentliggjort på D-2.)
//!
//! En `KnownPrices` kan ikke bygges udenom. Det her kan altså ikke oversættes:
//!
//! ```compile_fail
//! use chrono::NaiveDate;
//! use spotpris_backtest::history::KnownPrices;
//!
//! let day = NaiveDate::MIN;
//! let cheat = KnownPrices { day, prices: &[] };
//! ```
//!
//! Og `History` udleverer ikke sin liste:
//!
//! ```compile_fail
//! use spotpris_backtest::history::History;
//!
//! let history = History::new(Vec::new());
//! let all = history.prices;
//! ```
//!
//! Begrænsningen: typerne kan ikke forhindre, at nogen læser prisfilen direkte, eller kalder
//! [`History::deliberate_leak_through`]. Det sidste har et navn, der er svært at overse.

use chrono::{Days, NaiveDate};
use spotpris_core::features::{MissingPrices, Row, features_for_date, local_hours};
use spotpris_core::prices::Price;
use spotpris_core::time::{local_date, local_midnight_utc};

/// Hele prishistorikken, sorteret stigende (sådan som `read_prices` leverer den).
pub struct History {
    prices: Vec<Price>,
}

/// Det, der var kendt kl. 12 dagen før leveringsdagen `day`.
pub struct KnownPrices<'a> {
    day: NaiveDate,
    prices: &'a [Price],
}

impl History {
    pub fn new(prices: Vec<Price>) -> History {
        History { prices }
    }

    /// Priserne, som de så ud, da `day` skulle forudsiges.
    pub fn known_before(&self, day: NaiveDate) -> KnownPrices<'_> {
        let cutoff = local_midnight_utc(day);
        let end = self.prices.partition_point(|p| p.hour_utc < cutoff);
        KnownPrices {
            day,
            prices: &self.prices[..end],
        }
    }

    /// Facit for `day`, én pris pr. dansk time. `None`, hvis en time mangler.
    /// Bruges kun til at give karakter, aldrig som input til en forudsigelse.
    pub fn actual_prices(&self, day: NaiveDate) -> Option<Vec<f64>> {
        local_hours(day)
            .into_iter()
            .map(|hour| {
                let index = self.prices.binary_search_by_key(&hour, |p| p.hour_utc);
                index.ok().map(|i| self.prices[i].price_eur)
            })
            .collect()
    }

    /// Den sidste danske dato, hvor alle timer har en pris.
    pub fn last_complete_day(&self) -> Option<NaiveDate> {
        let mut day = local_date(self.prices.last()?.hour_utc);
        while self.actual_prices(day).is_none() {
            day = day - Days::new(1);
            if day < local_date(self.prices.first()?.hour_utc) {
                return None;
            }
        }
        Some(day)
    }

    /// **SNYD.** Priser til og med `last_day`, også hvis de ligger i den periode, der skal
    /// testes. Findes kun, så [`crate::leak`] kan vise, hvad look-ahead gør ved tallene.
    pub fn deliberate_leak_through(&self, last_day: NaiveDate) -> &[Price] {
        self.known_before(last_day + Days::new(1)).prices
    }
}

impl<'a> KnownPrices<'a> {
    /// Leveringsdagen, der skal forudsiges.
    pub fn day(&self) -> NaiveDate {
        self.day
    }

    /// Alle kendte priser, fx til træning.
    pub fn prices(&self) -> &'a [Price] {
        self.prices
    }

    /// Den sidste danske dato med en kendt pris: det seneste, en model kan være trænet på.
    pub fn last_known_date(&self) -> Option<NaiveDate> {
        self.prices.last().map(|p| local_date(p.hour_utc))
    }

    /// Modellens input for leveringsdagen. Man kan ikke bede om en anden dag.
    pub fn features(&self) -> Result<Vec<Row>, MissingPrices> {
        features_for_date(self.prices, self.day)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    fn date(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    /// Timepriser fra 1. marts til og med 10. april 2026, hen over skiftet til sommertid.
    fn prices() -> Vec<Price> {
        let start = local_midnight_utc(date(3, 1));
        let end = local_midnight_utc(date(4, 11));
        (0..(end - start).num_hours())
            .map(|n| Price {
                hour_utc: start + TimeDelta::hours(n),
                price_eur: n as f64,
            })
            .collect()
    }

    #[test]
    fn nothing_from_the_delivery_day_or_later_is_handed_out() {
        let history = History::new(prices());

        let mut day = date(3, 9);
        while day <= date(4, 10) {
            let known = history.known_before(day);
            assert!(known.prices().iter().all(|p| local_date(p.hour_utc) < day));
            // Men hele D-1 er med.
            assert_eq!(known.last_known_date(), Some(day - Days::new(1)));
            assert!(known.features().is_ok());
            day = day + Days::new(1);
        }
    }

    #[test]
    fn changing_the_future_changes_nothing() {
        let day = date(3, 30);
        let honest = History::new(prices());
        let mut poisoned = prices();
        for price in &mut poisoned {
            if local_date(price.hour_utc) >= day {
                price.price_eur = 9999.0;
            }
        }
        let poisoned = History::new(poisoned);

        let a = honest.known_before(day);
        let b = poisoned.known_before(day);

        assert_eq!(a.prices(), b.prices());
        for (x, y) in a.features().unwrap().iter().zip(b.features().unwrap()) {
            assert_eq!(x.features.map(f64::to_bits), y.features.map(f64::to_bits));
        }
        // Facit ændrer sig derimod, så testen ville opdage en lækage.
        assert_ne!(honest.actual_prices(day), poisoned.actual_prices(day));
    }

    #[test]
    fn a_day_with_a_missing_hour_has_no_actual_prices() {
        let mut all = prices();
        all.pop();
        let history = History::new(all);

        assert_eq!(history.actual_prices(date(4, 10)), None);
        assert_eq!(history.last_complete_day(), Some(date(4, 9)));
        assert_eq!(history.actual_prices(date(3, 29)).unwrap().len(), 23);
    }
}
