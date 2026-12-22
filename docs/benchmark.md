# Benchmark: Rust-serveren mod Python-serveren

Målt 22. december 2026. Begge servere har samme HTTP-API, samme model og samme data.

## Svarer de ens?

`scripts/parity.py` starter begge servere på den samme `DATA_DIR` og sammenligner status, content-type og JSON.

| | |
|---|--:|
| Kald sammenlignet | 2.962 |
| Datoer | alle fra 1. januar 2019 til 5 dage frem |
| Døgn med 23 / 24 / 25 timer | 8 / 2.901 / 8 |
| Decimaltal sammenlignet | 140.008 |
| Største afvigelse | 0 (kravet er under 1e-6) |
| Forskelle | 0 |

Med i sammenligningen er også fejlsvarene (400, 404, 405, 503), tom datamappe, kun priser, kun model, og navnene på målingerne i `/metrics`.

```sh
DATA_DIR=data uv run python scripts/parity.py
```

## Resultater

Begge containere fik 1 CPU og 512 MB. Hver celle er medianen med min og max i parentes: 5 runder pr. server, 10 cold starts pr. image.

| Måling | Rust | Python | Python, 1 tråd |
|---|--:|--:|--:|
| Svartid p50 ved 20 kald/s (ms) | 0,81 (0,40-1,57) | 10,17 (9,42-10,54) | 10,08 (6,47-11,02) |
| Svartid p99 ved 20 kald/s (ms) | 2,15 (0,65-2,67) | 21,46 (15,03-74,95) | 35,54 (11,10-50,20) |
| Kald/s, 1 klient | 5.788 (5.631-6.023) | 192 (172-220) | 200 (186-215) |
| Svartid p50, 1 klient (ms) | 0,17 (0,16-0,17) | 4,77 (4,50-5,06) | 4,65 (4,53-5,01) |
| Svartid p99, 1 klient (ms) | 0,28 (0,23-0,41) | 10,57 (5,84-16,77) | 9,15 (6,73-17,85) |
| Kald/s, 16 klienter | 7.123 (6.697-7.177) | 83 (79-88) | 185 (181-207) |
| Svartid p50, 16 klienter (ms) | 2,36 (2,33-2,39) | 191 (184-197) | 83 (77-84) |
| Svartid p99, 16 klienter (ms) | 3,22 (3,05-5,18) | 314 (250-354) | 149 (87-170) |
| CPU-tid pr. kald, 16 klienter (ms) | 0,14 (0,14-0,15) | 12,25 (11,48-12,93) | 5,48 (4,88-5,58) |
| Hukommelse i hvile (MiB) | 5,3 (4,5-5,6) | 146 (146-147) | 145 (145-147) |
| Hukommelse, højeste under belastning (MiB) | 7,0 (6,1-7,1) | 154 (153-154) | 145 (145-147) |
| Cold start: `docker run` til første 200 (s) | 0,16 (0,14-0,18) | 1,15 (1,09-1,41) | - |
| Image, komprimeret, det der hentes (MB) | 12,3 | 210 | 210 |
| Image, udpakket på disken (MB) | 51 | 729 | 729 |

Rå tal ligger i [`bench/resultater/20261222T174311Z/`](../bench/resultater/20261222T174311Z/).

En tidligere kørsel samme dag ligger i [`20261222T172631Z/`](../bench/resultater/20261222T172631Z/). Medianerne ligner, men den havde udsving, mens maskinen lavede andet: én Python-runde gav kun 73 kald/s mod normalt cirka 200, og to cold starts tog 1,8 og 2,6 sekunder. Derfor blev alt målt igen.

"Python, 1 tråd" er Python-serveren med én arbejdstråd i stedet for FastAPI's 40 (`bench/python_en_traad.py`). Den er ikke sat ind i den rigtige server.

## Hvad tallene siger

- **Gennemløb.** På én CPU klarer Rust cirka 30 gange flere kald end Python (med 1 klient) og cirka 40 gange flere end Pythons bedste tal med mange klienter.
- **Python taber halvdelen ved mange samtidige klienter.** Med 40 tråde om én CPU og én GIL falder gennemløbet fra cirka 190 til 83 kald/s, og hvert kald koster 12 ms CPU i stedet for cirka 5. Én arbejdstråd løser det. Det er en billig forbedring, hvis Python-serveren nogensinde bliver belastet.
- **Rust havde samme slags problem.** Første udgave flyttede beregningen til `tokio::task::spawn_blocking`. Med 16 klienter gav det cirka 2.700 kald/s og en p99 på 86 ms. Nu regnes der direkte på den tråd, der modtog kaldet: 7.100 kald/s og p99 3 ms. De tal er fra en kort prøvemåling, hvor rå tal ikke blev gemt.
- **Hukommelse og image** er cirka 20-30 og 15 gange mindre. På små maskiner kan der køre langt flere Rust-pods.
- **Cold start** er cirka 7 gange hurtigere. Cirka 0,15 s af begge tal er nok Docker selv.

## Er Python godt nok her?

Ja, til den belastning projektet har.

- Modellen forudsiger 24 timer én gang om dagen, og svaret gemmes som en fil. Der kommer få kald, ikke hundreder i sekundet.
- 10 ms svartid kan ingen mærke, og selv det dårligste tal (83 kald/s) er 7 millioner kald i døgnet.
- 150 MB hukommelse kan være på enhver node.
- Python-serveren deler feature-koden med træningen. Rust-serveren har sin egen kopi, som skal holdes ens. Facitfilerne i `fixtures/` og `parity.py` fanger afvigelser, men det er stadig to steder at rette.

Rust kan betale sig, hvis kaldene bliver mange, hvis pods skal startes ofte (fx skalering fra nul), eller hvis hukommelsen på noderne er det, der koster penge.

## Metode

```sh
DATA_DIR=data uv run python bench/run.py
```

- **Maskine:** Apple M4 (10 kerner, 16 GB), Docker Desktop 4.92 (Linux-VM med 10 CPU'er og 11,7 GiB), arm64.
- **Grænser:** `--cpus 1 --memory 512m` uden swap, skrivebeskyttet rod, data i et Docker-volume.
- **Kald:** `GET /predict?date=2026-06-15`. Begge svarer med 2.609 bytes. Modellen har 247 træer (`model.json` er 1,7 MB).
- **Last:** [oha](https://github.com/hatoo/oha) 1.17 i en anden container på samme Docker-netværk med op til 4 CPU'er.
- **Hver runde:** frisk container, 3 s opvarmning, 20 s ved 20 kald/s, 15 s med 1 klient, 20 s med 16 klienter. Rækkefølgen af serverne skifter fra runde til runde.
- **Hukommelse:** `docker stats` (cgroup uden inaktiv filcache). I hvile: efter opvarmningen. Under belastning: højeste aflæsning, cirka hvert andet sekund, så korte toppe kan være misset. Processens egen RSS, som står i de rå tal, er højere for Python (cirka 235 MiB).
- **CPU-tid:** ændringen i `process_cpu_seconds_total` delt med antal kald. Rust-målingen tæller i hele sekunder (cirka 5 % usikkerhed).
- **Image:** komprimeret er størrelsen af `docker save`, udpakket er summen af lagene.

## Opsætning af de to servere

| | Rust | Python |
|---|---|---|
| Processer | 1 | 1 uvicorn-worker (flere giver intet på 1 CPU og koster 150 MB hver) |
| Tråde | 1 tokio-tråd (følger CPU-grænsen) | asyncio plus FastAPI's trådpulje |
| `OMP_NUM_THREADS` | bruges ikke | 1 (sat i imaget). 24 rækker regnes hurtigere uden OpenMP, og CPU-grænsen overholdes |
| Access-log | ingen | slået fra |

## Forbehold

- **Docker på Mac** kører i en virtuel maskine. Tallene gælder ikke direkte for AKS, som desuden typisk bruger x86-maskiner med langsommere kerner.
- **Maskinen var ikke dedikeret.** En k3d-klynge (`spotpris`) kørte i samme Docker-VM hele tiden. Brug forholdet mellem serverne mere end de absolutte tal.
- **p99 ved lavt tempo svinger meget** for begge (400 kald pr. runde giver kun 4 kald over p99). Læg ikke noget i forskelle på få millisekunder.
- **Kun ét kald er målt.** `/predict` for én dato med 24 timer.
- **Python er ikke profileret.** Det meste af tiden går sandsynligvis med at bygge features i pandas. Den kode kunne gøres hurtigere, men så ville den ikke længere være præcis den samme som i træningen.

## Forskelle mellem serverne

Ingen i `/predict`, `/health`, `/ready` eller fejlsvarene. I `/metrics`:

- Python har ekstra `*_created`-serier, som kommer fra `prometheus_client`.
- Rust skriver `le="1"`, hvor Python skriver `le="1.0"`.
- Rust har `process_threads` ekstra, og `process_cpu_seconds_total` er hele sekunder.
