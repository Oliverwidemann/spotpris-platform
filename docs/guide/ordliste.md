# Ordliste

## Elmarked og ML

| Ord | Betydning |
|---|---|
| Spotpris / day-ahead | Elpris, fastsat ved auktion dagen før levering |
| DK1 / DK2 | Danmark vest / øst for Storebælt |
| EUR/MWh | Prisenheden. 100 EUR/MWh er ca. 0,75 kr. pr. kWh før tariffer og afgifter |
| Baseline | Simpelt gæt, modellen skal slå |
| Feature | Et input-tal til modellen |
| Gradient boosting | Mange små beslutningstræer, der hver retter lidt på de foregående |
| Hyperparametre | Indstillinger, der vælges før træning |
| MAE / RMSE | Gennemsnitlig fejl / samme, men store fejl straffes hårdere |
| Leakage, look-ahead | Modellen får viden, den ikke ville have haft |
| Walk-forward | Gentagen træning og test, der altid går fremad i tid |
| Bootstrap | Træk data igen og igen for at se, hvor usikkert et tal er |
| In-sample | Data, modellen har trænet på |
| Concept drift | Verden ændrer sig, så en gammel model bliver dårligere |
| Training/serving skew | Features regnes forskelligt i træning og drift |

## Kubernetes og drift

| Ord | Betydning |
|---|---|
| Image / container | Pakket program / kørende udgave af det |
| Pod | Mindste enhed i Kubernetes, typisk én container |
| Node | Maskine i klyngen |
| Deployment / ReplicaSet | Ønske om N ens pods / det, der holder antallet |
| Service | Fast adresse foran pods |
| Job / CronJob | Kør til færdig / efter en tidsplan |
| PV / PVC | Et lager / en pods bestilling på lager |
| Probe | Klyngens sundhedstjek |
| k3d / AKS | Lille klynge i Docker / Azures Kubernetes |
| kustomize | Fælles manifester plus forskelle pr. miljø |
| Prometheus / Grafana | Samler målinger / viser dem |
| p50 / p99 | Halvdelen / 99 % af kaldene er hurtigere end dette |
| Cold start | Tid fra intet til første svar |
| Idempotent | Kan køres igen uden at ændre resultatet |

## Sikkerhed og sky

| Ord | Betydning |
|---|---|
| RBAC | Rettigheder efter rolle |
| ServiceAccount | En pods identitet |
| NetworkPolicy | Firewall mellem pods |
| Workload / managed identity | Login til Azure uden gemte nøgler |
| Blob Storage / blobfuse | Azures fillager / værktøj, der monterer det som mappe |
| Terraform / state | Infrastruktur som kode / listen over det oprettede |
| Distroless | Image uden shell og pakkemanager |
| Pickle | Pythons serialisering; indlæsning kan køre kode |
| STRIDE | Huskeliste over trusselstyper til trusselmodeller |
