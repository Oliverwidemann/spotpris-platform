# Hvad gik galt, og hvad man kan lære

De fleste af disse blev fundet i review eller ved forsøg, ikke af brugere. Kilderne er git-historikken (`git show <hash>`) og `docs/`.

## 1. Test-servicen kørte som root
Den første `hello/`-container havde ingen `USER` og ingen begrænsninger. Rettet i `61066a8`: non-root, ingen capabilities, skrivebeskyttet rodfilsystem. Senere håndhæver namespacet `restricted`, så klyngen selv afviser den slags.
**Lære:** containere er root som standard. Få klyngen til at håndhæve reglen i stedet for at huske den.

## 2. Alle containere valgte samme midlertidige filnavn
Atomisk skrivning brugte processens id i navnet på den midlertidige fil. I en container er programmet typisk proces 1, så to containere ville skrive i samme fil. Rettet i `9240661` med et tilfældigt navn og en fillås.
**Lære:** antagelser fra en almindelig maskine (PID er unik) holder ikke i containere.

## 3. Gentræningen blev afgjort af støj
Den første regel var "skift kun, hvis den nye model ikke har højere fejl". To næsten ens modeller lå på 49,39 og 49,91: en forskel på 1 %, som er tilfældig. Reglen er nu: skift, medmindre den nye er over 3 % dårligere.
**Lære:** før du sætter en tærskel, så mål, hvor meget tallet svinger af sig selv. Sig, hvad reglen kan (fange en ødelagt model) og ikke kan.

## 4. Standardtræningen ville stoppe forudsigelsen
`train` uden slutdato trænede til den seneste dato i prisfilen. Efter kl. 13 er det i morgen. Jobbet nægter med rette at forudsige en dato, modellen har trænet på, så morgendagens forudsigelse ville udeblive. Rettet i `9240661`: standard er i går.
**Lære:** to fornuftige regler kan tilsammen blokere systemet. Tænk over, hvad der findes i data på det tidspunkt, jobbet kører.

## 5. Blob Storage opførte sig ikke som en disk
Med blobfuse's standardindstilling fejlede `ingest` ved omdøbningen. Næste indstilling virkede, men andre pods så aldrig ændringen. Kun `--block-cache -o direct_io` klarede begge ([detaljer](../sikkerhed.md#data-på-blob-storage)). Det blev opdaget mod en emulator, før der blev brugt penge.
**Lære:** "monteret som en mappe" betyder ikke, at den opfører sig som en. Test omdøbning, synlighed mellem klienter og låse.

## 6. Azure havde ikke plads
`swedencentral` afviste klyngen, og `polandcentral` kunne ikke levere maskinen. I `belgiumcentral` blev klyngen oprettet, men Terraform glemte den, så nedrivningen hang i over en halv time uden at blive opdaget. `terraform import` gav Terraform den tilbage.
**Lære:** tilladt er ikke det samme som ledigt, og kontrollér altid i Azure selv, hvad der findes. Terraform-state kan være forkert.

## 7. Netværksreglen virkede kun lokalt
I k3d kunne datahentningen ikke nå Kubernetes' API. I AKS kunne den, fordi Cilium behandler API-serveren særskilt.
**Lære:** kør sikkerhedstesten i hvert miljø, ikke kun lokalt.

## Mindre, men gode historier

- **6e-14 ændrede resultatet.** Rust og pandas summerede forskelligt, og test-MAE blev 29,83 i stedet for 29,64 ([eksperimenter](../eksperimenter.md)). Lære: træmodeller er følsomme; gør data bit-ens.
- **En "optimering" i Rust gjorde det værre.** `spawn_blocking` gav under det halve gennemløb ([benchmark](../benchmark.md)). Lære: mål.
- **Python mistede halvdelen af gennemløbet med 16 klienter**, fordi 40 tråde sloges om én CPU. Serveren bruger nu én arbejdstråd (`SPOTPRIS_THREADS`), og gennemløbet ved 16 klienter gik fra 88 til 207 kald/s.
- **Sårbarheder i base-image.** Scanningen fandt to HIGH i `ingest`-imaget; skift til Debian trixie fjernede dem (`17d3435`).
