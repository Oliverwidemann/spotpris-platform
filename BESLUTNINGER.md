# Beslutninger

| Dato | Beslutning | Hvorfor |
|---|---|---|
| 2026-12-22 | Forudsig morgendagens 24 timer, ikke prisen én time frem | Day-ahead-prisen én time frem er allerede offentliggjort |
| 2026-12-22 | Gradient boosting fra det tidligere ML-projekt | Målt bedre end Ridge og "samme pris som i går" |
| 2026-12-22 | Modellen eksporteres til egen JSON i stedet for ONNX | Træerne er enkle at evaluere, float64 bevares, og Rust slipper for en stor runtime |
| 2026-12-22 | Delt mappe som lager, ingen database | Tidsserien er lille, og Parquet læses direkte af både Python og Rust |
| 2026-12-22 | Claude skriver al kode, ejeren får en guide | Ejerens valg. Rust-kernen skulle oprindeligt skrives i hånden |
| 2026-12-22 | Ingen Raspberry Pi | Den var et sideprojekt i den oprindelige plan |
| 2026-12-22 | ARM-node (`Standard_B2ps_v2`) i `swedencentral` | Tilladt for abonnementet, billigere end x86, og images bygges uden emulering på en Mac |
| 2026-12-22 | Blob Storage til hele `/data`, ikke Azure Files eller disk | Planens krav. Afprøvet mod blobfuse2; en disk havde givet rigtig POSIX, men kun én node |
| 2026-12-22 | Blob mountes med block cache og `direct_io` | Med standardindstillingen fejler ingest, og uden `direct_io` ser en pod ikke en andens ændringer |
| 2026-12-22 | Workload identity med kun token; lagerkontoen har nøgler slået fra | Ingen hemmeligheder i klyngen, i filer eller i Terraform-state til lageret |
| 2026-12-22 | NetworkPolicies med default-deny i `deploy/base/` | Samme regler i k3d og Azure, så de kan afprøves lokalt |
| 2026-12-22 | Rust-serveren regner på tokios egen tråd, ikke `spawn_blocking` | Kaldet tager under 1 ms, og de ekstra tråde gav under det halve gennemløb på 1 CPU, se `docs/benchmark.md` |
