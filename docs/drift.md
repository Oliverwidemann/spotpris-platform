# Drift: server, jobs og gentræning

Ét program og ét image til det hele. `DATA_DIR` er den delte mappe fra [`kontrakter.md`](kontrakter.md).

| Kommando | Gør |
|---|---|
| `spotpris serve` | HTTP-serveren på port 8000 (standard i imaget) |
| `spotpris predict [--date D] [--force]` | Gemmer forudsigelsen for D. Uden dato: i morgen, og manglende dage indhentes |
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

Alarmer (`ForaeldedePriser`, `IngenPrisdata`, `ModelDaarligereEndBaseline`, `JobFejlet`) ses i Prometheus og på dashboardet. Der er ingen Alertmanager, så der sendes ingen besked. Færdige og fejlede jobs ryddes væk efter et døgn (`ttlSecondsAfterFinished`), og så forsvinder `JobFejlet` også.

## Azure (AKS)

```sh
cp infra/azure/terraform.tfvars.example infra/azure/terraform.tfvars   # udfyld budget_email
az login
scripts/azure-up.sh          # stopper, hvis abonnementet ikke er Azure for Students med spending limit
scripts/azure-maal.sh azure  # målinger, kør inden for en time efter opstart
scripts/azure-down.sh        # river ned og kontrollerer, at ingen resource groups er tilbage
```

Begge scripts kan køres igen. `azure-up.sh` bruger sin egen kubeconfig (`infra/azure/kubeconfig`), så din egen ikke ændres. Terraform-state ligger kun lokalt, i `.git/spotpris-terraform/`, som er fælles for alle worktrees. **Slet den ikke, mens ressourcerne findes.** En ældre state i `infra/azure/` flyttes automatisk derhen. `azure-down.sh` stopper, hvis det aktive abonnement ikke er det, der blev udrullet i, og sletter til sidst grupperne `spotpris` og `MC_spotpris`, hvis de stadig findes.

Forventet pris, mens klyngen kører (listepriser i USD, `swedencentral`, december 2026):

| Del | USD/time |
|---|--:|
| Node `Standard_B2ps_v2` (2 vCPU, 8 GB, ARM) | 0,069 |
| Load balancer og offentlig IP (udgående trafik) | 0,030 |
| Nodens disk, 64 GB | 0,015 |
| Container Registry Basic | 0,007 |
| Blob Storage, Prometheus' disk, AKS Free | under 0,002 |
| **I alt** | **cirka 0,12** (knap 3 USD i døgnet) |

## Målinger: k3d mod Azure

`scripts/azure-maal.sh k3d` og `scripts/azure-maal.sh azure` måler det samme på samme måde. Begge er målt 22. december 2026. Azure-klyngen lå i `belgiumcentral` på én `Standard_B2as_v2`-node og blev revet ned bagefter.

| Måling | k3d | Azure |
|---|--:|--:|
| Noder, arkitektur, Kubernetes | 3, arm64, v1.36.4 | 1, amd64, v1.36.6 |
| Image pull, server / ingest | importeres lokalt | 22,6 s (219 MB) / 1,3 s (16 MB) |
| Cold start, 0 til 2 klar (median af 3) | 3,1 s | 8,2 s |
| Ny pod klar efter sletning (median / maks af 5) | 3,1 / 3,1 s | 5,6 / 5,8 s |
| `/predict` i pod'en, p50 / p95 / p99 | 5,4 / 10,5 / 13,1 ms | 37,0 / 53,0 / 62,3 ms |
| `/predict` fra Mac'en, p50 / p95 / p99 | 8,0 / 10,5 / 17,8 ms | 132,2 / 207,4 / 219,3 ms |

Tallene måler hele miljøet, ikke kun Azure mod k3d: processoren er en anden (lille, delt x86-node mod Mac), og målingen fra Mac'en går gennem en port-forward til Belgien. De er taget før Python-serverens tråde blev begrænset til 1.

- Cold start og genstart bestemmes mest af, hvor tit probes køres (2 og 5 sekunder).
- I Azure slår serveren op i Blob Storage ved hvert kald for at se, om model eller priser er ændret. Det kan være en del af forklaringen på den højere latency, men det er ikke målt isoleret.
- Kaldene fra Mac'en går gennem `kubectl port-forward` og måler i Azure også afstanden til regionen.

## Regler

**Forudsigelser**
- En forudsigelse, der findes, overskrives ikke uden `--force`. Jobbet lykkes stadig, så det kan gentages.
- Jobbet afviser en dato, som modellen har trænet på, også med `--force`.
- Uden `--date` indhentes også dagene siden den seneste gemte forudsigelse: højst 14, og kun dage modellen ikke har trænet på. De markeres med `"backfilled": true`. De er lavet med priser fra før dagen, men efter auktionen, og tæller med i MAE.

**Evaluering**
- Kræver priser for alle døgnets timer.
- Model og baseline måles på de samme timer. Timer uden baseline (kl. 02 dagen efter sommertid) tæller ikke med, og `hours` er antallet af målte timer.

**Gentræning**
1. Opskriften (samme features og hyperparametre) trænes **uden** de seneste 28 dage.
2. Der skiftes som standard. Kandidaten afvises kun, hvis dens MAE på de 28 dage er mere end 3 % højere end referencens.
3. Referencen er den nuværende model, hvis den heller ikke har set dagene (`train_end` ligger før perioden).
4. Har den set nogle af dagene, ville et direkte opgør favorisere den, så referencen er i stedet "samme pris som i går".
5. Findes der ingen model, tages den nye i brug.
6. Ved skift trænes den udgivne model på alle data til og med i går, altså også de 28 dage. Tallene fra sammenligningen gemmes i `meta.json` under `metrics.holdout`.

**Reglen er et sikkerhedstjek og ikke et bevis for, at den nye model er bedre.** Den skal fange en model, der er gået i stykker, fx på grund af dårlige data. To modeller, der kun er trænet få dage forskelligt, ligger så tæt, at forskellen på 28 dage er støj: 49,39 mod 49,91 (cirka 1 %) kan ikke skelnes fra støj. Et krav om "ikke højere MAE" ville derfor afgøre skiftet nærmest tilfældigt.

Sammenligningen vurderer opskriften og ikke præcis den model, der udgives. Kører gentræningen månedligt, gælder punkt 3. Kører den oftere, gælder punkt 4.

**Målinger** (`/metrics`)
- `model_mae_eur` og `baseline_mae_eur`: vægtet efter timer over de sidste 7 og 30 datoer, regnet fra den seneste evaluering. Uden evalueringer findes serierne ikke. Et stoppet evalueringsjob ses derfor ikke på MAE; hold øje med filernes alder og `latest_price_timestamp_seconds`.
- `route` er `/predict`, `/health`, `/ready`, `/metrics` eller `other`.

**Genindlæsning:** serveren ser ved hvert kald, om `models/current.json` eller prisfilen er ændret. Kan den nye udgave ikke læses, beholdes den forrige, og fejlen logges.

## Huller i priserne

`spotpris-ingest` skriver ikke en fil med huller. Mangler Energinet en time for altid, ville al hentning derfor stoppe. Udvejen:

1. Fejlmeddelelsen nævner de manglende timer i UTC. Tjek på [Energi Data Service](https://www.energidataservice.dk/), at de faktisk mangler hos dem, og at det ikke bare er for tidligt.
2. Kør hentningen én gang med timerne, gentaget efter behov:

   ```sh
   cargo run --release -p spotpris-ingest -- --allow-gap 2024-03-01T13:00:00Z --allow-gap 2024-03-01T14:00:00Z
   ```

3. Timerne huskes i `$DATA_DIR/prices/DK1.gaps`, så de næste kørsler ikke skal have flaget. Udfylder Energinet hullet senere, og hentes perioden igen (`--from`), forsvinder linjen.

Et hul har følger længere fremme: dagen efter kan ikke forudsiges (`/predict` svarer 404), og selve dagen bliver aldrig evalueret. Mangler timen i går, afviser `retrain` at køre.

Skal en ny mappe starte senere end 2019-01-01, kræves `--allow-partial-history`, fordi modellen ellers får for kort historik.

Kommer morgendagens priser ikke, skriver hentningen en `ADVARSEL` efter kl. 14 dansk tid, men lykkes stadig.

## Replay på rigtige data

Skal replayet laves om med `--force`, skal startmodellen først trænes igen med `--train-end`, ellers afvises det, fordi den gældende model har set dagene.

Kørt 22. december 2026 på priser hentet med `spotpris-ingest` (afrundet til 8 decimaler). Startmodellen er trænet til og med 17. november, og hver dag D er forudsagt kun med priser før D. Gentræning en måned efter start.

```sh
uv run python -m spotpris_model.train --train-end 2026-11-17
uv run spotpris replay --from 2026-11-18 --to 2026-12-21
```

| Periode | Dage | Timer | MAE model | MAE baseline | Model mod baseline |
|---|--:|--:|--:|--:|--:|
| **18/11 – 21/12** | 34 | 816 | **47,72** | **54,90** | **+13,1 %** |
| Startmodellen, 18/11 – 17/12 | 30 | 720 | 50,47 | 58,12 | +13,2 % |
| Gentrænet model, 18/12 – 21/12 | 4 | 96 | 27,15 | 30,73 | +11,7 % |

MAE i EUR/MWh.

| Uge | Dage | MAE model | MAE baseline |
|---|--:|--:|--:|
| 47 (fra 18/11) | 5 | **42,19** | 36,63 |
| 48 | 7 | 38,01 | 43,45 |
| 49 | 7 | 95,79 | 112,92 |
| 50 | 7 | 37,19 | 48,15 |
| 51 | 7 | 26,94 | 32,90 |
| 52 (kun 21/12) | 1 | **26,22** | 21,43 |

**Hvad tallene siger, og hvad de ikke siger**
- Modellen slår baseline samlet set, men kun på 17 af de 34 dage. På de 17 dage vinder den i gennemsnit 23,6 EUR/MWh, og på de andre 17 taber den i gennemsnit 9,3. Gevinsten ligger altså i få, store sejre.
- Den taber i uge 47 (første uge) og på den ene dag i uge 52.
- Fejlen er langt højere end testperiodens 29,64. Baseline er også højere (54,90 mod 33,65), så perioden var usædvanlig svær, især uge 49.
- 34 dage fra én vinter er for lidt til at konkludere noget sikkert. Det er walk-forward-testen i fase 6, der skal afgøre det.

Gentræningen 18/12 sammenlignede på 20/11 – 17/12, som ingen af modellerne havde set: opskriften 49,39, startmodellen 49,91, baseline 57,76. Den nye blev taget i brug. Forskellen på cirka 1 % er støj og viser ikke, at den er bedre.

**Lækagekontrol:** replayet blev kørt igen, hvor alle priser fra 19/12 var sat til 9999. Forudsigelserne til og med 19/12 var uændrede, og de første ændringer kom 20/12. `serving/python/tests/test_replay.py` gør det samme på syntetiske data.
