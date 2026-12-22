# `make demo` bygger det hele op; `make down` river klyngen ned. Alt kan køres igen.
CLUSTER   := spotpris
# Altid eksplicit context, så en anden klynge aldrig rammes ved en fejl.
KUBECTL   := kubectl --context k3d-$(CLUSTER)
NS        := spotpris
# Hovedcheckoutets data/cluster, også når make køres fra et git-worktree.
# Kan overstyres: make demo DATA_CLUSTER=/en/anden/sti
DATA_CLUSTER ?= $(shell dirname "$$(git rev-parse --path-format=absolute --git-common-dir)")/data/cluster
API_URL   := http://127.0.0.1:18000

.PHONY: demo cluster images deploy secrets bootstrap run-job show test down grafana-password \
	sikkerhed-test scan backtest
# concurrencyPolicy gælder kun inden for ét CronJob. Jobs startet i hånden pauser derfor
# CronJobs og venter på dem, der kører, så to aldrig skriver i /data samtidig.
PAUSED := sh deploy/k3d/paused.sh k3d-$(CLUSTER) $(NS)

demo: cluster images deploy bootstrap show

cluster:
	@mkdir -p "$(DATA_CLUSTER)"
	@# Docker Desktop oversætter ejerskab; på Linux skal containerens UID 10001 selv kunne skrive.
	@if [ "$$(uname)" = Linux ]; then chmod 0777 "$(DATA_CLUSTER)"; fi
	@if k3d cluster get $(CLUSTER) >/dev/null 2>&1; then \
		k3d cluster start $(CLUSTER); \
	else \
		SPOTPRIS_DATA_DIR="$(DATA_CLUSTER)" k3d cluster create --config deploy/k3d/cluster.yaml \
			--kubeconfig-update-default --kubeconfig-switch-context=false; \
	fi
	$(KUBECTL) wait --for=condition=Ready nodes --all --timeout=120s

# Image-tagget er image-ID'et, så en kodeændring giver et nyt tag og dermed en udrulning.
images:
	docker build --provenance=false -f rust/ingest/Dockerfile -t spotpris-ingest:dev .
	docker build --provenance=false -f serving/python/Dockerfile -t spotpris-serving:dev .
	@set -e; for name in spotpris-ingest spotpris-serving; do \
		tag=$$(docker image inspect $$name:dev --format '{{.Id}}' | cut -d: -f2 | cut -c1-12); \
		docker tag $$name:dev $$name:$$tag; \
		k3d image import -c $(CLUSTER) $$name:$$tag; \
	done

# Sætter de byggede tags ind i manifesterne uden at ændre filer i git.
TAGGED = sed $$(for name in spotpris-ingest spotpris-serving; do \
	echo "-e s/$$name:dev$$/$$name:$$(docker image inspect $$name:dev --format {{.Id}} | cut -d: -f2 | cut -c1-12)/"; done)

secrets:
	$(KUBECTL) apply -f deploy/base/namespace.yaml
	@# Laves kun, hvis den mangler. Kodeordet går via stdin, ikke kommandolinjen.
	@$(KUBECTL) -n $(NS) get secret grafana-admin >/dev/null 2>&1 || \
		printf 'admin-password=%s\n' "$$(openssl rand -hex 16)" | \
		$(KUBECTL) -n $(NS) create secret generic grafana-admin --from-env-file=/dev/stdin

deploy: secrets
	$(KUBECTL) kustomize deploy/k3d | $(TAGGED) | $(KUBECTL) apply -f -
	$(KUBECTL) -n $(NS) rollout status deployment/prometheus --timeout=300s
	$(KUBECTL) -n $(NS) rollout status deployment/kube-state-metrics --timeout=300s
	$(KUBECTL) -n $(NS) rollout status deployment/grafana --timeout=600s

# Serverne bliver først klar, når bootstrap har lavet priser og model.
bootstrap:
	@echo "Henter historik og træner. Følg med: $(KUBECTL) -n $(NS) get jobs, derefter logs -f job/<navn> --all-containers"
	@$(PAUSED) sh -c '\
		job=$$($(TAGGED) deploy/base/bootstrap-job.yaml | $(KUBECTL) create -f - -o name) && \
		echo "$$job" && \
		{ $(KUBECTL) -n $(NS) wait --for=condition=Complete $$job --timeout=3600s || \
		{ $(KUBECTL) -n $(NS) logs $$job --all-containers --tail=50; exit 1; }; }'
	$(KUBECTL) -n $(NS) rollout status deployment/spotpris --timeout=300s

# Kør et af jobbene nu: make run-job JOB=ingest|predict|evaluate-day|retrain
run-job:
	@test -n "$(JOB)" || { echo "brug: make run-job JOB=ingest"; exit 2; }
	@$(PAUSED) sh -c '\
		name=$(JOB)-manual-$$(date +%s); \
		$(KUBECTL) -n $(NS) create job --from=cronjob/$(JOB) $$name && \
		$(KUBECTL) -n $(NS) wait --for=condition=Complete job/$$name --timeout=1800s; status=$$?; \
		$(KUBECTL) -n $(NS) logs job/$$name; exit $$status'

show:
	@curl -fsS --retry 10 --retry-connrefused --retry-delay 2 $(API_URL)/predict | python3 -I deploy/k3d/show.py
	@printf '\nAPI:        %s/predict\nGrafana:    http://127.0.0.1:13000  (bruger admin, kodeord: make grafana-password)\nPrometheus: http://127.0.0.1:19090/alerts\n' $(API_URL)

grafana-password:
	@$(KUBECTL) -n $(NS) get secret grafana-admin -o jsonpath='{.data.admin-password}' | base64 -d; echo

test:
	uv sync --locked --all-packages
	uv run ruff check .
	uv run ruff format --check .
	uv run pytest -q
	cargo test --workspace --locked

# Viser, at tilladt trafik virker, og at forbudt trafik blokeres.
sikkerhed-test:
	scripts/sikkerhed-test.sh k3d-$(CLUSTER)

# Sårbarheder med en rettelse i de byggede images. Se docs/sikkerhed.md om resten.
scan:
	@# Rust-serveren udrulles ikke i klyngen, så `make images` bygger den ikke.
	docker build --provenance=false -f rust/server/Dockerfile -t spotpris-server:dev .
	@for image in spotpris-ingest:dev spotpris-serving:dev spotpris-server:dev; do \
		trivy image --quiet --scanners vuln,secret --severity HIGH,CRITICAL --ignore-unfixed $$image; \
	done

# Walk-forward-backtest af historikken, se docs/backtest.md. Tager over en halv time.
# DATA_DIR læses kun; der trænes i target/backtest-scratch.
DATA_DIR ?= data
backtest:
	uv sync --locked --all-packages
	cargo run --release --locked -p spotpris-backtest -- --data-dir "$(DATA_DIR)" \
		--scratch target/backtest-scratch --python "$(CURDIR)/.venv/bin/python" --leak

# Data i $(DATA_CLUSTER) bliver liggende, så næste `make demo` er hurtig.
down:
	@if k3d cluster get $(CLUSTER) >/dev/null 2>&1; then k3d cluster delete $(CLUSTER); else echo "ingen klynge"; fi
