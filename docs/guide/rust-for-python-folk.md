# Rust for Python-folk

Kun det, du skal bruge for at læse koden her. Du skal kunne læse, ikke skrive.

## Projekt og kommandoer

| Python | Rust |
|---|---|
| `pyproject.toml`, `uv.lock` | `Cargo.toml`, `Cargo.lock` |
| pakke | crate (`spotpris-core` deles af de tre andre) |
| `import` | `use` |
| `pytest` | `cargo test`; tests ligger ofte nederst i samme fil under `#[cfg(test)]` |
| `ruff` | `cargo fmt` og `cargo clippy` |

`///` er docstring for det næste; `//!` er docstring for hele filen. Læs dem først.

## Typer er skrevet ud

```rust
pub struct Price {                 // som en dataclass
    pub hour_utc: DateTime<Utc>,
    pub price_eur: f64,            // float
}
```

`pub` betyder "synlig udenfor". Uden `pub` er feltet privat, og compileren håndhæver det. Det bruger backtesten til at gemme prislisten væk ([`history.rs`](../../rust/backtest/src/history.rs)).

Metoder står i en `impl`-blok; `&self` svarer til `self`. Sidste udtryk i en funktion uden `;` er returværdien.

## `let` og `mut`

```rust
let weekday = f64::from(day.weekday().num_days_from_monday());  // kan ikke ændres
let mut total = self.baseline;                                  // kan ændres
total += node.value;
```

`f64::from(x)` er en eksplicit typekonvertering. Rust gør den ikke af sig selv.

## `Option`: måske en værdi

I stedet for `None` overalt har Rust typen `Option<T>`: enten `Some(værdi)` eller `None`. Man **skal** tage stilling til begge.

```rust
let Some(model) = state.store.model() else {
    return error(StatusCode::SERVICE_UNAVAILABLE, "ingen model er indlæst");
};
```

"Hvis der er en model, så kald den `model`, ellers returnér 503."

## `Result` og `?`: fejl uden exceptions

`Result<T>` er enten `Ok(værdi)` eller `Err(fejl)`. Spørgsmålstegnet betyder "er det en fejl, så returnér den med det samme; ellers giv mig værdien".

```rust
let pointer: Pointer = read_json(&models.join("current.json"))?;
```

`.context("...")` og `.with_context(...)` sætter en forklaring på fejlen. `ensure!(betingelse, "besked")` er en `assert`, der giver en `Err` i stedet for at vælte programmet.

## `match`

```rust
match predict_day(&model, &prices, date) {
    Ok(prediction) => Json(prediction).into_response(),
    Err(missing) => error(StatusCode::NOT_FOUND, &missing.to_string()),
}
```

Som `match` i Python, men compileren kræver, at alle muligheder er dækket.

## `&`: at låne

`&x` betyder "kig på x uden at tage den". `&[Price]` er et udsnit af en liste, uden kopi:

```rust
let end = self.prices.partition_point(|p| p.hour_utc < cutoff);  // bisect
&self.prices[..end]                                             // prices[:end]
```

Compileren holder øje med, at ingen bruger lånet, efter originalen er væk. `'a` i `KnownPrices<'a>` er netop det: "må ikke leve længere end priserne". Du kan ellers springe dem over.

`Arc<T>` er en delt reference, flere tråde kan holde. `Mutex` er en lås.

## Iteratorer og closures

`|p| p.price_eur` er en `lambda p: p.price_eur`.

```rust
let values: Vec<f64> = prices.iter().map(|p| p.price_eur).collect();
// values = [p.price_eur for p in prices]
```

`Vec` er en liste, `HashMap`/`BTreeMap` en dict, `HashSet` en set. `.filter`, `.zip`, `.all` og `.sum` gør det, du tror.

## Attributter og makroer

- `#[derive(Debug, Deserialize)]`: generér kode automatisk, her udskrivning og indlæsning fra JSON.
- `#[derive(Parser)]` med `#[arg(...)]`: det samme som `argparse`.
- Alt med `!` er en makro: `println!`, `eprintln!`, `format!` (f-string), `vec![...]`, `bail!` (returnér en fejl).
- `async fn` og `.await` virker som i Python. `#[tokio::main]` starter event loop'et.

## Prøv at læse

[`Model::predict`](../../rust/core/src/model.rs) i `rust/core/src/model.rs` gør præcis det samme som `predict_json` i [`export.py`](../../model/src/spotpris_model/export.py). Læs dem side om side. Kan du forklare den, kan du læse resten.
