# Data og ingestion

## Hvad

`spotpris-ingest` er et lille Rust-program, der henter day-ahead-priser fra Energinet (gratis, uden nøgle) og gemmer én pris pr. time i `$DATA_DIR/prices/DK1.parquet`. Parquet er et kolonneformat med typer, som både Python og Rust kan læse.

Kilden er delt i to: `Elspotprices` (timepriser) til og med 30. september 2025 og `DayAheadPrices` (kvarterspriser) derefter. Kvartererne omregnes til timegennemsnit og afrundes til 8 decimaler.

## Hvorfor sådan

- **Alt gemmes i UTC, men døgn regnes i dansk tid.** Et dansk døgn har 23, 24 eller 25 timer (sommer- og vintertid).
- **Kan køres igen uden skade (idempotent).** Programmet henter de sidste 3 dage igen og fletter; findes en time i begge, vinder den nye. CronJobs gentages og fejler, så det er nødvendigt.
- **Ingen huller.** Mangler der en time, skrives filen ikke, og den gamle bliver liggende. Et hul, Energinet aldrig udfylder, kan accepteres med `--allow-gap` (se [`drift.md`](../drift.md#huller-i-priserne)).
- **Atomisk skrivning.** Der skrives til en midlertidig fil med tilfældigt navn, som omdøbes. En læser ser den gamle eller den nye fil, aldrig en halv.
- **Fillås pr. område**, så to kørsler på samme maskine ikke overskriver hinanden.
- **Genforsøg** ved netværksfejl, og ved HTTP 429 (for mange kald) ventes den tid, API'et beder om.

## Læs disse først

1. [`rust/ingest/src/main.rs`](../../rust/ingest/src/main.rs) – `run`: hele forløbet fra top til bund, og `start_date`
2. [`rust/ingest/src/update.rs`](../../rust/ingest/src/update.rs) – `update_file` (flet, find huller, skriv) og `lock_area`
3. [`rust/core/src/prices.rs`](../../rust/core/src/prices.rs) – `atomic_write`
4. [`rust/ingest/src/parse.rs`](../../rust/ingest/src/parse.rs) – `hourly`, `quarterly` og `round_price`

## Prøv selv

```sh
cargo run --release -p spotpris-ingest                 # første gang: hele historikken fra 2019 til ./data
cargo run --release -p spotpris-ingest                 # anden gang: kun de sidste dage, "0 nye"
cargo run --release -p spotpris-ingest -- --help
cargo test -p spotpris-ingest                          # tests uden netværk
uv run python -c "from spotpris_model.data import read_prices; print(read_prices().tail())"
```

Den sidste kræver `uv sync --all-packages` først. API'et kan bede dig vente et minut (rate limit); det gør programmet selv.

## Kontrolspørgsmål

**1. Hvorfor hentes de sidste 3 dage igen, når de allerede står i filen?**
<details><summary>Svar</summary>Så rettelser fra Energinet kommer med, og så en kørsel, der gik galt, bliver samlet op. Fletningen gør, at gentagelsen er harmløs.</details>

**2. Hvad sker der, hvis programmet bliver dræbt midt i en skrivning?**
<details><summary>Svar</summary>Den rigtige fil er urørt. Der skrives til en midlertidig fil, og først omdøbningen til sidst skifter indholdet. (I Azure Blob Storage er omdøbning ikke atomisk, se kapitel 08.)</details>

**3. Hvorfor afrundes timegennemsnittet til 8 decimaler?**
<details><summary>Svar</summary>Rust og pandas lægger floats sammen i forskellig rækkefølge og gav afvigelser på højst 6e-14. Det var nok til at flytte splits i beslutningstræerne: test-MAE blev 29,83 i stedet for 29,64. Se <a href="../eksperimenter.md">eksperimenter.md</a>.</details>

**4. Hvorfor må morgendagens priser gerne mangle, men dagens ikke?**
<details><summary>Svar</summary>Morgendagens offentliggøres først ca. kl. 13. Dagens har været offentlige siden i går, så mangler de, er noget galt. Efter kl. 14 skrives en ADVARSEL om morgendagens.</details>
