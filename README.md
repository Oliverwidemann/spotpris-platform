# Spotpris Platform

Predicts tomorrow's hourly electricity spot prices for western Denmark (DK1), before the day-ahead auction closes at 12:00, and keeps measuring whether that beats the naive forecast "same price as yesterday". Runs on Kubernetes, locally (k3d) and on Azure (AKS).

This is a solo learning project, not a product. **The platform was built with Claude:** Claude Opus planned and reviewed, Claude Sonnet wrote the platform code. The model recipe comes from an earlier course project.

A guide to how everything works, in Danish, starts at [`docs/guide/00-overblik.md`](docs/guide/00-overblik.md).

## Architecture

```mermaid
flowchart LR
    API["Energinet API"] --> ING["ingest (Rust)"]
    ING --> DATA[("/data: Parquet + models")]
    DATA <--> JOBS["predict / evaluate / retrain<br/>(Python CronJobs)"]
    DATA --> SRV["inference server (Python)"]
    SRV --> PROM["Prometheus + Grafana"]
    DATA -.-> BT["walk-forward backtest (Rust)"]
    DATA -.-> RS["same server in Rust<br/>(benchmarked, not deployed)"]
```

There is no database: components share one directory, with formats fixed in [`docs/kontrakter.md`](docs/kontrakter.md).

## Quick start

Requires Docker, [k3d](https://k3d.io), `kubectl`, `make`, `openssl` and `python3`.

```sh
make demo     # cluster, images, deploy, backfill, train, print tomorrow's forecast
make down     # delete the cluster; data is kept in data/cluster
```

API on `http://127.0.0.1:18000/predict`, Grafana on `:13000` (user `admin`, `make grafana-password`), Prometheus on `:19090`. Tests: `make test` (needs [uv](https://docs.astral.sh/uv/) and Rust).

## Measured results

MAE in EUR/MWh, lower is better. Measured December 2026.

| What | Result | Source |
|---|---|---|
| Test period, 1 Jan – 17 Nov 2026 | 29.64 vs 33.65 for "yesterday" | [`PLAN.md`](PLAN.md), [experiments](docs/eksperimenter.md) |
| Walk-forward backtest, 2021–2026 | 32.52 vs 34.98; difference 2.46, 95 % CI [1.08, 3.67] | [backtest](docs/backtest.md) |
| Backtest, 2022 only | 63.29 vs 59.66: **the model loses** | [backtest](docs/backtest.md) |
| Rust vs Python server, 1 CPU, 1 client | 5,788 vs 192 requests/s; 5.3 vs 146 MiB idle memory | [benchmark](docs/benchmark.md) |
| Rust vs Python responses | 2,962 requests, 0 differences | [benchmark](docs/benchmark.md) |
| Delete a serving pod | 0 failed requests | [experiments](docs/forsoeg.md) |
| Stop a node | 34 of 56 requests failed during the first ~49 s | [experiments](docs/forsoeg.md) |

## Honest limitations

- The model knows nothing about weather, and tree models cannot predict above price levels they have seen.
- Features and hyperparameters were chosen on pre-2026 data, so backtest results for 2021–2025 are probably slightly optimistic. Only 2026 was held out.
- In a 34-day replay the model won overall but on only 17 of the days ([operations](docs/drift.md)).
- The battery simulation in the backtest is not a trading strategy.
- No Alertmanager: alerts are visible, but nobody is notified.
- On Azure, `/data` is Blob Storage through blobfuse: no file locks across pods and no atomic rename ([security](docs/sikkerhed.md)).
- Python's `model.joblib` is a pickle; whoever can write to `/data` can run code.
- Benchmarks were run in Docker on a Mac, not on AKS. Use the ratios, not the absolute numbers.

## Repository

| Path | Contents |
|---|---|
| `model/`, `serving/python/` | Features, training, server and daily jobs |
| `rust/` | Ingestion, Rust server, backtest, shared core |
| `deploy/`, `infra/azure/` | Kubernetes manifests and Terraform |
| `scripts/`, `bench/`, `fixtures/` | Parity and security checks, benchmark, golden files |
| `docs/` | Contracts, operations, experiments, threat model, guide |

Data: [Energi Data Service](https://www.energidataservice.dk/) (Energinet, free, no API key). License: [MIT](LICENSE).
