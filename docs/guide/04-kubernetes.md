# Kubernetes og drift

## Hvad

`make demo` laver en k3d-klynge (Kubernetes i Docker) med 1 server-node og 2 agent-noder og udruller:

- **Deployment** `spotpris`: 2 server-pods på hver sin node, bag en **Service**.
- **CronJobs**: `ingest`, `predict`, `evaluate-day`, `retrain`.
- Et engangs-**Job** (bootstrap): hent historik, træn, afspil ugerne siden 18/11-2026, forudsig i morgen.
- Prometheus, kube-state-metrics og Grafana.
- Et **volume** `/data`, som alle deler.

## Hvorfor

- **Ét image til server og jobs**, så de altid har samme kode.
- **`base` og overlays.** [`deploy/base/`](../../deploy/base/) er ens overalt; `deploy/k3d/` og `deploy/azure/` indeholder kun forskellene (lager, porte). Værktøjet hedder kustomize.
- **Image-tag = image-ID.** En kodeændring giver et nyt tag og dermed en udrulning.
- **To replicas, `maxUnavailable: 0`, `preStop`-pause på 5 s:** opdateringer og sletninger uden tabte kald.
- **`tolerationSeconds: 10`:** pods flyttes fra en død node efter 10 s i stedet for standardens 300.
- **`concurrencyPolicy: Forbid`** gælder kun inden for ét CronJob. Derfor pauser `make run-job` alle CronJobs via [`paused.sh`](../../deploy/k3d/paused.sh).

## Hvad forsøgene viste

Fra [`forsoeg.md`](../forsoeg.md):

| Forsøg | Resultat |
|---|---|
| Slet en pod | 2/2 klar efter 7,5 s, 0 af 67 kald fejlede |
| Stop en node | 34 af 56 kald fejlede i de første ca. 49 s; ny pod klar efter ca. 63 s |
| Ødelagt kommando / for lidt hukommelse | `CrashLoopBackOff`; årsagen findes med `describe` og `logs --previous` |

To replicas fjerner altså ikke nedetid ved en nodedød: Service'en sender kald til den døde pod, indtil control plane opdager det (ca. 47 s).

## Læs disse først

1. [`deploy/base/serving.yaml`](../../deploy/base/serving.yaml) – probes, resources, spredning. Hver linje har en kommentar
2. [`deploy/base/cronjobs.yaml`](../../deploy/base/cronjobs.yaml) – start med `predict`
3. [`Makefile`](../../Makefile) – `demo`, `images`, `deploy`, `bootstrap`
4. [`serving/python/Dockerfile`](../../serving/python/Dockerfile) – to trin: byg, derefter et lille runtime-image uden root

## Prøv selv

```sh
make demo                      # første gang tager det en del minutter
alias k='kubectl --context k3d-spotpris -n spotpris'
k get pods -o wide
k get cronjobs
k logs deploy/spotpris
make run-job JOB=predict       # findes morgendagens forudsigelse, skrives intet
k delete pod <navn> && k get pods -w
make down                      # data bliver liggende i data/cluster
```

API: `http://127.0.0.1:18000/predict`. Nodedøds-forsøget står trin for trin i [`forsoeg.md`](../forsoeg.md).

## Kontrolspørgsmål

**1. Hvad er forskellen på liveness-, readiness- og startup-probe?**
<details><summary>Svar</summary>Startup: giv processen tid til at starte (op til 60 s). Liveness: fejler den, genstartes containeren. Readiness: fejler den, får pod'en ingen trafik, men genstartes ikke.</details>

**2. Hvorfor overlever en Deployment-pod en nodedød, men en "bar" pod ikke?**
<details><summary>Svar</summary>Deployment'ets ReplicaSet holder øje med antallet og laver en ny pod på en rask node. En bar pod har ingen ejer, der tæller.</details>

**3. Hvad betyder `CrashLoopBackOff`?**
<details><summary>Svar</summary>Ikke selve fejlen, kun at containeren bliver ved med at dø, og der ventes længere før hvert nyt forsøg. Exit-koden findes med <code>describe</code> (137 = dræbt, typisk OOMKilled), beskeden med <code>logs --previous</code>.</details>

**4. Hvorfor har serveren `/data` monteret skrivebeskyttet?**
<details><summary>Svar</summary>Den behøver kun at læse. <code>model.joblib</code> er pickle: den, der kan skrive filen, kan køre kode i serveren.</details>

**5. Hvorfor virker lageret i k3d ikke i en rigtig klynge?**
<details><summary>Svar</summary>Det er en <code>hostPath</code>: alle "noder" er containere på samme Mac og ser samme mappe. Rigtige noder kræver delt lager, i Azure Blob Storage.</details>
