# Backtesting

## Hvad

Ét testår kan være held. **Walk-forward-validering** spiller historien forfra: for hver måned fra januar 2021 trænes en model på det, man vidste ved månedens start, og månedens dage forudsiges én ad gangen. Det er 72 modeller og 52.356 timer. Motoren er skrevet i Rust; selve træningen er den samme Python-kode som i drift.

## Resultater

Fra [`backtest.md`](../backtest.md):

| | Model | Samme pris som i går |
|---|--:|--:|
| Samlet MAE 2021-2026 (EUR/MWh) | 32,52 | 34,98 |
| 2022 | 63,29 | 59,66 |
| Batteri, EUR i alt | 153.103 | 147.438 |

- Forskellen på 2,46 har 95 %-interval [1,08; 3,67]. Nul er ikke med, så den er næppe held.
- Fra 2023 vinder modellen hvert år med 12-15 %. **I 2022 taber den.**

## Tre begreber

**Blok-bootstrap.** Hvor sikker er forskellen? Man trækker tilfældigt hele uger med tilbagelægning 10.000 gange og ser, hvor meget gennemsnittet svinger. Hele uger, fordi timefejl hænger sammen; enkelte timer ville give alt for smalle intervaller.

**Batteriet.** Oversætter fejl til euro: lad to billige timer, sælg to dyre, afregn med de rigtige priser. Det er ikke en handelsstrategi (ingen tariffer, slid eller budstrategi). Det viser, at et batteri har brug for at ramme **hvornår** prisen er lav og høj, mere end niveauet.

**Værnet mod look-ahead.** I [`history.rs`](../../rust/backtest/src/history.rs) er prislisten privat. Man kan kun få en `KnownPrices` for en dato, skåret ved midnat før. Kode, der prøver at gå udenom, kan ikke oversættes (det testes).

## Forbehold, du skal kunne sige

Features og hyperparametre blev valgt på data fra før 2026. Resultaterne for 2021-2025 er derfor nok lidt for gode. Kun 2026 var holdt helt ude.

## Læs disse først

1. [`rust/backtest/src/walk.rs`](../../rust/backtest/src/walk.rs) – `run_window`: hele metoden på 30 linjer
2. [`rust/backtest/src/history.rs`](../../rust/backtest/src/history.rs) – `History` og `KnownPrices`
3. [`rust/backtest/tests/no_look_ahead.rs`](../../rust/backtest/tests/no_look_ahead.rs) – forgift fremtiden, intet må ændre sig
4. [`rust/backtest/src/stats.rs`](../../rust/backtest/src/stats.rs) – `block_bootstrap`

## Prøv selv

Kræver priser i `./data`.

```sh
cargo test -p spotpris-backtest

# Kort kørsel (to måneder), resultater i target/ så de rigtige ikke overskrives
uv sync --all-packages
cargo run --release -p spotpris-backtest -- --data-dir data \
  --scratch target/backtest-scratch --out target/backtest-kort \
  --python "$PWD/.venv/bin/python" --from 2026-11-01
```

`make backtest` kører det hele med snydevarianten. Det tager over en halv time og **overskriver** `backtest/resultater/`.

## Kontrolspørgsmål

**1. Hvorfor ikke bare ét train/test-split?**
<details><summary>Svar</summary>Det viser én periode. Backtesten viste, at modellen taber i et uroligt år, hvilket testperioden i 2026 ikke kunne vise.</details>

**2. Kan man sige, at modellen er dårligere end baseline i år som 2022?**
<details><summary>Svar</summary>Nej. Intervallet for 2022 er [−10,83; 2,40] og indeholder nul. Tallet er dårligere, men ét års data kan ikke afgøre det.</details>

**3. Hvordan kan D-7 have meget højere MAE end "i går" og tjene omtrent det samme på batteriet?**
<details><summary>Svar</summary>Batteriet bruger kun rangordenen af timer. En forudsigelse kan ramme niveauet skævt og stadig finde de rigtige timer.</details>

**4. Hvor lille en fejl skal der til for at snyde sig selv?**
<details><summary>Svar</summary><code>--train-end</code> en måned for sent. Så falder MAE ca. 23 %, og modellen ser ud til at vinde stort selv i 2022.</details>
