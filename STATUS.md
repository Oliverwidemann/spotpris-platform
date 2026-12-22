# Status

Krav fra den oprindelige halvårsplan og hvor beviset findes.

| Krav | Fase | Status | Bevis |
|---|---|---|---|
| k3d-klynge med egen service, dræbt og genstartet | - | Færdig | `hello/` |
| Multi-node, nodedød og CrashLoopBackOff-forsøg | 3 | Færdig | `docs/forsoeg.md`, `deploy/k3d/` |
| Rust-ingestion til Parquet, backfill, idempotent | 2 | Færdig | `rust/ingest`, matcher E3's data time for time |
| Baseline og bedre model med tidsopdelt split | 1 | Færdig | Test-MAE 29,64 mod 33,65, `model/` |
| DK1 mod DK2 som feature | 1 | Færdig | `docs/eksperimenter.md` |
| Model gemt som artefakt | 1 | Færdig | `model/src/spotpris_model/train.py` |
| Python-server med egne metrics i k3d | 3 | Færdig | `deploy/base/serving.yaml`, `make demo` |
| Daglig drift og overvågning af MAE | 4 | Færdig | CronJobs, Prometheus og Grafana i `deploy/base/`, `docs/drift.md` |
| Rust-server og benchmark | 5 | Færdig | `rust/server`, `scripts/parity.py`, `docs/benchmark.md` |
| Backtesting med walk-forward og look-ahead bias | 6 | Færdig | `rust/backtest`, `docs/backtest.md`: 2021-2026, MAE 32,52 mod 34,98, taber i 2022 |
| Trusselmodel, RBAC, secrets, NetworkPolicies, scanning | 7 | Færdig | `docs/trusselmodel.md`, `docs/sikkerhed.md`, `make sikkerhed-test` |
| Git-historik scannet for hemmeligheder | 0 | Færdig | gitleaks i CI |
| Terraform, Blob Storage, AKS og managed identity | 7 | Skrevet og planlagt, ikke kørt | `infra/azure/`, `deploy/azure/`, `scripts/azure-up.sh` |
| k3d mod Azure dokumenteret | 7 | Mangler Azure-målingen | `scripts/azure-maal.sh`, `docs/drift.md` |
| README og forklarende guide | 8 | Færdig, på nær Azure-resultaterne | `README.md`, `docs/guide/` |
