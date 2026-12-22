//! Et meget simpelt batteri, som gør forudsigelsesfejl til euro. **Ikke en handelsstrategi:**
//! ingen tariffer, afgifter, slid, budstrategi eller påvirkning af prisen.
//!
//! - Højst 1 MWh købes og højst 0,5 MW, altså to timers opladning om dagen.
//! - 90 % af det købte kan sælges igen (0,9 MWh, 0,45 MWh i hver af to timer).
//! - Højst én cyklus i døgnet: al opladning ligger før al afladning, og batteriet er tomt
//!   ved midnat.
//! - Timerne vælges ud fra forudsigelsen. Afregningen sker med de rigtige priser.

/// MWh købt i en opladningstime.
const BUY: f64 = 0.5;
/// MWh solgt i en afladningstime: 90 % af det købte.
const SELL: f64 = 0.45;
/// Timer med opladning (og med afladning) i døgnet.
const HOURS: usize = 2;

/// Hvilke timer der lades og aflades (indeks i døgnet).
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub charge: Vec<usize>,
    pub discharge: Vec<usize>,
}

/// Den bedste plan, hvis priserne bliver som `forecast`. Står batteriet bedst stille, er
/// planen tom.
pub fn plan(forecast: &[f64]) -> Plan {
    let mut best = Plan::default();
    let mut best_profit = 0.0;
    // Prøv hvert skæringspunkt: lad før det, aflad fra og med det.
    for split in 1..forecast.len() {
        let mut cheap: Vec<usize> = (0..split).collect();
        cheap.sort_by(|&a, &b| forecast[a].total_cmp(&forecast[b]));
        let mut dear: Vec<usize> = (split..forecast.len()).collect();
        dear.sort_by(|&a, &b| forecast[b].total_cmp(&forecast[a]));

        // Billigste time parres med dyreste, næstbilligste med næstdyreste. Et par tages kun
        // med, hvis det giver overskud, så en halv cyklus er også mulig.
        let mut candidate = Plan::default();
        let mut profit = 0.0;
        for (&low, &high) in cheap.iter().zip(&dear).take(HOURS) {
            let gain = SELL * forecast[high] - BUY * forecast[low];
            if gain > 0.0 {
                candidate.charge.push(low);
                candidate.discharge.push(high);
                profit += gain;
            }
        }
        if profit > best_profit {
            best_profit = profit;
            best = candidate;
        }
    }
    best
}

/// Overskuddet i EUR, når planen afregnes med de rigtige priser.
pub fn settle(plan: &Plan, actual: &[f64]) -> f64 {
    let sold: f64 = plan.discharge.iter().map(|&i| SELL * actual[i]).sum();
    let bought: f64 = plan.charge.iter().map(|&i| BUY * actual[i]).sum();
    sold - bought
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn buys_cheap_and_sells_dear_in_that_order() {
        let prices = [50.0, 10.0, 20.0, 60.0, 100.0, 90.0];
        let chosen = plan(&prices);

        assert_eq!(chosen.charge, [1, 2]);
        assert_eq!(chosen.discharge, [4, 5]);
        assert!(close(settle(&chosen, &prices), 0.45 * 190.0 - 0.5 * 30.0));
    }

    #[test]
    fn never_sells_before_it_has_bought() {
        // Faldende priser: der er intet at tjene.
        let falling = [100.0, 90.0, 80.0, 70.0];
        assert_eq!(plan(&falling), Plan::default());
        assert_eq!(settle(&plan(&falling), &falling), 0.0);
    }

    #[test]
    fn a_spread_smaller_than_the_loss_is_left_alone() {
        assert_eq!(plan(&[100.0, 100.0, 109.0, 109.0]), Plan::default());
    }

    #[test]
    fn only_the_profitable_half_is_traded() {
        let chosen = plan(&[10.0, 95.0, 100.0, 99.0]);
        assert_eq!(chosen.charge, [0]);
        assert_eq!(chosen.discharge, [2]);
    }

    #[test]
    fn a_wrong_forecast_can_lose_money() {
        let chosen = plan(&[10.0, 10.0, 90.0, 90.0]);
        assert!(settle(&chosen, &[90.0, 90.0, 10.0, 10.0]) < 0.0);
    }

    #[test]
    fn nothing_beats_knowing_the_prices() {
        let mut random = crate::stats::Random::new(7);
        for _ in 0..200 {
            let actual: Vec<f64> = (0..24).map(|_| random.unit() * 200.0 - 50.0).collect();
            let forecast: Vec<f64> = (0..24).map(|_| random.unit() * 200.0 - 50.0).collect();
            let perfect = settle(&plan(&actual), &actual);
            assert!(perfect + 1e-9 >= settle(&plan(&forecast), &actual));
        }
    }
}
