# Trusselmodel

Skrevet før valget af værktøjer. Målet er at vide, hvad der skal beskyttes og mod hvem, så hvert tiltag har en grund. Hvad der faktisk blev valgt og verificeret, står i [`sikkerhed.md`](sikkerhed.md).

## Systemet kort

Et læringsprojekt i et offentligt git-repo. Det henter offentlige elpriser, træner en model og viser forudsigelser. Der er ingen brugerdata og ingen persondata. Det kører lokalt i k3d og i korte perioder i Azure på studiekredit.

## Aktiver

| Aktiv | Hvad der går galt, hvis det rammes |
|---|---|
| Azure-abonnementet og studiekreditten | Kreditten bliver brugt op, fx til kryptomining. Det vigtigste aktiv |
| Azure-adgang (az-login, kubeconfig, Terraform-state) | Fuld kontrol over abonnementet eller klyngen |
| Modelartefakter (`models/`) | `model.joblib` er pickle: den, der kan skrive filen, kan køre kode i serveren og i jobs |
| Priser og forudsigelser | Forkerte tal og forkert måling af modellen. Priserne kan hentes igen |
| Repoet og CI | Ondsindet kode i `main` bliver til images, der kører i klyngen |
| Grafana-kodeordet | Adgang til dashboards. Lille værdi |

Priserne og forudsigelserne er ikke fortrolige. Det, der tæller, er integritet og omkostning.

## Angribere

| Angriber | Kan | Sandsynlighed |
|---|---|---|
| Automatiske scannere | Finde hemmeligheder i offentlige repos inden for minutter, og finde åbne endpoints | Høj |
| Ondsindet afhængighed eller base-image | Køre kode i build eller i en container | Lav til mellem |
| Angriber med kodekørsel i en pod | Bevæge sig videre til andre pods, API-serveren, internettet eller Azures metadata-tjeneste | Lav |
| Manipuleret svar fra Energinet | Give forkerte priser | Meget lav |

En målrettet, stærk angriber og en ondsindet Azure-medarbejder er uden for rammen.

## Dataflow

```
                      internet                  |  klyngen, namespace spotpris          | lager
                                                |                                       |
 Energinet API <----- HTTPS 443 ----------------+--- ingest (CronJob, bootstrap) ------>| /data
                                                |    predict, evaluate, retrain <------>| /data
 udvikler ---- port-forward / localhost --------+--> serving <---------------------------| /data (kun læs)
                                                |      ^ skrabes af                     |
 udvikler ---- localhost (k3d) -----------------+--> prometheus --> API-server          |
                                                |      ^           <-- kube-state-metrics
 udvikler ---- localhost (k3d) -----------------+--> grafana                            |
 udvikler ---- az / kubectl -------------------------> Azure og API-server
 klyngen  <--- image pull ------------------------ ACR (Azure) / Docker (k3d)
```

Tillidsgrænser: internet mod klynge, pod mod pod, pod mod node, klynge mod Azure, og repo mod det, der bliver kørt.

`/data` er den vigtigste grænse internt: alle komponenter deler den, og den indeholder kode i form af pickle.

## Trusler (STRIDE) og tiltag

| # | STRIDE | Trussel | Tiltag |
|---|---|---|---|
| T1 | Spoofing | Noget udgiver sig for at være Energinet | HTTPS med certifikatkontrol, fast værtsnavn i koden |
| T2 | Tampering | Modelfilen udskiftes og giver kodekørsel | Kun jobs kan skrive i `/data`; serveren monterer skrivebeskyttet. I Azure en læse-identitet til serveren og en skrive-identitet til jobs, ingen kontonøgler |
| T3 | Tampering | Ondsindet afhængighed eller image | Lockfiler, images fastlåst på digest, image- og filscanning, små runtime-images |
| T4 | Repudiation | Ændringer kan ikke spores | Git-historik og PR'er. Modelversion i hver forudsigelse og evaluering. Ingen audit-log i klyngen (bevidst) |
| T5 | Information disclosure | Hemmelighed eller Azure-id committes | `.gitignore`, gitleaks på hele historikken i CI, ingen id'er eller emails i filerne. Undtagelse: hver commit bærer forfatterens emailadresse, og den står i den offentlige historik (se nedenfor) |
| T6 | Information disclosure | En pod stjæler tokens til API-server eller Azure | Ingen ServiceAccount-token, hvor det ikke er nødvendigt. NetworkPolicy spærrer for metadata-tjenesten. Lageradgang er knyttet til ServiceAccount |
| T7 | Denial of service | En pod spiser nodens CPU eller hukommelse | Requests og limits på alle containere |
| T8 | Denial of service / omkostning | Glemt klynge brænder kreditten af | Spending limit kræves af opstartsscriptet, budgetalarm, nedrivningsscript der kontrollerer resultatet |
| T9 | Elevation of privilege | Fra container til node | Pod Security `restricted`: non-root, ingen capabilities, seccomp. Skrivebeskyttet rodfilsystem |
| T10 | Elevation of privilege | Fra pod til resten af klyngen | Default-deny NetworkPolicies i begge retninger, egen ServiceAccount pr. rolle, RBAC kun til det, der læses |
| T11 | Alle | Angreb udefra mod API, Grafana eller Prometheus | Intet udstilles på internettet. k3d binder til `127.0.0.1`; i Azure bruges port-forward |

## Bevidst ikke dækket

- **Emailadressen i commit-historikken.** Git gemmer forfatterens adresse i hver commit, så den er offentlig sammen med repoet. Den kan kun fjernes ved at omskrive historikken. Nye commits kan bruge GitHubs `noreply`-adresse (`git config user.email`).
- **Signering af images og admission-kontrol.** Én udvikler bygger og udruller selv.
- **Signering af modelfilen.** Skriveadgang til `/data` er lig med kodekørsel. Det holdes nede med adgangsstyring alene. Et format uden pickle (serveren i Rust læser `model.json`) ville fjerne problemet.
- **Privat API-server, private endpoints og firewall for udgående trafik.** Koster penge. API-serveren i Azure er offentlig og beskyttet med login; den kan begrænses til egne IP-adresser med en variabel.
- **Filtrering på værtsnavn.** En almindelig NetworkPolicy kan ikke nøjes med `api.energidataservice.dk`. Ingest må nå hele internettet på port 443.
- **TLS og login mellem pods.** Trafikken er intern, og NetworkPolicies bestemmer, hvem der må tale med hvem.
- **Audit-log, Defender og runtime-overvågning.** Koster penge eller er mere, end et forsøgsmiljø kan bære.
- **Kryptering af Secrets i k3d.** Kun Grafanas kodeord, på egen maskine. AKS krypterer etcd i hvile.
- **Udviklerens egen maskine.** Er den kompromitteret, er alt andet ligegyldigt.
