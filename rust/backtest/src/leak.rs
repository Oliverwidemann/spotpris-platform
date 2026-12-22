//! **SNYD MED VILJE.** Her trænes modellen på priser fra den periode, den bagefter bedømmes på.
//! Tallene viser, hvor meget for godt det ser ud. De må aldrig blandes med de rigtige, og derfor
//! har de deres egen type, deres egne kolonnenavne og deres egen mappe.

use anyhow::{Context, Result};
use chrono::Days;
use spotpris_core::model::Model;
use spotpris_core::prices::Price;

use crate::history::History;
use crate::walk::{Day, Window, score_day};

/// Dage bedømt med en model, der har set facit.
pub struct CheatedDays(pub Vec<Day>);

/// Modellen for vinduet trænes til og med vinduets sidste dag, altså inklusive facit.
/// Features er stadig ærlige; det er kun træningsdata, der lækker.
pub fn run_window(
    history: &History,
    window: Window,
    train: &mut dyn FnMut(&[Price]) -> Result<Model>,
) -> Result<CheatedDays> {
    let model = train(history.deliberate_leak_through(window.end))
        .with_context(|| format!("snydetræning til {}", window.end))?;
    Ok(score(history, window, &model))
}

/// Bedømmer en model, der allerede er trænet (fx på hele historikken), på et vindue.
pub fn score(history: &History, window: Window, model: &Model) -> CheatedDays {
    let mut days = Vec::new();
    let mut date = window.start;
    while date <= window.end {
        days.extend(score_day(history, model, &history.known_before(date)));
        date = date + Days::new(1);
    }
    CheatedDays(days)
}
