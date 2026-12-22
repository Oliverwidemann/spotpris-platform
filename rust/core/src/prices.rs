//! Prisfilerne `$DATA_DIR/prices/{DK1,DK2}.parquet`.

use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use arrow::array::{Array, Float64Array, RecordBatch, TimestampMicrosecondArray};
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use chrono::{DateTime, Utc};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;

/// Prisen i én time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    /// Timens start.
    pub hour_utc: DateTime<Utc>,
    /// EUR/MWh.
    pub price_eur: f64,
}

/// Stien til prisfilen for et prisområde ("DK1" eller "DK2").
pub fn price_path(data_dir: &Path, area: &str) -> PathBuf {
    data_dir.join("prices").join(format!("{area}.parquet"))
}

fn schema() -> Arc<Schema> {
    let timestamp = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    Arc::new(Schema::new(vec![
        Field::new("hour_utc", timestamp, false),
        Field::new("price_eur", DataType::Float64, false),
    ]))
}

/// Kontrakten kræver stigende rækkefølge uden dubletter.
fn check_sorted(prices: &[Price]) -> Result<()> {
    for pair in prices.windows(2) {
        if pair[0].hour_utc >= pair[1].hour_utc {
            bail!(
                "priserne er ikke stigende uden dubletter ved {}",
                pair[1].hour_utc
            );
        }
    }
    Ok(())
}

/// Læser en prisfil.
pub fn read_prices(path: &Path) -> Result<Vec<Price>> {
    let file = File::open(path).with_context(|| format!("kan ikke åbne {}", path.display()))?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .and_then(|builder| builder.build())
        .with_context(|| format!("{} er ikke en gyldig parquet-fil", path.display()))?;

    let mut prices = Vec::new();
    for batch in reader {
        let batch = batch.with_context(|| format!("fejl i {}", path.display()))?;
        let hours = batch
            .column_by_name("hour_utc")
            .and_then(|c| c.as_any().downcast_ref::<TimestampMicrosecondArray>())
            .context("kolonnen hour_utc mangler eller har forkert type")?;
        let values = batch
            .column_by_name("price_eur")
            .and_then(|c| c.as_any().downcast_ref::<Float64Array>())
            .context("kolonnen price_eur mangler eller har forkert type")?;
        ensure!(
            hours.null_count() == 0 && values.null_count() == 0,
            "{} indeholder tomme værdier",
            path.display()
        );

        for i in 0..batch.num_rows() {
            let hour_utc = DateTime::from_timestamp_micros(hours.value(i))
                .context("tidsstempel uden for det gyldige interval")?;
            prices.push(Price {
                hour_utc,
                price_eur: values.value(i),
            });
        }
    }
    check_sorted(&prices).with_context(|| format!("fejl i {}", path.display()))?;
    Ok(prices)
}

/// Skriver en fil atomisk: først til en midlertidig fil i samme mappe, så omdøbes den.
/// En læser ser derfor enten den gamle eller den nye fil, aldrig en halv.
pub fn atomic_write(path: &Path, write: impl FnOnce(&File) -> Result<()>) -> Result<()> {
    let dir = path.parent().context("stien har ingen mappe")?;
    fs::create_dir_all(dir).with_context(|| format!("kan ikke oprette {}", dir.display()))?;
    let name = path.file_name().context("stien har intet filnavn")?;
    // Tilfældigt navn: PID er 1 i alle containere og kan derfor ikke skelne to skrivere.
    // Den midlertidige fil slettes selv, hvis noget fejler før `persist`.
    let temp = tempfile::Builder::new()
        .prefix(&format!(".{}.", name.to_string_lossy()))
        .suffix(".tmp")
        .tempfile_in(dir)
        .with_context(|| format!("kan ikke oprette en midlertidig fil i {}", dir.display()))?;

    write(temp.as_file())?;
    // Den midlertidige fil oprettes med 0600, men andre containere skal kunne læse.
    temp.as_file()
        .set_permissions(Permissions::from_mode(0o644))?;
    // Sørg for at data er på disken, før filen får sit rigtige navn.
    temp.as_file().sync_all()?;
    temp.persist(path)
        .with_context(|| format!("kan ikke skrive {}", path.display()))?;
    Ok(())
}

/// Skriver en prisfil atomisk.
pub fn write_prices(path: &Path, prices: &[Price]) -> Result<()> {
    check_sorted(prices)?;
    atomic_write(path, |file| write_file(file, prices))
}

fn write_file(file: &File, prices: &[Price]) -> Result<()> {
    let hours: Vec<i64> = prices
        .iter()
        .map(|p| p.hour_utc.timestamp_micros())
        .collect();
    let values: Vec<f64> = prices.iter().map(|p| p.price_eur).collect();
    let batch = RecordBatch::try_new(
        schema(),
        vec![
            Arc::new(TimestampMicrosecondArray::from(hours).with_timezone("UTC")),
            Arc::new(Float64Array::from(values)),
        ],
    )?;

    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut writer = ArrowWriter::try_new(file, schema(), Some(properties))?;
    writer.write(&batch)?;
    writer.close()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(seconds: i64, price_eur: f64) -> Price {
        Price {
            hour_utc: DateTime::from_timestamp(seconds, 0).unwrap(),
            price_eur,
        }
    }

    #[test]
    fn written_prices_can_be_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = price_path(dir.path(), "DK1");
        let prices = vec![price(0, -1.5), price(3600, 92.540001)];

        write_prices(&path, &prices).unwrap();

        assert_eq!(read_prices(&path).unwrap(), prices);
        // Ingen midlertidige filer tilbage.
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn concurrent_writers_in_one_process_do_not_share_a_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = price_path(dir.path(), "DK1");
        let prices: Vec<Price> = (0..2000).map(|n| price(n * 3600, 1.5)).collect();

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..10 {
                        write_prices(&path, &prices).unwrap();
                        assert_eq!(read_prices(&path).unwrap(), prices);
                    }
                });
            }
        });

        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
    }

    #[test]
    fn duplicates_are_rejected_and_the_old_file_survives() {
        let dir = tempfile::tempdir().unwrap();
        let path = price_path(dir.path(), "DK1");
        write_prices(&path, &[price(0, 1.0)]).unwrap();

        assert!(write_prices(&path, &[price(0, 2.0), price(0, 3.0)]).is_err());

        assert_eq!(read_prices(&path).unwrap(), vec![price(0, 1.0)]);
    }
}
