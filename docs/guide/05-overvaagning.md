# Overvågning og gentræning

## Hvad

To slags overvågning:

- **Driften:** antal kald, svartid, genstarter, fejlede jobs.
- **Modellen:** `model_mae_eur` og `baseline_mae_eur` over de sidste 7 og 30 dage, og alderen på den nyeste pris.

Serveren udstiller tallene på `/metrics`, **Prometheus** henter og gemmer dem, **Grafana** viser dem. Fire alarmer i [`alerts.yml`](../../deploy/base/monitoring/alerts.yml):

| Alarm | Udløses når |
|---|---|
| `ForaeldedePriser` | Nyeste pris er over en time gammel |
| `IngenPrisdata` | Ingen server melder om priser |
| `ModelDaarligereEndBaseline` | 30 dages MAE er højere end baselinens |
| `JobFejlet` | Et job har fejlede forsøg |

Der er ingen Alertmanager, så alarmer ses kun på skærmen. Ingen får en besked.

## Hvorfor

Et ML-system kan svare hurtigt og uden fejl og alligevel være forkert. Markedet ændrer sig (**concept drift**, fx mere solenergi midt på dagen), så en gammel model bliver dårligere uden at gå i stykker.

## Gentræning

Én gang om måneden ([`retrain.py`](../../serving/python/src/spotpris_serving/retrain.py)):

1. Træn samme opskrift **uden** de seneste 28 dage.
2. Mål på de 28 dage mod den nuværende model, hvis den heller ikke har set dem, ellers mod baseline.
3. Skift, medmindre den nye er mere end **3 %** dårligere.
4. Ved skift trænes den udgivne model på alle data, også de 28 dage.

Reglen er et **sikkerhedstjek mod en ødelagt model**, ikke et bevis for, at den nye er bedre. Forskelle på 1 % er støj.

Betyder gentræningen noget? Ja: i backtesten giver årlig træning samlet MAE 40,50 (dårligere end baseline) mod 32,52 med månedlig. Fra 2023 er forskellen dog under 1 EUR/MWh.

## Læs disse først

1. [`serving/python/src/spotpris_serving/retrain.py`](../../serving/python/src/spotpris_serving/retrain.py) – `compare` og `retrain`
2. [`serving/python/src/spotpris_serving/metrics.py`](../../serving/python/src/spotpris_serving/metrics.py) – `rolling_mae` og `DataCollector`
3. [`serving/python/src/spotpris_serving/jobs.py`](../../serving/python/src/spotpris_serving/jobs.py) – `score` og `save_prediction`
4. [`serving/python/src/spotpris_serving/replay.py`](../../serving/python/src/spotpris_serving/replay.py) – `replay`: afspiller historiske dage som i drift

## Prøv selv

Uden klynge (kræver priser og model i `./data`):

```sh
uv run spotpris predict
uv run spotpris evaluate-day
uv run spotpris retrain        # skriver en ny model og skifter current.json

# Afspil historiske dage: modellen må ikke have trænet på dem
uv run python -m spotpris_model.train --train-end 2026-10-31
uv run spotpris replay --from 2026-11-01 --to 2026-11-05
```

Forudsigelser, der allerede findes, overskrives ikke uden `--force`.

Med klyngen (`make demo`):

- Grafana: `http://127.0.0.1:13000`, bruger `admin`, kodeord fra `make grafana-password`
- Prometheus: `http://127.0.0.1:19090/alerts`. Prøv udtrykkene `model_mae_eur` og `time() - latest_price_timestamp_seconds`

## Kontrolspørgsmål

**1. Hvorfor er serien `model_mae_eur` væk, når der ingen evalueringer er, i stedet for 0?**
<details><summary>Svar</summary>0 ville ligne en perfekt model og aldrig udløse alarmen. "Ingen data" skal kunne ses som ingen data.</details>

**2. Hvad er svagheden ved, at MAE-vinduet slutter ved den seneste evaluering?**
<details><summary>Svar</summary>Stopper evalueringsjobbet, står tallet bare stille og ser fint ud. Hold derfor øje med <code>latest_price_timestamp_seconds</code> og fejlede jobs.</details>

**3. Hvorfor må man ikke sammenligne den nye og den gamle model på data, den gamle har trænet på?**
<details><summary>Svar</summary>Den gamle har set svarene og vinder uretfærdigt. Så ville nye modeller næsten altid blive afvist.</details>

**4. Hvorfor 30 dage i alarmen og ikke 1?**
<details><summary>Svar</summary>Enkelte dage svinger meget. I replayet slog modellen kun baseline på 17 af 34 dage, men med større gevinster end tab.</details>
