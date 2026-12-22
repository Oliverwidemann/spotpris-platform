# Serving i to sprog

## Hvad

En HTTP-server med fire endpoints:

| Endpoint | Svarer |
|---|---|
| `GET /predict?date=YYYY-MM-DD` | Timepriser for datoen (standard: i morgen) |
| `GET /health` | 200, når processen lever |
| `GET /ready` | 200, når model og priser er indlæst, ellers 503 |
| `GET /metrics` | Målinger til Prometheus |

Den findes to gange: Python (FastAPI), som kører i klyngen, og Rust (axum). De skal svare ens. Fejlkoder: 400 ugyldig dato, 404 priser mangler, 503 ingen model.

## Hvorfor

- **Health og ready er forskellige.** "Lever processen?" afgør, om den skal genstartes. "Kan den svare?" afgør, om den skal have trafik. Manglende data må ikke give genstarter.
- **Genindlæsning uden genstart.** Python-serveren ser ved hvert kald, om `current.json` eller prisfilen er ændret. Rust-serveren gør det i en baggrundstråd hvert 5. sekund, så et langsomt lager ikke blokerer kaldene. Kan den nye udgave ikke læses, beholdes den gamle.
- **To sprog for at måle i stedet for at gætte.**

## Hvad målingen viste

1 CPU og 512 MB hver, på en Mac ([fuld tabel](../benchmark.md)):

| | Rust | Python |
|---|--:|--:|
| Kald/s, 1 klient | 5.788 | 192 |
| Svartid p50 ved 20 kald/s | 0,81 ms | 10,17 ms |
| Hukommelse i hvile | 5,3 MiB | 146 MiB |
| Cold start | 0,16 s | 1,15 s |
| Image, komprimeret | 12,3 MB | 210 MB |

`scripts/parity.py` sammenlignede 2.962 kald: ingen forskelle.

**Konklusionen er, at Python er godt nok her.** Modellen bruges få gange om dagen. Rust-serveren koster en ekstra kopi af feature-koden, som skal holdes ens. Kunne du kun sige én ting til en samtale, så sig det, og hvornår det ville ændre sig: mange kald, hyppig skalering fra nul eller dyr hukommelse.

## Læs disse først

1. [`serving/python/src/spotpris_serving/app.py`](../../serving/python/src/spotpris_serving/app.py) – `create_app`
2. [`serving/python/src/spotpris_serving/store.py`](../../serving/python/src/spotpris_serving/store.py) – `Watched.get`
3. [`serving/python/src/spotpris_serving/predict.py`](../../serving/python/src/spotpris_serving/predict.py) – `predict_day`
4. [`rust/server/src/app.rs`](../../rust/server/src/app.rs) – `predict` og `guarded`; sammenlign med `app.py`

## Prøv selv

Kræver priser og en model i `./data` (kapitel 01 og 02).

```sh
uv run spotpris serve                                   # Python på port 8000
cargo run --release -p spotpris-server -- --listen 127.0.0.1:8001   # Rust, i et andet vindue

curl -s http://127.0.0.1:8000/predict | python3 -m json.tool | head -20
curl -i 'http://127.0.0.1:8001/predict?date=i-morgen'   # 400
DATA_DIR=data uv run python scripts/parity.py           # starter selv begge servere
```

Benchmarken (`DATA_DIR=data uv run python bench/run.py`) bygger Docker-images, kører længe og gemmer en ny mappe i `bench/resultater/`.

## Kontrolspørgsmål

**1. Hvorfor beholder serveren den gamle model, hvis den nye ikke kan læses?**
<details><summary>Svar</summary>En halvt tilgængelig fil eller en fejl i lageret skal ikke tage tjenesten ned. Et lidt gammelt svar er bedre end intet. Ulempen er, at fejlen kun ses i loggen og målingerne.</details>

**2. Hvordan kan man være sikker på, at Rust og Python regner ens?**
<details><summary>Svar</summary>Facitfiler i <code>fixtures/</code>, genereret af Python og testet i Rust, plus <code>parity.py</code>, som sammenligner de kørende servere. Rust bruger desuden samme summationsmetode (Kahan) som pandas og læser tærsklerne bit for bit.</details>

**3. Hvad var overraskelsen ved `spawn_blocking` i Rust?**
<details><summary>Svar</summary>At flytte beregningen til en trådpulje gav ca. 2.700 kald/s og p99 86 ms mod 7.100 og 3 ms uden. Arbejdet tager under 1 ms, så trådskift kostede mere, end de gav. Tallene er fra en prøvemåling uden gemte rådata.</details>

**4. Hvorfor er ukendte stier samlet under `route="other"` i målingerne?**
<details><summary>Svar</summary>Ellers ville en scanner, der prøver tusind stier, oprette tusind tidsserier i Prometheus (kardinalitet).</details>
