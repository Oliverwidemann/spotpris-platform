//! Model og priser i hukommelsen, genindlæst når filerne ændrer sig.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::Deserialize;
use spotpris_core::model::Model;
use spotpris_core::prices::{Price, price_path, read_prices};

use crate::mae::{Mae, rolling_mae};
use crate::predict::AREA;

/// Modellen og de oplysninger fra `meta.json`, som svarene har brug for.
pub struct LoadedModel {
    pub trees: Model,
    pub version: String,
    pub train_end: NaiveDate,
}

#[derive(Deserialize)]
struct Pointer {
    version: String,
}

#[derive(Deserialize)]
struct Meta {
    version: String,
    train_end: NaiveDate,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text =
        fs::read_to_string(path).with_context(|| format!("kan ikke læse {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("fejl i {}", path.display()))
}

fn load_model(models: &Path) -> Result<LoadedModel> {
    // Pegefilen læses én gang, så model og metadata altid er fra samme version.
    let pointer: Pointer = read_json(&models.join("current.json"))?;
    let folder = models.join(pointer.version);
    let meta: Meta = read_json(&folder.join("meta.json"))?;
    Ok(LoadedModel {
        trees: Model::load(&folder.join("model.json"))?,
        version: meta.version,
        train_end: meta.train_end,
    })
}

/// Ændres en af disse, er filen en anden. Atomisk omdøbning giver ny inode,
/// også når tid og størrelse er ens.
type Signature = (i64, i64, u64, u64);

/// En indlæst værdi, der følger en fil. Den sidst gode værdi beholdes ved fejl.
struct Watched<T> {
    path: PathBuf,
    /// Filen, som `value` er læst fra. Kun `refresh` bruger den.
    signature: Mutex<Option<Signature>>,
    /// Det, kaldene læser. Låsen holdes aldrig, mens der læses fra lageret.
    value: Mutex<Option<Arc<T>>>,
}

impl<T> Watched<T> {
    fn new(path: PathBuf) -> Self {
        Watched {
            path,
            signature: Mutex::new(None),
            value: Mutex::new(None),
        }
    }

    fn get(&self) -> Option<Arc<T>> {
        lock(&self.value).clone()
    }

    /// Genindlæser, hvis filen er ændret. Kan hænge, hvis lageret hænger.
    fn refresh(&self, load: impl FnOnce() -> Result<T>) {
        let mut loaded = lock(&self.signature);
        match fs::metadata(&self.path) {
            Ok(stat) => {
                let signature = (stat.mtime(), stat.mtime_nsec(), stat.size(), stat.ino());
                if *loaded != Some(signature) {
                    // Signaturen er taget før indlæsningen, så en ændring imens opdages
                    // næste gang.
                    match load() {
                        Ok(value) => {
                            *lock(&self.value) = Some(Arc::new(value));
                            *loaded = Some(signature);
                        }
                        Err(error) => self.warn(&format!("{error:#}")),
                    }
                }
            }
            // Ingen fil og intet indlæst endnu er normalt i en tom installation.
            Err(error) if error.kind() == ErrorKind::NotFound && loaded.is_none() => {}
            Err(error) => self.warn(&error.to_string()),
        }
    }

    fn warn(&self, message: &str) {
        eprintln!(
            "WARN beholder forrige udgave af {}: {message}",
            self.path.display()
        );
    }
}

/// Værdierne skiftes kun i ét hug, så en "forgiftet" lås er harmløs.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Kaldene læser kun fra hukommelsen; `refresh_*` læser filerne (se `app::State`).
pub struct Store {
    root: PathBuf,
    model: Watched<LoadedModel>,
    prices: Watched<Vec<Price>>,
    mae: Mutex<Arc<Mae>>,
}

impl Store {
    pub fn new(root: &Path) -> Self {
        Store {
            root: root.to_path_buf(),
            model: Watched::new(root.join("models").join("current.json")),
            prices: Watched::new(price_path(root, AREA)),
            mae: Mutex::default(),
        }
    }

    pub fn model(&self) -> Option<Arc<LoadedModel>> {
        self.model.get()
    }

    pub fn prices(&self) -> Option<Arc<Vec<Price>>> {
        self.prices.get()
    }

    pub fn mae(&self) -> Arc<Mae> {
        lock(&self.mae).clone()
    }

    pub fn refresh_files(&self) {
        self.model.refresh(|| load_model(&self.root.join("models")));
        self.prices
            .refresh(|| read_prices(&price_path(&self.root, AREA)));
    }

    pub fn refresh_mae(&self) {
        let mae = Arc::new(rolling_mae(&self.root));
        *lock(&self.mae) = mae;
    }
}
