# Beslutninger

| Dato | Beslutning | Hvorfor |
|---|---|---|
| 2026-12-22 | Forudsig morgendagens 24 timer, ikke prisen én time frem | Day-ahead-prisen én time frem er allerede offentliggjort |
| 2026-12-22 | Gradient boosting fra det tidligere ML-projekt | Målt bedre end Ridge og "samme pris som i går" |
| 2026-12-22 | Modellen eksporteres til egen JSON i stedet for ONNX | Træerne er enkle at evaluere, float64 bevares, og Rust slipper for en stor runtime |
| 2026-12-22 | Delt mappe som lager, ingen database | Tidsserien er lille, og Parquet læses direkte af både Python og Rust |
| 2026-12-22 | Claude skriver al kode, ejeren får en guide | Ejerens valg. Rust-kernen skulle oprindeligt skrives i hånden |
| 2026-12-22 | Ingen Raspberry Pi | Den var et sideprojekt i den oprindelige plan |
| 2026-12-22 | Rust-serveren regner på tokios egen tråd, ikke `spawn_blocking` | Kaldet tager under 1 ms, og de ekstra tråde gav under det halve gennemløb på 1 CPU, se `docs/benchmark.md` |
