# Backtest: hvor god er modellen uden for testperioden?

Kørt 22. december 2026 med `spotpris-backtest` på DK1. Testperiode 1. januar 2021 – 22. december 2026: 2.182 døgn, 52.356 timer, 72 månedlige modeller. Ingen døgn er sprunget over.

## Kort svar

- Samlet slår modellen "samme pris som i går" med **2,46 EUR/MWh** (32,52 mod 34,98, altså 7 %). 95 %-intervallet er [1,08; 3,67] med uge-blokke og [0,45; 4,00] med måneds-blokke.
- **I 2022 taber modellen** (63,29 mod 59,66). I 2021 er forspringet så lille, at det ikke kan skelnes fra nul.
- Fra 2023 vinder den hvert år med 12–15 % og i alle 48 måneder. August 2023 er dog reelt uafgjort (24,12 mod 24,15).
- Testresultatet fra 2026 (29,64 mod 33,65) er altså repræsentativt for 2023–2026, men ikke for urolige år.

## MAE og RMSE

EUR/MWh, lavest er bedst. D-7 er "samme pris som for en uge siden".

| År | MAE model | MAE i går | MAE D-7 | RMSE model | RMSE i går | RMSE D-7 | Model mod i går |
|---|--:|--:|--:|--:|--:|--:|--:|
| 2021 | 25,31 | 26,61 | 33,79 | 44,66 | 46,30 | 58,71 | +4,9 % |
| **2022** | **63,29** | **59,66** | 91,66 | **89,72** | **84,76** | 121,60 | **−6,1 %** |
| 2023 | 26,23 | 29,98 | 38,58 | 36,68 | 43,25 | 53,66 | +12,5 % |
| 2024 | 24,92 | 28,90 | 37,75 | 37,39 | 44,50 | 59,02 | +13,7 % |
| 2025 | 24,87 | 29,15 | 38,05 | 35,87 | 43,67 | 54,81 | +14,7 % |
| 2026 (til 22/12) | 30,49 | 35,63 | 49,94 | 48,99 | 57,61 | 77,70 | +14,4 % |
| **Samlet** | **32,52** | **34,98** | **48,28** | **52,41** | **55,37** | **74,86** | **+7,0 %** |

Modellen taber til "i går" i 9 af 72 måneder: januar, juni og september 2021 samt marts, maj, juni, august, september og december 2022. Værst er august 2022 (125,28 mod 82,49) og marts 2022 (96,78 mod 68,01). Alle måneder står i [`vinduer.csv`](../backtest/resultater/vinduer.csv).

En sandsynlig forklaring på 2022 er, at priserne nåede niveauer, som modellen ikke havde set i træningen, og at beslutningstræer ikke kan forudsige højere, end de har set. "Samme pris som i går" følger derimod straks med. Det er ikke testet særskilt.

## Usikkerhed

Timefejl hænger sammen (en urolig uge er svær hele ugen), så enkelte timer kan ikke trækkes hver for sig. Blok-bootstrap trækker i stedet hele uger (eller måneder) med tilbagelægning 10.000 gange og ser, hvor meget gennemsnittet svinger.

Forskel i MAE, "i går" minus model. Positivt tal: modellen er bedst.

| Periode | Forskel | 95 %-interval (uger) | Klar? |
|---|--:|---|---|
| Samlet | 2,46 | [1,08; 3,67] | ja |
| 2021 | 1,30 | [−0,95; 3,37] | nej |
| 2022 | −3,63 | [−10,83; 2,40] | nej |
| 2023 | 3,75 | [2,49; 5,01] | ja |
| 2024 | 3,97 | [2,59; 5,34] | ja |
| 2025 | 4,28 | [2,85; 5,68] | ja |
| 2026 | 5,15 | [3,77; 6,49] | ja |

2022 er altså dårligere i tallene, men udsvingene er så store, at ét års data ikke kan afgøre, om modellen reelt er ringere end "i går" i sådan et år. Mod D-7 vinder modellen klart alle år.

Bootstrap dækker kun, hvilke uger der tilfældigvis er med. Træningsstøjen kommer oveni, se næste afsnit.

### Træningsstøj

Støj på 1e-9 i priserne flytter enkelte splits i træerne, og ét års test giver 29,4–29,9 (se [`eksperimenter.md`](eksperimenter.md)). Hele backtesten er derfor kørt tre gange mere med sådan støj (`--noise-seed 1`, `2`, `3`). MAE for modellen:

| År | Uden støj | Frø 1 | Frø 2 | Frø 3 | Spænd |
|---|--:|--:|--:|--:|--:|
| 2021 | 25,31 | 25,38 | 25,32 | 25,39 | 0,08 |
| 2022 | 63,29 | 63,37 | 63,56 | 63,34 | 0,27 |
| 2023 | 26,23 | 26,20 | 26,22 | 26,40 | 0,20 |
| 2024 | 24,92 | 24,94 | 25,05 | 25,05 | 0,13 |
| 2025 | 24,87 | 24,92 | 24,80 | 24,95 | 0,15 |
| 2026 | 30,49 | 30,55 | 30,46 | 30,52 | 0,10 |
| Samlet | 32,52 | 32,57 | 32,57 | 32,61 | 0,09 |

Samlet flytter tallet sig 0,09 EUR/MWh. Forspringet på cirka 2,4 EUR/MWh er altså langt større end støjen, og fortegnet er det samme i alle år og kørsler. Forskelle under et par tiendedele betyder ikke noget. Rå tal: [`stoej.csv`](../backtest/resultater/stoej.csv).

### Betyder den månedlige gentræning noget?

Ja, meget. Samme kørsel med kun én træning om året (`--window-months 12`):

| År | Månedlig | Årlig | I går |
|---|--:|--:|--:|
| 2021 | 25,31 | 44,04 | 26,61 |
| 2022 | 63,29 | 89,14 | 59,66 |
| 2023 | 26,23 | 27,17 | 29,98 |
| 2024 | 24,92 | 25,72 | 28,90 |
| 2025 | 24,87 | 25,37 | 29,15 |
| 2026 | 30,49 | 31,38 | 35,63 |
| Samlet | 32,52 | 40,50 | 34,98 |

Med årlig træning taber modellen samlet til "i går" (40,50 mod 34,98), især i 2021 og 2022, hvor prisniveauet steg kraftigt. Fra 2023 er gevinsten ved månedlig træning under 1 EUR/MWh. Rå tal: [`aarlig-traening.csv`](../backtest/resultater/aarlig-traening.csv).

## Batteri

**Det her er ikke en handelsstrategi.** Det er en måde at se forudsigelsernes værdi i euro. Der regnes uden tariffer, afgifter, slid på batteriet, budstrategi og markedspåvirkning. Med dem ville overskuddet være væsentligt mindre og måske negativt.

Regler: højst 1 MWh købes og højst 0,5 MW, altså to timers opladning. 90 % kan sælges igen. Højst én cyklus i døgnet, al opladning før al afladning. Timerne vælges ud fra forudsigelsen og afregnes med de rigtige priser. Forventes intet overskud, står batteriet stille. "Perfekt" er samme regler, når priserne kendes på forhånd, altså det højst mulige.

| År | Model, EUR | I går, EUR | D-7, EUR | Perfekt, EUR | Model, andel af perfekt | I går, andel |
|---|--:|--:|--:|--:|--:|--:|
| 2021 | 13.138 | 12.867 | **13.722** | 19.770 | 66 % | 65 % |
| 2022 | 32.389 | **33.949** | 33.415 | 47.010 | 69 % | 72 % |
| 2023 | 19.380 | 17.964 | 18.431 | 24.967 | 78 % | 72 % |
| 2024 | 23.102 | 21.006 | 20.637 | 27.613 | 84 % | 76 % |
| 2025 | 29.033 | 26.932 | 26.471 | 32.619 | 89 % | 83 % |
| 2026 | 36.060 | 34.719 | 34.864 | 40.077 | 90 % | 87 % |
| **Samlet** | **153.103** | **147.438** | **147.540** | **192.054** | **80 %** | **77 %** |

Model minus "i går" er 2,60 EUR pr. døgn, 95 %-interval [1,04; 4,01] med uger. I 2021 og 2022 er forskellen ikke klar, og de to år er D-7 bedre end modellen.

D-7 har en meget højere MAE end "i går", men tjener omtrent det samme. Batteriet har nemlig kun brug for at ramme, **hvornår** prisen er lav og høj, ikke niveauet. Derfor kan MAE og euro godt pege hver sin vej.

## Look-ahead bias: sådan ser det ud, når man snyder

> **Tallene i dette afsnit er forkerte med vilje og må aldrig bruges som resultater.** Modellerne har trænet på de priser, de bedømmes på. De ligger for sig i [`laekage/SNYD-resultater.json`](../backtest/resultater/laekage/SNYD-resultater.json).

| År | Rigtigt | SNYD: testmåneden med i træningen | SNYD: én model trænet på alt |
|---|--:|--:|--:|
| 2021 | 25,31 | ~~19,85~~ | ~~19,25~~ |
| 2022 | 63,29 | ~~42,32~~ | ~~44,83~~ |
| 2023 | 26,23 | ~~20,46~~ | ~~21,16~~ |
| 2024 | 24,92 | ~~20,49~~ | ~~21,16~~ |
| 2025 | 24,87 | ~~21,27~~ | ~~21,71~~ |
| 2026 | 30,49 | ~~26,32~~ | ~~26,28~~ |
| **Samlet MAE** | **32,52** | ~~25,11~~ | ~~25,73~~ |
| Ser så meget bedre ud | | ~~23 %~~ | ~~21 %~~ |

Med snyd "vinder" modellen også stort i 2022. Et tilfældigt split af timerne i træning og test er samme fejl i en anden form (naboer til testtimerne ender i træningen); den variant er ikke kørt.

Selv den første slags er let at begå: det kræver kun, at `--train-end` er en måned for sen.

## Metode

For hver kalendermåned:

1. Motoren skærer priserne ved månedens første dag og skriver dem til en prisfil i en scratch-mappe.
2. Python træner på den fil med `python -m spotpris_model.train` (samme features og hyperparametre som i drift, træning fra 1. november 2019, voksende vindue).
3. Rust indlæser `model.json` og forudsiger månedens dage én ad gangen. Hver dag D får kun priser til og med D-1.
4. Først derefter hentes facit, og fejlen regnes.

Alle tre forudsigelser måles på de samme timer: dem, hvor både "i går" og D-7 findes. Det udelader nogle få timer omkring skiftet til sommertid.

### Hvordan look-ahead forhindres

- `History` ejer priserne, og listen er privat. Den ærlige del får kun en `KnownPrices` for dag D, som er skåret ved midnat før D. Features kan kun laves for netop D.
- Træneren får kun `KnownPrices` for vinduets første dag, og Python får en fil, der slutter samme sted. Motoren afviser en model, hvis `train_end` ikke passer.
- Den eneste vej udenom hedder `deliberate_leak_through` og bruges kun af `leak.rs`.
- Tests: fremtidige priser erstattes med 9999, og træningsdata, features og forudsigelser skal være uændrede (`rust/backtest/src/history.rs` og `tests/no_look_ahead.rs`). To `compile_fail`-tests viser, at typen ikke kan bygges udenom.

Kontrol af motoren: ét vindue med træning til 31/12-2025 og test 1/1 – 17/11 2026 giver præcis **29,64** mod 33,65, som i [`PLAN.md`](../PLAN.md).

## Forbehold

- **Opskriften kender en del af fortiden.** Features og hyperparametre blev valgt i E3 på data fra før 2026. Motoren forhindrer look-ahead i træning og forudsigelse, men ikke i det valg. Resultaterne for 2021–2025 er derfor snarere lidt for gode end for dårlige. Kun 2026 var holdt helt ude.
- **Lidt data i starten.** Modellen for januar 2021 har kun 14 måneder at lære af.
- **Gentræningsreglen er ikke simuleret.** I drift kan en ny model afvises (se [`drift.md`](drift.md)); her tages den altid i brug.
- **Priserne er dem, der ligger hos Energinet i dag.** Eventuelle senere rettelser kendes ikke.
- **Markedet har ændret sig.** Fra 1. oktober 2025 er priserne gennemsnit af kvarterer.
- **Ét område.** Intet her siger noget om DK2.

## Gentag kørslen

```sh
make backtest                     # DATA_DIR=data, skriver i backtest/resultater/
make backtest DATA_DIR=/en/mappe
```

`DATA_DIR` læses kun. Der trænes i `target/backtest-scratch`, så `models/current.json` ikke røres. Flere valg: `cargo run --release -p spotpris-backtest -- --help`.

Prisfilen skal have gennemsnit afrundet til 8 decimaler. En fil hentet før den rettelse giver 29,83 i stedet for 29,64 i kontrollen ovenfor; kør `spotpris-ingest --from 2025-10-01` først. Resultaterne her er lavet på en afrundet kopi.
