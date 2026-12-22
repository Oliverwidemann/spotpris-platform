//! Træerne fra `model.json`. Formatet står i `docs/kontrakter.md`.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::features::FEATURES;

#[derive(Debug, Deserialize)]
struct Node {
    is_leaf: bool,
    feature: usize,
    threshold: f64,
    left: usize,
    right: usize,
    missing_left: bool,
    value: f64,
}

/// En gradient boosting-model: en startværdi plus en liste af beslutningstræer.
#[derive(Debug, Deserialize)]
pub struct Model {
    format_version: u32,
    features: Vec<String>,
    baseline: f64,
    trees: Vec<Vec<Node>>,
}

impl Model {
    /// Læser og kontrollerer en `model.json`.
    pub fn load(path: &Path) -> Result<Model> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("kan ikke læse {}", path.display()))?;
        Model::from_json(&text).with_context(|| format!("fejl i {}", path.display()))
    }

    pub fn from_json(text: &str) -> Result<Model> {
        let model: Model = serde_json::from_str(text).context("ikke en gyldig model")?;
        model.check()?;
        Ok(model)
    }

    /// Efter dette tjek kan `predict` hverken læse uden for et array eller køre i ring.
    fn check(&self) -> Result<()> {
        ensure!(
            self.format_version == 1,
            "ukendt format_version {}",
            self.format_version
        );
        ensure!(self.features == FEATURES, "forkerte features i modellen");
        for tree in &self.trees {
            ensure!(!tree.is_empty(), "et træ uden knuder");
            for (i, node) in tree.iter().enumerate() {
                if node.is_leaf {
                    continue;
                }
                ensure!(node.feature < FEATURES.len(), "ukendt feature i en knude");
                // Børn står altid efter deres forælder.
                for child in [node.left, node.right] {
                    ensure!(child > i && child < tree.len(), "ugyldig barneknude");
                }
            }
        }
        Ok(())
    }

    /// Forudsigelsen for én række features: `baseline` plus bladværdien fra hvert træ.
    pub fn predict(&self, features: &[f64; FEATURES.len()]) -> f64 {
        let mut total = self.baseline;
        for tree in &self.trees {
            let mut node = &tree[0];
            while !node.is_leaf {
                let x = features[node.feature];
                let go_left = if x.is_nan() {
                    node.missing_left
                } else {
                    x <= node.threshold
                };
                node = &tree[if go_left { node.left } else { node.right }];
            }
            total += node.value;
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        features: Vec<Option<f64>>,
        prediction: f64,
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/model")
            .join(name)
    }

    #[test]
    fn predictions_match_scikit_learn() {
        let model = Model::load(&fixture("model.json")).unwrap();
        let text = fs::read_to_string(fixture("cases.json")).unwrap();
        let cases: Cases = serde_json::from_str(&text).unwrap();
        assert!(!cases.cases.is_empty());

        for (i, case) in cases.cases.iter().enumerate() {
            let values: Vec<f64> = case
                .features
                .iter()
                .map(|v| v.unwrap_or(f64::NAN))
                .collect();
            let got = model.predict(&values.try_into().unwrap());
            assert!(
                (got - case.prediction).abs() <= 1e-9,
                "sag {i}: {got} mod {}",
                case.prediction
            );
        }
    }

    #[test]
    fn a_tree_that_loops_is_rejected() {
        let text = fs::read_to_string(fixture("model.json")).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        json["trees"][0][0]["left"] = 0.into();

        assert!(Model::from_json(&json.to_string()).is_err());
    }
}
