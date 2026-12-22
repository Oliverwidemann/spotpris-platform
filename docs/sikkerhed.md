# Sikkerhed

Tiltagene fra [`trusselmodel.md`](trusselmodel.md), hvordan de er afprøvet, og hvad der er tilbage.

## I klyngen (`deploy/base/`)

| Tiltag | Indhold |
|---|---|
| Pod Security | Namespacet håndhæver `restricted`. Alle containere: non-root, ingen capabilities, `RuntimeDefault` seccomp, skrivebeskyttet rodfilsystem, requests og limits |
| ServiceAccounts | `spotpris-serving`, `spotpris-job`, `grafana` og `default` får intet token. Kun Prometheus og kube-state-metrics har et |
| RBAC | Prometheus: læse pods. kube-state-metrics: liste pods, jobs og cronjobs. Begge kun i eget namespace |
| NetworkPolicies | Default-deny ind og ud. Tabellen nedenfor er hele listen af undtagelser |
| Secrets | Grafanas kodeord laves tilfældigt ved udrulning, gives via stdin og læses af Grafana fra en fil. Det står ikke i git |

| Fra | Til | Port |
|---|---|--:|
| ingest og bootstrap | DNS | 53 |
| ingest og bootstrap | offentlige adresser (ikke private net eller `169.254.0.0/16`) | 443 |
| Prometheus | serveren, kube-state-metrics, DNS, API-serveren | 8000, 8080, 53, 6443 (AKS: 443) |
| Grafana | Prometheus, DNS | 9090, 53 |
| kun k3d: Docker-nettet og nodernes egne adresser | serveren, Grafana, Prometheus (NodePorts) | 8000, 3000, 9090 |

Serveren, `predict`, `evaluate-day` og `retrain` har ingen udgående adgang overhovedet.

Begrænsninger:
- Reglerne gælder pr. pod. Bootstrap-pod'ens træningscontainere har derfor samme netadgang som dens backfill.
- Labels afgør adgangen. Den, der kan oprette pods i namespacet, kan vælge dem.
- Blob-mountet i Azure kører på noden og er ikke omfattet af NetworkPolicies.

## Afprøvning

`make sikkerhed-test` (i Azure køres den af `azure-up.sh`). Kørt på k3d 22. december 2026:

```text
== NetworkPolicies (k3d-spotpris)
OK  tilladt   proeve-ingest (app=spotpris-job,spotpris/internet=https) -> api.energidataservice.dk:443
OK  spaerret  proeve-ingest (...) -> 1.1.1.1:80
OK  spaerret  proeve-ingest (...) -> 169.254.169.254:80
OK  spaerret  proeve-ingest (...) -> <prometheus>:9090
OK  spaerret  proeve-ingest (...) -> <serving>:8000
OK  spaerret  proeve-ingest (...) -> kubernetes.default.svc:443
OK  spaerret  proeve-job (app=spotpris-job) -> 1.1.1.1:443, Energinet, serving, Prometheus
OK  spaerret  proeve-ukendt (app=ukendt) -> serving, Prometheus, Grafana, kube-state-metrics, internettet
OK  tilladt   prometheus -> <serving>:8000, <kube-state-metrics>:8080
OK  spaerret  prometheus -> <grafana>:3000, 1.1.1.1:443
OK  tilladt   grafana -> <prometheus>:9090
OK  spaerret  grafana -> <serving>:8000, 1.1.1.1:443
OK  spaerret  serving -> 1.1.1.1:443, <prometheus>:9090
== ServiceAccount-tokens
OK  spaerret  token i spotpris
OK  spaerret  token i grafana
== RBAC
OK  tilladt   prometheus maa list pods
OK  spaerret  prometheus maa get secrets / delete pods
OK  tilladt   kube-state-metrics maa list jobs.batch
OK  spaerret  kube-state-metrics maa get secrets
OK  spaerret  spotpris-serving maa list pods
OK  spaerret  spotpris-job maa get secrets
== Pod Security (restricted)
OK  spaerret  pod uden securityContext: Error from server (Forbidden)
```

Udskriften er forkortet; prøvens egen udskrift har én linje pr. mål. `169.254.169.254` findes ikke i k3d, så den linje beviser først noget i Azure.

Desuden kørt med reglerne slået til: `bootstrap`, `ingest`, `predict` og `evaluate-day` som jobs, Prometheus' tre targets (alle `up`), og API, Grafana og Prometheus fra Mac'en.

## Azure (`infra/azure/`, `deploy/azure/`)

Skrevet, valideret og planlagt, men **ikke kørt** endnu.

- AKS Free med én node, OIDC og workload identity, Cilium til NetworkPolicies.
- Lagerkontoen har kontonøgler og anonym adgang slået fra. Der findes derfor ingen nøgle, der kan lække.
- To identiteter med rolle på containeren: serveren `Storage Blob Data Reader`, jobs `Storage Blob Data Contributor`. Hver er bundet til én ServiceAccount.
- ACR uden admin-bruger; noden har `AcrPull`.
- Budgetalarm på abonnementet, oprettet før de andre ressourcer. Den stopper intet. Det gør spending limit, som `azure-up.sh` kræver.

### `/data` på Blob Storage

Blobfuse er ikke et rigtigt filsystem. Indstillingerne er afprøvet med blobfuse2 2.5.1 mod emulatoren Azurite (ikke mod Azure, og med kontonøgle i stedet for workload identity):

| Indstilling | Resultat |
|---|---|
| Standard (file cache), også med `direct_io` eller anden cache-tid | `ingest` fejler med `Input/output error` ved omdøbningen |
| File cache med `--file-cache-timeout=0` | Også Pythons atomiske skrivning fejlede |
| `--block-cache` | Begge virker, men andre mounts så ikke ændringer, heller ikke efter 90 s |
| `--block-cache -o direct_io` (valgt) | Begge virker, ændringer ses straks. Hele forløbet (træning, replay, predict, evaluate, retrain, server) kørte igennem |

Risici, der er tilbage:

| Risiko | Konsekvens | Hvorfor det accepteres |
|---|---|---|
| **Fillåsen virker ikke mellem pods.** Hver pod har sit eget mount (målt: to mounts fik begge låsen) | To samtidige `ingest` kan overskrive hinanden | CronJobs har `concurrencyPolicy: Forbid`, og manuelle jobs startes via `paused.sh`. Næste kørsel henter de seneste 3 dage igen |
| **Omdøbning er ikke atomisk** (kopiér og slet) | Under 300 hurtige udskiftninger gav cirka 1 % af læsningerne på et andet mount kortvarigt `EIO` eller "findes ikke" | Filer skiftes få gange i døgnet. Serveren beholder den forrige udgave, hvis en læsning fejler. Et job, der rammer det, prøves igen |
| Intet caches | Hvert kald til serveren spørger Blob Storage | Højere latency og få øre i transaktioner |
| Azure opfører sig anderledes end Azurite, eller AKS har en anden blobfuse-version | Mount eller job fejler | Ses straks ved bootstrap. Alternativet er en managed disk (`ReadWriteOnce`), som passer til én node |

Azure Files ville give SMB-låse på tværs af pods, men planen kræver Blob Storage til modelartefakter, og Files kræver kontonøgle i den almindelige opsætning.

## Scanning

| Scanning | Resultat 22. december 2026 |
|---|---|
| gitleaks, hele historikken (også i CI) | Ingen fund |
| trivy fs: afhængigheder, hemmeligheder, konfiguration (også i CI) | Grøn; to undtagelser begrundet nedenfor |
| trivy image | Se nedenfor. Ingen CRITICAL |

| Image | HIGH med rettelse | HIGH uden rettelse | Vurdering |
|---|--:|--:|---|
| `spotpris-serving` | 0 | 53 | Debians pakker i base-imaget, ingen rettelse udgivet endnu. Imaget genbygges, når den kommer |
| `spotpris-ingest` | 2 (`libc6`, `libssl3`) | 1 | **Skal rettes:** skift til `rust:1.98.1-slim-trixie` og `distroless/cc-debian13`, som giver 0 fund |
| `kube-state-metrics:v2.21.0` | 0 | 0 | |
| `prometheus:v3.17.0` | Go-biblioteker | | Nyeste version. Fundene venter på en udgivelse bygget med ny Go. Intet er udstillet på internettet |
| `grafana:13.4.1` | busybox, OpenSSL, Go i medfølgende plugins | | Nyeste version (22. december). Vi bruger kun Prometheus-datakilden |

Undtagelser i Terraform (`#trivy:ignore` i `main.tf`):

| Regel | Begrundelse |
|---|---|
| AZU-0041: API-serveren er ikke begrænset til IP-adresser | En bærbar skifter adresse. Kræver login, og `api_authorized_ip_ranges` kan sættes |
| AZU-0012: ingen netværksregler på lagerkontoen | Kræver selvstyret VNet. Kun Entra-identiteter med en rolle har adgang |

Ikke dækket i Azure ud over listen i trusselmodellen: lokale Kubernetes-konti er slået til (simplere login end Entra-integration), og Terraform-state ligger ukrypteret på udviklerens maskine.
