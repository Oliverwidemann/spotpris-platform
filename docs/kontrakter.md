# Kontrakter mellem komponenterne

Alle komponenter deler data gennem én mappe, `$DATA_DIR` (standard `./data`). Filer skrives atomisk: skriv til en midlertidig fil i samme mappe og omdøb den.

## Priser: `$DATA_DIR/prices/{DK1,DK2}.parquet`

| Kolonne | Type | Indhold |
|---|---|---|
| `hour_utc` | timestamp (mikrosekunder, UTC) | Timens start |
| `price_eur` | float64 | EUR/MWh. Gennemsnit af kvartererne fra 1. oktober 2025 |

Sorteret stigende, ingen dubletter. Gennemsnit af kvarterer afrundes til 8 decimaler, både i `rust/ingest` og i Python-importen, så de giver bit-ens filer.

`rust/ingest` holder en fillås (`prices/<område>.lock`) under hele læs, flet og skriv. Accepterede huller (`--allow-gap`, se [`drift.md`](drift.md)) står i `prices/<område>.gaps`. Historikken starter 1. januar 2019 (dansk tid). `Elspotprices` bruges før 1. oktober 2025 (dansk tid), `DayAheadPrices` derefter.

## Features

Rækkefølgen er fast:

`hour_dk, weekday, month, holiday, price_d1, price_d7, d1_mean, d1_min, d1_max`

- Kalenderfelter regnes i `Europe/Copenhagen`. `weekday`: mandag = 0.
- `price_d1` / `price_d7`: prisen samme **lokale** time 1 / 7 dage før. Findes timen to gange (vintertid), bruges gennemsnittet. Findes den ikke (sommertid), er værdien NaN.
- `d1_mean/min/max`: over alle timer på den lokale dato dagen før.
- `holiday`: nytårsdag, 25. og 26. december, skærtorsdag, langfredag, påskedag, 2. påskedag, Kristi himmelfartsdag, pinsedag, 2. pinsedag, og store bededag til og med 2023.
- Ingen pris fra den forudsagte dato må indgå.
- Træning dropper rækker med NaN. Ved forudsigelse sendes NaN ind i træerne, som har en retning for manglende værdier.

## Model: `$DATA_DIR/models/`

- `model.joblib`: scikit-learn-modellen (bruges af Python).
- `model.json`: træerne (bruges af Rust).
- `meta.json`: `version`, `trained_at`, `area`, `train_start`, `train_end`, `features`, `metrics`.

Hver version ligger i `$DATA_DIR/models/<version>/`, og `$DATA_DIR/models/current.json` (`{"version": "..."}`) peger på den, der er i brug. Pegefilen skrives atomisk og sidst. Læs den én gang og hent alle filer fra samme version.

```json
{"format_version": 1, "features": ["hour_dk", "..."], "baseline": 80.0,
 "trees": [[{"is_leaf": false, "feature": 4, "threshold": 41.2, "left": 1, "right": 2,
             "missing_left": true, "value": 0.0}]]}
```

Forudsigelsen er `baseline` plus bladværdien fra hvert træ. Gå til venstre, hvis `x <= threshold`, eller hvis `x` er NaN og `missing_left` er sand.

## Forudsigelser og evaluering

- `$DATA_DIR/predictions/DK1/YYYY-MM-DD.json`: samme indhold som svaret fra `/predict`. Er den lavet bagefter for at indhente en manglende dag, har filen desuden `"backfilled": true`.
- `$DATA_DIR/evaluations/DK1/YYYY-MM-DD.json`: `date, model_version, mae_model, mae_baseline, hours`.

## HTTP-API (ens for Python og Rust)

- `GET /predict?date=YYYY-MM-DD` (standard: i morgen i dansk tid)

```json
{"area": "DK1", "date": "2026-12-23", "model_version": "...", "in_sample": false,
 "hours": [{"hour_utc": "2026-12-22T23:00:00Z", "hour_dk": 0,
            "price_eur": 55.1, "baseline_eur": 49.0}]}
```

  `in_sample` er `true`, når datoen er til og med modellens `train_end`. Så har modellen set de rigtige priser, og tallene siger intet om, hvor god den er.

  `baseline_eur` er `null`, når `price_d1` er NaN. Fejl: 400 ved ugyldig dato, 404 når priser for dagen før mangler, 503 uden model. Fejlsvar er `{"error": "..."}`.
- `GET /health`: 200, når processen kører.
- `GET /ready`: 200, når model og priser er indlæst, ellers 503.
- `GET /metrics`: Prometheus. `http_requests_total{route,status}`, `http_request_duration_seconds{route}`, `model_mae_eur{window="7d"|"30d"}`, `baseline_mae_eur{window}`, `latest_price_timestamp_seconds`.
- Port 8000. Serveren genindlæser model og priser, når filerne ændrer sig. Python ser efter ved hvert kald; Rust gør det på en baggrundstråd hvert 5. sekund (evalueringer hvert 30.), så et lager, der hænger, ikke får kald til at hænge.

### Præciseringer (Python-serveren er facit)

- `route` er `/predict`, `/health`, `/ready`, `/metrics` eller `other`. Ukendt sti giver 404 med `{"error": "Not Found"}`.
- `date` skal være præcis `YYYY-MM-DD` med år 1900–2200, ellers 400.
- 503 uden model. 404 uden prisfil eller uden priser for dagen før.
- MAE-vinduerne regnes fra den seneste evalueringsdato, vægtes efter timer og tæller kun timer med baseline. Uden evalueringer udelades serierne.
- Histogram-buckets: 0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5.
