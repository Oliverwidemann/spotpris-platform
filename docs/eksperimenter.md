# Eksperimenter

## Hvor præcist er test-MAE 29,64? (22. december 2026)

**Spørgsmål:** E3's CSV-filer gav 29,64, men filen fra `spotpris-ingest` gav 29,83 på de samme timer. Hvorfor?

**Årsag:** 2.336 timegennemsnit efter 1. oktober 2025 afveg med højst 6e-14. Rust og pandas lægger tallene sammen på hver sin måde. Så lille en forskel flytter enkelte splits i træerne.

**Rettelse:** Begge afrunder nu gennemsnittet til 8 decimaler. Kvartererne har højst 6, så intet går tabt. En ny backfill og E3-importen er derefter bit-ens i alle 69.072 fælles timer.

| Data (træning til 31/12-2025, test 1/1 – 17/11 2026) | MAE model |
|---|--:|
| E3-CSV, før og efter afrunding | 29,64 |
| Ingest-fil uden afrunding | 29,83 |
| Ingest-fil med afrunding | 29,64 |
| E3-CSV plus tilfældig støj på 1e-9 (12 frø) | 29,43 – 29,86 |

**Hvad det betyder:** 29,64 er ét udfald for præcis disse data. Forskelle på et par tiendedele mellem to træninger kan ikke tolkes som bedre eller dårligere.

En prisfil hentet før rettelsen bliver først afrundet, når perioden hentes igen: `spotpris-ingest --from 2025-10-01`.

## DK2's pris fra D-1 som ekstra feature (22. december 2026)

**Spørgsmål:** Bliver DK1-modellen bedre, hvis den også kender DK2's pris samme time dagen før?

**Opsætning:** Samme tunede hyperparametre som den rigtige model. Træning 1/11-2019 til 31/12-2024, sammenligning på 2025. 2026 er ikke brugt, da det er testsættet. DK2 er hentet fra Energi Data Service (`Elspotprices` før 1/10-2025, `DayAheadPrices` derefter). `dk2_d1` slås op efter samme regel som `price_d1`.

| Model (val 2025, 8.758 timer) | MAE | RMSE |
|---|--:|--:|
| Baseline: samme pris som i går | 29,15 | |
| 9 features | 25,37 | 36,34 |
| 9 features + `dk2_d1` | 25,23 | 36,19 |

**Er forskellen klar?** Nej. Gevinsten er 0,14 EUR/MWh (0,6 %). Et blok-bootstrap over uger giver 95 %-intervallet [-0,01; 0,29], som indeholder nul. Gevinsten ses i 8 af 12 måneder.

**Beslutning:** Modellen beholder de 9 features. En så lille og usikker gevinst opvejer ikke, at ingestion, server og kontrakt alle skulle håndtere et område mere.

**Forbehold:** Ét valideringsår, og hyperparametrene er tunet til de 9 features.

**Gentag forsøget** (kræver DK1-priser i `$DATA_DIR`):

```sh
uv run python model/scripts/dk2_experiment.py --fetch
```
