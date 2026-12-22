# Forsøg i klyngen

Kørt 22. december 2026 i k3d-klyngen `spotpris` (1 server, 2 agents, k3s v1.36.4) efter `make demo`. Outputtet er klippet ned til de relevante linjer. Alle kommandoer antager:

```sh
alias k='kubectl --context k3d-spotpris -n spotpris'
```

Nedetid måles med `sh deploy/k3d/forsoeg/maal.sh > maaling.log` i et andet vindue. Det kalder `/predict` gennem server-noden og skriver statuskoden for hvert kald.

## a) Slet en pod

```console
$ k get pods -l app=spotpris -o wide
NAME                        READY   STATUS    AGE   NODE
spotpris-65b8d4dd9b-9mxpw   1/1     Running   8m    k3d-spotpris-agent-0
spotpris-65b8d4dd9b-ghfdr   1/1     Running   8m    k3d-spotpris-agent-1

$ k delete pod/spotpris-65b8d4dd9b-9mxpw
pod "spotpris-65b8d4dd9b-9mxpw" deleted from spotpris namespace

$ k get pods -l app=spotpris -o wide
NAME                        READY   STATUS    AGE     NODE
spotpris-65b8d4dd9b-ghfdr   1/1     Running   8m12s   k3d-spotpris-agent-1
spotpris-65b8d4dd9b-htsg6   1/1     Running   6s      k3d-spotpris-agent-0
```

**Resultat:** 2/2 klar efter 7,5 s. 67 kald undervejs, **0 fejl**.

ReplicaSet'et så, at der kun var én pod, hvor der skulle være to, og lavede en ny med et nyt navn. Ingen kald fejlede, fordi den anden replica tog trafikken, og fordi `preStop` venter 5 s, så Service'en når at fjerne pod'en, før den lukker.

## b) En node dør

Før forsøget lægges en **bar Pod** (uden Deployment) på samme node. Den har samme image og samme korte toleration som serveren.

```sh
TAG=$(docker image inspect spotpris-serving:dev --format '{{.Id}}' | cut -d: -f2 | cut -c1-12)
sed "s/spotpris-serving:dev/spotpris-serving:$TAG/" deploy/k3d/forsoeg/bar-pod.yaml | k apply -f -
docker stop k3d-spotpris-agent-0
k get nodes; k get pods -o wide      # gentaget hvert 2. sekund
```

```console
--- t+1 s
node k3d-spotpris-agent-0 Ready
pod  bar-pod                   1/1 Running      k3d-spotpris-agent-0
pod  spotpris-65b8d4dd9b-ghfdr 1/1 Running      k3d-spotpris-agent-1
pod  spotpris-65b8d4dd9b-htsg6 1/1 Running      k3d-spotpris-agent-0
--- t+47 s
node k3d-spotpris-agent-0 NotReady
pod  (uændret)
--- t+58 s
pod  bar-pod                   1/1 Terminating  k3d-spotpris-agent-0
pod  spotpris-65b8d4dd9b-ghfdr 1/1 Running      k3d-spotpris-agent-1
pod  spotpris-65b8d4dd9b-htsg6 1/1 Terminating  k3d-spotpris-agent-0
pod  spotpris-65b8d4dd9b-vvn6c 0/1 Running      k3d-spotpris-server-0
--- t+63 s
pod  spotpris-65b8d4dd9b-vvn6c 1/1 Running      k3d-spotpris-server-0
--- t+122 s
pod  bar-pod                   1/1 Terminating  k3d-spotpris-agent-0      (ingen erstatning)

$ k get events | grep TaintManager
Normal  TaintManagerEviction  pod/spotpris-65b8d4dd9b-htsg6  Marking for deletion Pod spotpris/spotpris-65b8d4dd9b-htsg6
Normal  TaintManagerEviction  pod/bar-pod                    Marking for deletion Pod spotpris/bar-pod
```

| Målt fra `docker stop` | |
|---|--:|
| Noden markeret `NotReady` | ca. 47 s |
| Ny pod oprettet | ca. 58 s |
| Ny pod klar (2/2 igen) | ca. 63 s |
| Sidste fejlede kald | 48,5 s |
| Kald i vinduet 0–49 s | 56, heraf 34 fejl (timeout) |
| Længste sammenhængende udfald | 8,9 s |
| Fejl efter t+49 s | 0 |

**Tjenesten var altså ikke nede hele tiden, men den var tydeligt ramt i knap 50 sekunder.** To replicas fjerner ikke nedetiden ved en nodedød. Indtil control plane opdager, at noden er væk, sender Service'en stadig kald til den døde pod.

Tiden går to steder:

1. **Opdagelsen (ca. 47 s).** Kubelet'en på noden holder op med at melde sig, og control plane venter en frist (`node-monitor-grace-period`, 50 s som standard), før noden erklæres `NotReady`. Først da tages pod'en ud af Service'en, og kaldene holder op med at fejle.
2. **Flytningen (10 s + opstart ca. 5 s).** `tolerationSeconds: 10` i Deployment'et. Kubernetes' standard er 300 s, så uden den linje var der gået over fem minutter, før der igen var to replicas.

Start noden igen:

```console
$ docker start k3d-spotpris-agent-0
node/k3d-spotpris-agent-0 condition met        # Ready efter 2 s
$ k get pods -o wide
spotpris-65b8d4dd9b-ghfdr   1/1   Running   k3d-spotpris-agent-1
spotpris-65b8d4dd9b-vvn6c   1/1   Running   k3d-spotpris-server-0
$ k get pod bar-pod
Error from server (NotFound): pods "bar-pod" not found
```

Pods flyttes ikke tilbage af sig selv: Kubernetes placerer kun pods, når de oprettes. `k rollout restart deploy/spotpris` fordelte dem igen på agent-0 og agent-1.

### Hvorfor overlever en Deployment, men en bar Pod gør ikke?

En Pod er en ting, der kører på **én bestemt node**. Den flytter sig aldrig. Når noden er væk, kan Kubernetes kun slette den.

En Deployment er et **ønske**: "der skal altid være 2 af denne slags". Deployment'et ejer et ReplicaSet, og en controller i control plane sammenligner hele tiden ønsket med virkeligheden. Da pod'en på den døde node blev markeret til sletning, talte ReplicaSet'et kun én levende pod og oprettede en ny, som scheduleren lagde på en rask node. Den bare pod havde ingen ejer, der talte, så den forsvandt uden erstatning, da noden kom tilbage og kunne bekræfte sletningen.

`Terminating` i to minutter skyldes netop det: control plane har bedt om sletningen, men kun kubelet'en på noden kan bekræfte, at containeren er stoppet. Den nye pod venter ikke på bekræftelsen.

### Andet, forsøget viste

CoreDNS og metrics-server kører kun i ét eksemplar og lå begge på agent-0. De stod som `Unknown` efter genstarten og kom selv tilbage. Serveren slår ikke noget op i DNS, så den var ikke påvirket, men andet i klyngen, der bruger DNS, ville være det, mens noden var nede. Det har jeg ikke målt. Overvågningen ligger med vilje på server-noden, så den kan se forsøget.

## c) CrashLoopBackOff

To bevidst ødelagte Deployments ved siden af den rigtige: en stavefejl i kommandoen (`serv`) og en hukommelsesgrænse på 32 MiB.

```sh
sed "s/spotpris-serving:dev/spotpris-serving:$TAG/" deploy/k3d/forsoeg/crashloop.yaml | k apply -f -
k get pods -w
```

```console
crash-hukommelse-...-kfbrc   0/1   OOMKilled          0             1s
crash-kommando-...-wr92k     0/1   Error              0             2s
crash-hukommelse-...-kfbrc   0/1   CrashLoopBackOff   1 (10s ago)   12s
crash-kommando-...-wr92k     0/1   CrashLoopBackOff   1 (14s ago)   17s
crash-hukommelse-...-kfbrc   0/1   CrashLoopBackOff   2 (24s ago)   37s
crash-hukommelse-...-kfbrc   0/1   CrashLoopBackOff   3 (45s ago)   83s
crash-kommando-...-wr92k     0/1   CrashLoopBackOff   3 (52s ago)   96s
```

`CrashLoopBackOff` er ikke selve fejlen. Det betyder kun: containeren bliver ved med at dø, og kubelet'en venter længere og længere før næste forsøg. Fejlen skal findes et andet sted, og `get pods` skifter mellem de to tilstande.

**Trin 1: hvordan døde den?** `describe` viser exit-koden.

```console
$ k describe pod crash-kommando-...
    Last State:     Terminated
      Reason:       Error
      Exit Code:    2
    Restart Count:  4
Events:
  Warning  BackOff  5s (x4 over 97s)  kubelet  Back-off restarting failed container serving in pod crash-kommando-...

$ k describe pod crash-hukommelse-...
    Last State:     Terminated
      Reason:       OOMKilled
      Exit Code:    137
    Restart Count:  4
```

**Trin 2: hvad nåede den at sige?**

```console
$ k logs crash-kommando-... --previous
usage: spotpris [-h] {serve,predict,evaluate-day,retrain,replay} ...
spotpris: error: argument command: invalid choice: 'serv' (choose from serve, predict, evaluate-day, retrain, replay)

$ k logs deploy/crash-hukommelse
(ingenting)
```

Den første fejl står i loggen. Den anden gør ikke: processen blev dræbt udefra (exit 137 = 128 + SIGKILL), før den skrev noget, så `describe` er eneste spor.

`logs --previous` viser loggen fra containeren før den nuværende. Lige efter et nedbrud, før der er lavet en ny container, svarede kommandoen her `unable to retrieve container logs`. Så giver `k logs` uden `--previous` den døde containers log.

**Trin 3: ret og bekræft.**

```console
$ k patch deploy crash-kommando --type=json -p '[{"op":"replace","path":"/spec/template/spec/containers/0/args","value":["serve"]}]'
$ k set resources deploy/crash-hukommelse --requests=memory=192Mi --limits=memory=512Mi
$ k get pods
crash-hukommelse-5ff65fc59b-pxwhc   1/1   Running   0   8s
crash-kommando-c8b8b9c9-lwsws       1/1   Running   0   8s
```

Den rigtige server bruger ca. 145 MiB (`k top pods`) og har en grænse på 512 MiB.

De to forsøgs-Deployments står nu skaleret til 0. De kan fjernes med `k delete -f deploy/k3d/forsoeg/crashloop.yaml`.
