# Guide: overblik

## Hvad gør systemet?

Hver dag forudsiger det morgendagens timepriser på el i Vestdanmark (prisområdet DK1), før day-ahead-auktionen lukker kl. 12. Bagefter måler det, om forudsigelsen var bedre end det dummeste rimelige gæt: "samme pris som i går". Det gæt kaldes **baseline**, og hele projektet måles mod det.

Hovedtallet: 29,64 EUR/MWh i gennemsnitlig fejl mod baselinens 33,65 på testperioden i 2026. Over 2021-2026 er det 32,52 mod 34,98, og i 2022 taber modellen ([backtest](../backtest.md)).

## Arkitektur

```mermaid
flowchart LR
    API["Energinet<br/>Energi Data Service"] -->|HTTPS| ING["ingest (Rust)"]
    ING --> DATA[("/data<br/>prices, models,<br/>predictions, evaluations")]
    DATA <--> JOBS["predict, evaluate-day,<br/>retrain (Python)"]
    DATA -->|kun læs| SRV["server (Python)<br/>2 pods"]
    USER["dig"] -->|GET /predict| SRV
    PROM["Prometheus"] -->|GET /metrics| SRV
    KSM["kube-state-metrics"] --> PROM
    GRAF["Grafana"] --> PROM
    DATA -.->|kun læs, uden for klyngen| BT["backtest (Rust)"]
    DATA -.->|kun til benchmark| RS["server (Rust)"]
```

Tre ting at lægge mærke til:

1. **Der er ingen database.** Alle komponenter deler én mappe med filer. Formaterne står i [`kontrakter.md`](../kontrakter.md), og det er den vigtigste fil at kende.
2. **Komponenterne kalder ikke hinanden.** `ingest` ved intet om modellen. Serveren opdager selv, når en fil ændrer sig.
3. **Kun Python-serveren kører i klyngen.** Rust-serveren findes for at blive sammenlignet med den.

## En dag i systemets liv

Dansk tid. Tidsplanen står i [`deploy/base/cronjobs.yaml`](../../deploy/base/cronjobs.yaml).

| Kl. | Hvad sker der |
|---|---|
| 10.15 | `ingest` henter de nyeste priser. Dagens priser blev offentliggjort i går ved 13-tiden |
| 10.30 | `predict` forudsiger morgendagen og gemmer `predictions/DK1/<dato>.json` |
| 12.00 | Auktionen lukker. Forudsigelsen skulle være lavet inden |
| ca. 13 | Morgendagens rigtige priser offentliggøres |
| 13.15-17.15 | `ingest` henter dem (flere forsøg) |
| 15.45 | `evaluate-day` måler alle forudsigelser, hvor de rigtige priser er kendt, og som ikke er målt endnu, også den fra kl. 10.30 |
| den 1. kl. 16.00 | `retrain` træner en ny model og tager den i brug, medmindre den er tydeligt dårligere |
| hele tiden | Serveren svarer på kald, Prometheus henter målinger hvert 10. sekund |

Bemærk: fordi priserne offentliggøres dagen før levering, kan forudsigelsen for i morgen måles allerede i dag om eftermiddagen.

Klyngen på en bærbar kører kun, når Mac'en er tændt. `predict` indhenter derfor manglende dage (højst 14) og markerer dem `"backfilled": true`.

## Repoet i ét blik

| Mappe | Indhold |
|---|---|
| `model/` | Features, træning og eksport (Python) |
| `serving/python/` | Server og daglige jobs (Python) |
| `rust/core`, `rust/ingest`, `rust/server`, `rust/backtest` | Fælles kode, datahentning, anden server, backtest |
| `deploy/` | Kubernetes-manifester: `base` er fælles, `k3d` og `azure` er forskellene |
| `infra/azure/` | Terraform |
| `scripts/`, `bench/` | Kontrol, Azure op/ned, målinger |
| `fixtures/` | Facitfiler, der holder Python og Rust ens |
| `explore/`, `hello/` | De første forsøg: notebook og en test-service |

## Læserækkefølge

1. Denne side og [ordlisten](ordliste.md) (slå op undervejs)
2. [Data og ingestion](01-data.md)
3. [Model, features og leakage](02-model.md) – det vigtigste kapitel
4. [Serving i to sprog](03-serving.md). Tag [Rust for Python-folk](rust-for-python-folk.md) først
5. [Kubernetes og drift](04-kubernetes.md)
6. [Overvågning og gentræning](05-overvaagning.md)
7. [Backtesting](06-backtesting.md)
8. [Sikkerhed](07-sikkerhed.md)
9. [Azure og Terraform](08-azure.md)
10. [Hvad gik galt](hvad-gik-galt.md) – godt materiale til en jobsamtale

Har du kun 20 minutter: denne side, kapitel 02 og "Hvad gik galt".

## Kom i gang

Kommandoerne i guiden køres fra repoets rod. Du skal bruge `uv`, Rust (`cargo`) og til klyngen Docker Desktop, `k3d` og `kubectl`.

```sh
make test     # alle Python- og Rust-tests
make demo     # hele systemet i en lokal klynge
make down     # ryd op
```
