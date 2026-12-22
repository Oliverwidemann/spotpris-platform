# Spotpris Platform

A machine learning system that predicts Danish electricity spot prices,
running on a self-managed Kubernetes cluster.

This is a learning project, built between September 2026 and February 2027.
The goal is to understand how a system like this is built and operated —
not to ship a product.

## What it does

Danish electricity prices are set a day in advance in the day-ahead auction and
published by Energinet, the national grid operator, through a free public API.
Prices were hourly until 30 September 2025 and have been quarter-hourly since.

The system is designed to:

1. Collect DK1 spot prices and store them as hourly averages
2. Train a model to predict tomorrow's 24 hourly prices, using only what is
   known before the auction closes at 12:00
3. Serve that prediction over HTTP
4. Monitor itself — latency, throughput, and whether the model still beats
   the naive forecast "same price as yesterday"

## Where it runs

The same system is meant to run in two places:

| Environment | Purpose |
|---|---|
| k3d on a laptop | Development. Fast to create, fast to throw away |
| Azure (AKS) | Created and destroyed on demand with Terraform |

Running it in more than one place is deliberate. The interesting question is
not whether it works, but what breaks when it moves.

## Languages

Python for anything that involves learning from data — exploration, feature
engineering, model training.

Rust for anything that runs continuously or needs to be fast — data
collection, backtesting.

The inference server is written twice, once in each language, serving the
same model. The point is to measure the difference rather than assume it.

## Status

December 2026 — a test service (`hello/`) and the first data exploration
(`explore/`) are in place. Next up: the model and the ingestion.

See [`PLAN.md`](PLAN.md) for the full plan (in Danish).

## Notes

Data source: [Energi Data Service](https://www.energidataservice.dk/)
(Energinet, free, no API key)

This is a solo learning project. Things will be wrong, and the commit
history is meant to show that.
