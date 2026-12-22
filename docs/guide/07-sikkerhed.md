# Sikkerhed

## Hvad og hvorfor

Først blev [trusselmodellen](../trusselmodel.md) skrevet (hvad skal beskyttes, mod hvem), derefter valgt tiltag. Der er ingen persondata. Det, der tæller, er **Azure-kreditten** (kryptomining, glemt klynge) og at ingen kan **skrive i `/data`** (modelfilen er pickle og kan indeholde kode).

| Tiltag | Mod hvad |
|---|---|
| Pod Security `restricted`: non-root, ingen capabilities, skrivebeskyttet rodfilsystem | At en kompromitteret container når noden |
| NetworkPolicies med **default-deny** ind og ud | At en pod når andre pods, API-serveren eller internettet |
| Egen ServiceAccount pr. rolle, ingen token hvor det ikke bruges | Stjålne tokens |
| RBAC: kun Prometheus og kube-state-metrics må læse i API'et | For brede rettigheder |
| Distroless-images til Rust, images låst på digest, lockfiler | Ondsindede afhængigheder, få pakker at angribe |
| gitleaks og trivy i CI ([`ci.yml`](../../.github/workflows/ci.yml)) | Hemmeligheder og kendte sårbarheder |
| Intet udstilles på internettet | Angreb udefra |

Kun `ingest` (og bootstrap-pod'en) må ud på nettet, og kun til DNS og port 443.

## Hvad der ikke er dækket

Bevidst udeladt: signering af images og model, privat API-server, filtrering på værtsnavn, TLS mellem pods, audit-log. Debian-pakkerne i Python-imaget havde 53 HIGH-fund uden udgivet rettelse på måledagen. Den fulde liste står i [`sikkerhed.md`](../sikkerhed.md).

## Læs disse først

1. [`docs/trusselmodel.md`](../trusselmodel.md) – STRIDE-tabellen
2. [`deploy/base/networkpolicy.yaml`](../../deploy/base/networkpolicy.yaml) – `default-deny` og `ingest-egress`
3. [`deploy/base/namespace.yaml`](../../deploy/base/namespace.yaml) og [`serviceaccounts.yaml`](../../deploy/base/serviceaccounts.yaml)
4. [`scripts/sikkerhed-test.sh`](../../scripts/sikkerhed-test.sh) – beviser både det tilladte og det spærrede

## Prøv selv

Kræver `make demo`.

```sh
make sikkerhed-test
alias k='kubectl --context k3d-spotpris -n spotpris'
k get networkpolicy
k run forbudt --image=busybox --restart=Never     # afvises af Pod Security
k auth can-i get secrets --as=system:serviceaccount:spotpris:spotpris-job   # no
make scan                                         # kræver trivy installeret
```

## Kontrolspørgsmål

**1. Hvorfor teste, at noget er tilladt, og ikke kun at det er spærret?**
<details><summary>Svar</summary>Hvis alt er i stykker, "består" alle spærretests. De tilladte veje viser, at testen måler reglerne.</details>

**2. Hvad er begrænsningen ved `ingest-egress`?**
<details><summary>Svar</summary>Den kan ikke filtrere på værtsnavn, så ingest må nå hele internettet på port 443, ikke kun Energinet.</details>

**3. Hvorfor er `/data` den vigtigste grænse internt?**
<details><summary>Svar</summary>Alle deler den, og <code>model.joblib</code> er pickle: at indlæse den kan køre vilkårlig kode. Derfor kan serveren kun læse, og i Azure har den en læse-identitet.</details>

**4. Stopper budgetalarmen forbruget?**
<details><summary>Svar</summary>Nej, den sender en mail. Det er spending limit på studieabonnementet, der stopper, og <code>azure-up.sh</code> nægter at køre uden.</details>
