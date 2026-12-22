# PLAN.md: Spotpris Platform

**Periode:** september 2026 – februar 2027
**Sidst opdateret:** 22. december 2026
**Formål:** Læring, ikke produktion. Målet er at forstå Rust, ML, kvantitativ analyse og platform engineering i dybden, ikke at shippe et produkt.

## Systemet

En platform, der hver dag forudsiger morgendagens 24 timepriser på el i DK1, og som måler, om forudsigelserne er bedre end at sige "samme pris som i går".

- **Tidspunkt:** forudsigelsen må kun bruge information, der er kendt kl. 12 dagen før, altså før day-ahead-auktionen lukker.
- **Område:** DK1 først. DK2 kan komme til senere.
- **Datakilde:** Energinet, Energi Data Service (`api.energidataservice.dk`). Gratis, ingen API-nøgle.
  - `Elspotprices`: timepriser til og med 30. september 2025.
  - `DayAheadPrices`: kvarterspriser fra 1. oktober 2025, omregnet til timegennemsnit.

Den oprindelige plan var at forudsige prisen én time frem. Det er droppet, fordi day-ahead-priserne offentliggøres dagen før, så den pris er normalt allerede kendt.

## Modellen

Udgangspunktet er en model fra et afsluttet ML-projekt: gradient boosting (`HistGradientBoostingRegressor`) på kalenderdata og tidligere priser. Resultat på testperioden 1. januar – 17. november 2026:

| Model | MAE (EUR/MWh) | Mod baseline |
|---|--:|--:|
| Baseline: samme pris som i går | 33,65 | |
| Ridge | 31,40 | +6,7 % |
| Tunet gradient boosting | 29,64 | +11,9 % |

Tallene er regnet på CSV-udtrækket fra E3. En fil fra `spotpris-ingest` giver det samme, efter at begge afrunder timegennemsnit til 8 decimaler. Tallet er følsomt: støj på 1e-9 i priserne giver 29,43–29,86, så forskelle på et par tiendedele betyder ikke noget. Se [`docs/eksperimenter.md`](docs/eksperimenter.md).

Kendte svagheder: modellen kender ikke vejret, og prismønstret midt på dagen ændrer sig med solcelleudbygningen (concept drift). Derfor er overvågning og gentræning en del af projektet.

## Sprogfordeling

**Python til alt, hvor der læres noget af data. Rust til alt, der skal være hurtigt eller korrekt.**

| Komponent | Sprog |
|---|---|
| Ingestion (priser → Parquet) | Rust, synkron CLI uden async |
| Udforskning, features og træning | Python |
| Inference-server | Begge, benchmarket mod hinanden |
| Backtesting | Rust |

## Miljøer

| Miljø | Rolle |
|---|---|
| Mac | Udvikling, træning og dataanalyse |
| k3d på Mac | Lokal Kubernetes, hurtig at smide væk |
| Azure (AKS + Terraform) | Rejses og rives ned på kommando |

Priser gemmes som Parquet-filer, ikke i en database i klyngen.

## Status

- [x] k3d og en test-service til pod-genstarter (`hello/`)
- [x] Første dataudforskning (`explore/`)
- [x] Model udviklet og testet uden for repoet
- [ ] Fase 1–7 nedenfor

## Faser

Hver fase er en pull request. Fase 1 og 2 er uafhængige af hinanden.

### Mål inden februar

1. **Model (Python).** Features, træningsscript og en gemt model.
   *Færdig når* test-MAE på 29,64 er genskabt på de samme data, og en test viser, at ingen pris fra den forudsagte dag bruges.
2. **Ingestion (Rust).** CLI, der henter DK1-priser og skriver Parquet.
   *Færdig når* to kørsler ikke giver dubletter, og timeserien ingen huller har.
3. **Inference-server (Python).** `/predict`, `/health` og `/metrics`, deployet i k3d.
   *Færdig når* den svarer i klyngen og overlever, at en pod slettes.
4. **Daglig drift.** CronJobs til hentning og forudsigelse. MAE måles løbende mod baseline.
   *Færdig når* det fremgår af målingerne, om modellen stadig slår "samme pris som i går".

### Derefter

5. **Inference-server (Rust).** Samme model og samme svar som i Python.
   *Færdig når* p50/p99-latency, hukommelse, image-størrelse og cold start er sammenlignet.
6. **Sikkerhed og Azure.** Trusselmodel skrives, før værktøjer vælges. Derefter RBAC, secrets, NetworkPolicies og image-scanning. AKS via Terraform med managed identity.
   *Færdig når* stakken kan rejses og rives ned på kommando.
7. **Backtesting (Rust).** Walk-forward-validering uden look-ahead bias.
   *Færdig når* modellen er vurderet på flere perioder end den ene testperiode.

## Arbejdsform

- **Claude Opus** planlægger og reviewer. **Claude Sonnet** skriver koden.
- Claude merger selv pull requests, når CI er grøn.
- Oliver skriver ikke koden, men får en guide i `docs/guide/`, så projektet kan forstås og forklares.
- Azure må ikke koste penge: kun studiekredit med udgiftsspærre, og alt slettes efter brug.

Løbende status står i `STATUS.md`, begrundelser i `BESLUTNINGER.md` og formater i `docs/kontrakter.md`.

## Regler for repoet

- Ét repo. Mapper adskiller komponenter, og `deploy/k3d/` og `deploy/azure/` adskiller miljøer.
- `main` er altid testet. Arbejde sker på branches via pull requests.
- Data, modelartefakter og hemmeligheder committes aldrig.
- Azure får en budget alert, før den første ressource oprettes. AKS-klynger rives ned efter brug.
