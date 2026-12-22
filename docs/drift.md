# Drift: server, jobs og gentræning

Ét program og ét image til det hele. `DATA_DIR` er den delte mappe fra [`kontrakter.md`](kontrakter.md).

| Kommando | Gør |
|---|---|
| `spotpris serve` | HTTP-serveren på port 8000 (standard i imaget) |
| `spotpris predict [--date D] [--force]` | Gemmer forudsigelsen for D, standard i morgen |
| `spotpris evaluate-day [--date D]` | Uden dato: alle forudsigelser med kendte priser, som ikke er evalueret |
| `spotpris retrain` | Træner på data til og med i går og skifter model efter reglen nedenfor |
| `spotpris replay --from D [--to D]` | Afspiller historiske dage, standard til og med i går |

```sh
uv run spotpris serve
docker build -f serving/python/Dockerfile -t spotpris-serving .
docker run -v "$PWD/data:/data" spotpris-serving predict
```

Containeren kører som UID 10001. Jobs skal kunne skrive i `/data`; serveren kan nøjes med at læse.

## Kubernetes (k3d)

```sh
make demo                  # klynge, images, deploy, bootstrap og morgendagens forudsigelse
make run-job JOB=ingest    # kør et job nu: ingest, predict, evaluate-day eller retrain
make grafana-password      # Grafana på http://127.0.0.1:13000, bruger admin
make down                  # fjern klyngen; data bliver i data/cluster (DATA_CLUSTER=... for en anden mappe)
```

Fælles manifester ligger i `deploy/base/`, det lokale (klynge, lager, porte) i `deploy/k3d/`. Forsøg med pod- og nodedød står i [`forsoeg.md`](forsoeg.md).

| CronJob (dansk tid) | Hvornår | Hvorfor |
|---|---|---|
| `ingest` | 10.15, 13.15, 14.15, 15.15, 17.15 | Lige inden forudsigelsen, og flere forsøg på morgendagens priser |
| `predict` | 10.30 | Før kl. 12 |
| `evaluate-day` | 15.45 | Efter at priserne er hentet |
| `retrain` | den 1. kl. 16.00 | Månedlig |

Alle har `concurrencyPolicy: Forbid`. Det gælder kun inden for samme CronJob, så `make bootstrap` og `make run-job` sætter desuden CronJobs på pause og venter på kørende jobs, før de starter.

Alarmer (`ForaeldedePriser`, `IngenPrisdata`, `ModelDaarligereEndBaseline`, `JobFejlet`) ses i Prometheus og på dashboardet. Der er ingen Alertmanager, så der sendes ingen besked.

## Regler

**Forudsigelser**
- En forudsigelse, der findes, overskrives ikke uden `--force`. Jobbet lykkes stadig, så det kan gentages.
- Jobbet afviser en dato, som modellen har trænet på, også med `--force`.

**Evaluering**
- Kræver priser for alle døgnets timer.
- Model og baseline måles på de samme timer. Timer uden baseline (kl. 02 dagen efter sommertid) tæller ikke med, og `hours` er antallet af målte timer.

**Gentræning**
1. Opskriften (samme features og hyperparametre) trænes **uden** de seneste 28 dage.
2. Den nuværende model har heller ikke set dem (`train_end` ligger før perioden): skift, hvis opskriftens MAE ikke er højere end den nuværendes.
3. Den nuværende model har set nogle af dagene: et direkte opgør ville favorisere den, så kravet er i stedet, at opskriften ikke er dårligere end "samme pris som i går".
4. Findes der ingen model, tages den nye i brug.
5. Ved skift trænes den udgivne model på alle data til og med i går, altså også de 28 dage. Tallene fra sammenligningen gemmes i `meta.json` under `metrics.holdout`.

Sammenligningen vurderer altså opskriften og ikke præcis den model, der udgives. Kører gentræningen månedligt, gælder punkt 2. Kører den oftere, gælder punkt 3, som er et svagere krav.

**Målinger** (`/metrics`)
- `model_mae_eur` og `baseline_mae_eur`: vægtet efter timer over de sidste 7 og 30 datoer, regnet fra den seneste evaluering. Uden evalueringer findes serierne ikke. Et stoppet evalueringsjob ses derfor ikke på MAE; hold øje med filernes alder og `latest_price_timestamp_seconds`.
- `route` er `/predict`, `/health`, `/ready`, `/metrics` eller `other`.

**Genindlæsning:** serveren ser ved hvert kald, om `models/current.json` eller prisfilen er ændret. Kan den nye udgave ikke læses, beholdes den forrige, og fejlen logges.

## Replay på rigtige data

Skal replayet laves om med `--force`, skal startmodellen først trænes igen med `--train-end`, ellers afvises det, fordi den gældende model har set dagene.

Kørt 22. december 2026. Startmodellen er trænet til og med 17. november, og hver dag D er forudsagt kun med priser før D. Gentræning en måned efter start.

```sh
uv run python -m spotpris_model.train --train-end 2026-11-17
uv run spotpris replay --from 2026-11-18 --to 2026-12-21
```

| Periode | Dage | Timer | MAE model | MAE baseline | Model mod baseline |
|---|--:|--:|--:|--:|--:|
| **18/11 – 21/12** | 34 | 816 | **47,88** | **54,90** | **+12,8 %** |
| Startmodellen, 18/11 – 17/12 | 30 | 720 | 50,64 | 58,12 | +12,9 % |
| Gentrænet model, 18/12 – 21/12 | 4 | 96 | 27,22 | 30,73 | +11,4 % |

MAE i EUR/MWh.

| Uge | Dage | MAE model | MAE baseline |
|---|--:|--:|--:|
| 47 (fra 18/11) | 5 | **42,57** | 36,63 |
| 48 | 7 | 38,11 | 43,45 |
| 49 | 7 | 95,80 | 112,92 |
| 50 | 7 | 37,40 | 48,15 |
| 51 | 7 | 27,13 | 32,90 |
| 52 (kun 21/12) | 1 | **26,03** | 21,43 |

**Hvad tallene siger, og hvad de ikke siger**
- Modellen slår baseline samlet set, men kun på 16 af de 34 dage. På de 16 dage vinder den i gennemsnit 25,2 EUR/MWh, og på de andre 18 taber den i gennemsnit 9,1. Gevinsten ligger altså i få, store sejre.
- Den taber i uge 47 (første uge) og på den ene dag i uge 52.
- Fejlen er langt højere end testperiodens 29,64. Baseline er også højere (54,90 mod 33,65), så perioden var usædvanlig svær, især uge 49.
- 34 dage fra én vinter er for lidt til at konkludere noget sikkert. Det er walk-forward-testen i fase 7, der skal afgøre det.

Gentræningen 18/12 sammenlignede på 20/11 – 17/12, som ingen af modellerne havde set: opskriften 49,39, startmodellen 49,91, baseline 57,76. Den nye blev taget i brug, men forskellen er lille.

**Lækagekontrol:** replayet blev kørt igen, hvor alle priser fra 19/12 var sat til 9999. Forudsigelserne til og med 19/12 var uændrede, og de første ændringer kom 20/12. `serving/python/tests/test_replay.py` gør det samme på syntetiske data.
