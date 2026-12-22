# Azure og Terraform

## Hvad

Samme system i skyen, rejst og revet ned på kommando. **Terraform** beskriver ressourcerne som kode:

| Ressource | Til |
|---|---|
| Budgetalarm | Oprettes før alt andet |
| AKS (Free, 1 ARM-node `Standard_B2ps_v2`) | Kubernetes |
| Container Registry | Images |
| Storage account med Blob-container | `/data` |
| To managed identities med workload identity | Serveren må læse, jobs må skrive |

Manifesterne er de samme som lokalt. [`deploy/azure/`](../../deploy/azure/) bytter kun lageret ud og tilføjer en regel til API-serveren.

## Hvorfor

- **Ingen nøgler nogen steder.** Lagerkontoen har nøgler slået fra. En pods ServiceAccount veksles til et kortlivet token (**workload identity**).
- **ARM**, fordi det er billigere, og images kan bygges på en Mac uden emulering.
- **Riv altid ned bagefter.** Listeprisen er ca. 0,12 USD i timen (knap 3 USD i døgnet), se [`drift.md`](../drift.md#azure-aks).

## Blob Storage er ikke et filsystem

Det var det sværeste. Blob mountes med **blobfuse**, der lader som om. Afprøvet mod emulatoren Azurite:

- Med standardindstillingen fejlede `ingest` ved omdøbningen (`Input/output error`).
- Med `--block-cache` virkede skrivning, men andre pods så ikke ændringerne.
- `--block-cache -o direct_io` virkede og blev valgt.

To risici står tilbage: fillåsen virker ikke mellem pods, og omdøbning er ikke atomisk (ca. 1 % af læsninger fejlede kortvarigt under 300 hurtige udskiftninger). Detaljer i [`sikkerhed.md`](../sikkerhed.md#data-på-blob-storage).

## Målinger i Azure

<!-- AZURE-RESULTATER -->
**Afventer:** Azure-målingen var ikke færdig, da guiden blev skrevet. Resultaterne fra `scripts/azure-maal.sh azure` indsættes her. k3d-tallene til sammenligning står i [`drift.md`](../drift.md#målinger-k3d-mod-azure): cold start 3,1 s, `/predict` i pod'en p50 5,4 ms.

## Læs disse først

1. [`infra/azure/main.tf`](../../infra/azure/main.tf) – læs oppefra; kommentarerne forklarer valgene
2. [`scripts/azure-up.sh`](../../scripts/azure-up.sh) – tjek abonnement, apply, byg, udrul, bootstrap
3. [`deploy/azure/storage.yaml`](../../deploy/azure/storage.yaml) – de to volumes og mount-indstillingerne
4. [`scripts/azure-down.sh`](../../scripts/azure-down.sh) – river ned og kontrollerer, at intet er tilbage

## Prøv selv

**Det her bruger rigtig kredit.** Læs `azure-up.sh` først. Kræver `az`, `terraform`, Docker og `kubectl`.

```sh
cp infra/azure/terraform.tfvars.example infra/azure/terraform.tfvars   # udfyld budget_email (committes ikke)
az login
scripts/azure-up.sh
scripts/azure-maal.sh azure
scripts/azure-down.sh          # ALTID. Slet ikke Terraform-state før dette
```

## Kontrolspørgsmål

**1. Hvad er Terraform-state, og hvorfor må den ikke slettes, mens ressourcerne findes?**
<details><summary>Svar</summary>Terraforms liste over, hvad den har oprettet. Uden den ved den ikke, hvad der skal slettes, og man må rydde op i hånden.</details>

**2. Hvorfor to identiteter til lageret?**
<details><summary>Svar</summary>Least privilege: bliver serveren kompromitteret, kan den ikke udskifte modelfilen.</details>

**3. Hvorfor Blob Storage og ikke en disk, når blobfuse giver så meget bøvl?**
<details><summary>Svar</summary>Planen krævede det, og det kan deles af flere pods og noder. En managed disk havde opført sig som et rigtigt filsystem, men kun på én node. Det er et ærligt kompromis, ikke det oplagte valg.</details>

**4. Hvad forventes anderledes i Azure end i k3d?**
<details><summary>Svar</summary>Latency (hvert kald spørger Blob Storage, om filer er ændret), image pull, og NetworkPolicies håndhæves af Cilium. Om forventningen holder, afgør målingen.</details>
