//! Beviset for hele motoren: priserne fra en dato og frem kan være hvad som helst, uden at
//! noget trænet eller forudsagt før den dato ændrer sig.

use std::path::Path;

use chrono::{NaiveDate, TimeDelta};
use spotpris_backtest::history::History;
use spotpris_backtest::leak;
use spotpris_backtest::walk::{self, Window};
use spotpris_core::model::Model;
use spotpris_core::prices::Price;
use spotpris_core::time::{local_date, local_midnight_utc};

fn date(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).unwrap()
}

/// Timepriser fra 1. januar til 1. maj 2026 med et døgnmønster.
fn prices() -> Vec<Price> {
    let start = local_midnight_utc(date(1, 1));
    let end = local_midnight_utc(date(5, 1));
    (0..(end - start).num_hours())
        .map(|n| Price {
            hour_utc: start + TimeDelta::hours(n),
            price_eur: ((n * 37) % 101) as f64,
        })
        .collect()
}

fn fixture_model() -> Model {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/model/model.json");
    Model::load(&path).unwrap()
}

fn poisoned_from(day: NaiveDate) -> Vec<Price> {
    let mut all = prices();
    for price in &mut all {
        if local_date(price.hour_utc) >= day {
            price.price_eur = 9999.0;
        }
    }
    all
}

/// Kører vinduerne og gemmer, hvad træneren fik at se.
fn run(history: &History) -> (Vec<walk::WindowResult>, Vec<Vec<Price>>) {
    let mut seen = Vec::new();
    let results = walk::windows(date(2, 1), date(4, 30), 1)
        .unwrap()
        .into_iter()
        .map(|window| {
            walk::run_window(history, window, &mut |known| {
                seen.push(known.prices().to_vec());
                Ok(fixture_model())
            })
            .unwrap()
        })
        .collect();
    (results, seen)
}

#[test]
fn the_trainer_only_sees_prices_from_before_its_window() {
    let (results, seen) = run(&History::new(prices()));

    assert_eq!(results.len(), 3);
    for (result, prices) in results.iter().zip(&seen) {
        let last = local_date(prices.last().unwrap().hour_utc);
        assert!(last < result.window.start);
        assert_eq!(last, result.train_end);
    }
}

#[test]
fn forecasts_do_not_depend_on_the_future() {
    let change = date(3, 15);
    let (honest, honest_seen) = run(&History::new(prices()));
    let (poisoned, poisoned_seen) = run(&History::new(poisoned_from(change)));

    // Februar og marts trænes før ændringen: samme træningsdata.
    assert_eq!(honest_seen[..2], poisoned_seen[..2]);
    for (a, b) in honest.iter().zip(&poisoned) {
        for (x, y) in a.days.iter().zip(&b.days) {
            let forecasts = |day: &walk::Day| {
                day.hours
                    .iter()
                    .map(|h| [h.model, h.d1, h.d7])
                    .collect::<Vec<_>>()
            };
            // Dagen for ændringen er med: dens egne priser må ikke indgå.
            if x.date <= change {
                assert_eq!(forecasts(x), forecasts(y), "{}", x.date);
            }
        }
    }
    // Kontrol af testen selv: dagen efter ændringen bruger de nye priser.
    let day = |results: &[walk::WindowResult], date: NaiveDate| {
        let mut days = results.iter().flat_map(|r| &r.days);
        days.find(|d| d.date == date).unwrap().clone()
    };
    let after = date(3, 16);
    assert_ne!(
        day(&honest, after).hours[0].d1,
        day(&poisoned, after).hours[0].d1
    );
}

#[test]
fn the_leaking_variant_does_see_the_test_period() {
    let history = History::new(prices());
    let window = Window {
        start: date(3, 1),
        end: date(3, 31),
    };
    let mut last_seen = None;

    let cheated = leak::run_window(&history, window, &mut |prices| {
        last_seen = prices.last().map(|p| local_date(p.hour_utc));
        Ok(fixture_model())
    })
    .unwrap();

    assert_eq!(last_seen, Some(window.end));
    assert_eq!(cheated.0.len(), 31);
}

#[test]
fn windows_follow_calendar_months() {
    let windows = walk::windows(date(1, 15), date(3, 10), 1).unwrap();

    let dates: Vec<_> = windows.iter().map(|w| (w.start, w.end)).collect();
    assert_eq!(
        dates,
        [
            (date(1, 15), date(1, 31)),
            (date(2, 1), date(2, 28)),
            (date(3, 1), date(3, 10)),
        ]
    );
    assert!(walk::windows(date(3, 1), date(2, 1), 1).is_err());
    assert!(walk::windows(date(1, 1), date(2, 1), 0).is_err());
}
