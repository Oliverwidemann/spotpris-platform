# Model, features og leakage

## Hvad

Modellen er **gradient boosting** (`HistGradientBoostingRegressor` fra scikit-learn): 247 små beslutningstræer, der lægges sammen. Hvert træ retter lidt på fejlen fra de foregående. Den forudsiger én time ad gangen ud fra 9 tal (**features**):

| Feature | Betydning |
|---|---|
| `hour_dk`, `weekday`, `month`, `holiday` | Kalenderen |
| `price_d1`, `price_d7` | Prisen samme lokale time 1 og 7 dage før |
| `d1_mean`, `d1_min`, `d1_max` | Gårsdagens gennemsnit, laveste og højeste pris |

Modellen kender ikke vejret. Det er dens største svaghed, for vind og sol bestemmer meget af prisen.

## Leakage: det vigtigste i projektet

**Data leakage** er, når modellen under træning eller test får oplysninger, den ikke ville have haft i virkeligheden. Så ser den god ud på papiret og fejler i drift.

Reglen her: forudsigelsen for dag D må kun bruge priser til og med D-1.

Sådan holdes den:

- `features_for_date` skærer alt fra dag D og frem væk, **før** noget beregnes.
- Der slås op på (dansk dato, klokketime), ikke `shift(24)`. På et døgn med 25 timer ville `shift(24)` for den sidste time hente en pris fra samme døgn.
- Modellen har ingen "intern validering" (`early_stopping=False`), fordi den ville blande fortid og fremtid tilfældigt.
- Jobbet nægter at forudsige en dato, modellen har trænet på, og `/predict` markerer sådanne svar med `"in_sample": true`.
- Testen i [`test_features.py`](../../model/tests/test_features.py) ændrer alle priser fra dag D og frem og kræver, at D's features er uændrede.

Hvor meget leakage kan pynte, er målt med vilje: lader man testmåneden indgå i træningen, falder MAE fra 32,52 til 25,11 ([backtest](../backtest.md#look-ahead-bias-sådan-ser-det-ud-når-man-snyder)).

## Træning, test og versioner

- **Tidsopdelt split:** træning 1/11-2019 til 31/12-2025, test 1/1-17/11 2026. Aldrig tilfældigt.
- **MAE** (mean absolute error) er gennemsnittet af, hvor langt ved siden af man ramte, i EUR/MWh. Modellen: 29,64. Baseline: 33,65. Ridge (lineær model): 31,40.
- **Støj:** ændrer man priserne med 1e-9, svinger test-MAE mellem 29,43 og 29,86. Forskelle på et par tiendedele betyder ikke noget.
- Et forsøg med DK2's pris som ekstra feature gav 0,14 EUR/MWh med et interval, der indeholdt nul, så den blev droppet ([eksperimenter](../eksperimenter.md)).
- Hver træning gemmes i sin egen mappe i `$DATA_DIR/models/<version>/`, og `current.json` peger på den, der bruges. `model.joblib` læses af Python, `model.json` (træerne som tal) af Rust, `meta.json` fortæller, hvad den er trænet på.

## Læs disse først

1. [`model/src/spotpris_model/features.py`](../../model/src/spotpris_model/features.py) – `features_for_date` og `build_features`
2. [`model/src/spotpris_model/train.py`](../../model/src/spotpris_model/train.py) – `PARAMS`, `fit`, `train`
3. [`model/tests/test_features.py`](../../model/tests/test_features.py) – `test_no_price_from_day_d_or_later_affects_day_d`
4. [`model/src/spotpris_model/export.py`](../../model/src/spotpris_model/export.py) – `predict_json`: sådan regnes et træ ud, på 10 linjer

## Prøv selv

Kræver priser i `./data` (kapitel 01).

```sh
uv sync --all-packages
uv run pytest model/tests/test_features.py -q
uv run python -m spotpris_model.train --train-end 2026-10-31
uv run python -m spotpris_model.evaluate --start 2026-11-01 --end 2026-11-30
```

Se efter `"overlaps_training": false`. Træn igen uden `--train-end`, kør samme evaluering, og se den skifte til `true`: tallene ser bedre ud og siger intet.

## Kontrolspørgsmål

**1. Hvorfor sammenlignes med "samme pris som i går" og ikke bare med 0 fejl?**
<details><summary>Svar</summary>En fejl på 30 EUR/MWh siger intet alene. Baseline viser, hvad man får gratis. Modellen er kun sin kompleksitet værd, hvis den slår den.</details>

**2. Hvorfor må man ikke dele timerne tilfældigt i træning og test?**
<details><summary>Svar</summary>Nabotimer og samme dag ender på begge sider, så modellen har reelt set svaret. I drift kender man kun fortiden.</details>

**3. Hvad gør modellen, når `price_d1` mangler (kl. 02 dagen efter sommertid)?**
<details><summary>Svar</summary>Værdien er NaN, og hver knude i træerne har en fast retning for manglende værdier (<code>missing_left</code>). Baseline er <code>null</code> for den time, og timen tæller ikke med i evalueringen.</details>

**4. Hvorfor kan gradient boosting have svært ved et år som 2022?**
<details><summary>Svar</summary>Et træ svarer med gennemsnit af priser, det har set, og kan ikke ekstrapolere højere. "Samme pris som i går" følger straks med op. Det er den sandsynlige forklaring, men den er ikke testet særskilt.</details>

**5. Hvorfor deler træning og forudsigelse samme feature-kode?**
<details><summary>Svar</summary>Regnes features forskelligt de to steder (training/serving skew), får modellen andre input, end den lærte på, uden at noget fejler højlydt.</details>
