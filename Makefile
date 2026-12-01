BUILD_DIR := bin
SERVER_PACKAGE := ./cmd/server
SERVER_BINARY := nwsl-season-server
SYNC_PACKAGE := ./cmd/sync
SYNC_BINARY := nwsl-season-sync
BACKTEST_PACKAGE := ./cmd/backtest
BACKTEST_BINARY := nwsl-season-backtest
TARGET_OS ?= linux
TARGET_ARCH ?= arm64
HK ?= mise exec -- hk
HK_CHECK_FLAGS ?=
GOVULNCHECK ?= mise exec -- govulncheck
WEAVER ?= mise exec -- weaver
TELEMETRY_REGISTRY := ./telemetry/registry
TELEMETRY_POLICIES := ./telemetry/policies
TELEMETRY_TEMPLATES := ./telemetry/templates
TELEMETRY_DOCS := ./docs/telemetry/catalog
TELEMETRY_GO := ./internal/telemetry/nwslconv
TELEMETRY_DIFF_OUTPUT ?= ./work/telemetry-schema-diff

.PHONY: verify check test race vuln telemetry-check-code telemetry-check telemetry-generate telemetry-check-generated telemetry-diff telemetry-mcp telemetry-emit-local telemetry-live-check backtest backfill-evaluation-data model-evaluation build build-server build-linux build-linux-server build-sync build-linux-sync build-backtest build-linux-backtest clean

# Every hk check, the tests and E2E in one command (run `make e2e-install` once first).
# The hk hooks in hk.pkl cover all but E2E on commit and push.
verify: check test test-e2e

# Formatting, linting (golangci-lint includes vet) and the other hk.pkl steps
# across the repository, reporting every failing step rather than the first;
# `hk fix --all` applies their fixes.
check:
	$(HK) check --all --no-fail-fast $(HK_CHECK_FLAGS)

test:
	go test ./...

# Local and agent use only; not run in CI. Writes work/coverage.out (git-ignored) and prints per-function coverage.
.PHONY: test-coverage
test-coverage:
	mkdir -p work
	go test -coverpkg=./... -coverprofile=work/coverage.out ./...
	go tool cover -func=work/coverage.out

# Explore checks: see docs/explore-guide.md.
.PHONY: test-explore
test-explore:
	go test ./internal/fixtures
	go test ./internal/history
	go test ./internal/app -run '^TestExplore'

# Clinching checks: see docs/clinching-logic-guide.md.
.PHONY: test-clinching
test-clinching:
	go test ./internal/scenarios ./internal/clinching ./internal/qualification ./internal/scenariorefresh
	go test ./internal/app -run 'Test(Clinching|ConditionText|NoHelp|Requirement|PointRequirement|ScenarioTeamCode|ScoreCondition)'

# Browser journeys (build tag e2e) in sandboxed stable Chrome; a plain `go test ./...` never needs a browser.
# Install stable Chrome and run `make e2e-install` once first; tests never download anything.
# NWSL_E2E_CHROMIUM=/path/to/chromium uses a preinstalled browser instead.
.PHONY: test-e2e
test-e2e:
	go test -tags e2e -count=1 ./e2e/...

# Installs the matching Playwright driver using maintained Node.js, without bundled browsers.
# The Go CLI assembles the driver before --version; no browser install command runs.
# Chrome is installed and updated separately. Honors PLAYWRIGHT_DRIVER_PATH.
.PHONY: e2e-install
e2e-install:
	@test -n "$${PLAYWRIGHT_NODEJS_PATH:-$$(command -v node)}" || { echo "Node.js is required; run mise install" >&2; exit 1; }
	PLAYWRIGHT_NODEJS_PATH="$${PLAYWRIGHT_NODEJS_PATH:-$$(command -v node)}" go run github.com/mxschmitt/playwright-go/cmd/playwright --version

# Benchmark budget guards. Budgets count work, not time, so they are stable on CI.
.PHONY: test-guards
test-guards:
	go test -run '^$$' -bench . -benchtime=1x ./internal/clinching ./internal/scenarios ./internal/simulation

# CI splits RACE_PACKAGES across runners; locally it defaults to every package.
RACE_PACKAGES ?= ./...

race:
	go test -race $(RACE_PACKAGES)

vuln:
	$(GOVULNCHECK) ./...

telemetry-check-code:
	sh ./telemetry/check-code-coverage.sh

# The pinned semconv 1.43.0 manifest lacks file_format. Keep its warning
# non-fatal until that dependency can move; registry and Rego checks still run.
telemetry-check: telemetry-check-code
	$(WEAVER) registry check -r $(TELEMETRY_REGISTRY) --policy $(TELEMETRY_POLICIES)

telemetry-generate: telemetry-check
	$(WEAVER) registry generate -r $(TELEMETRY_REGISTRY) --templates $(TELEMETRY_TEMPLATES) markdown $(TELEMETRY_DOCS)
	$(WEAVER) registry generate -r $(TELEMETRY_REGISTRY) --templates $(TELEMETRY_TEMPLATES) go $(TELEMETRY_GO)
	gofmt -w $(TELEMETRY_GO)/*.go

telemetry-check-generated: telemetry-check
	@set -eu; \
	telemetry_generated_dir="$$(mktemp -d)"; \
	trap 'rm -r "$$telemetry_generated_dir"' EXIT; \
	mkdir -p "$$telemetry_generated_dir/docs" "$$telemetry_generated_dir/go"; \
	$(WEAVER) registry generate -r $(TELEMETRY_REGISTRY) --templates $(TELEMETRY_TEMPLATES) markdown "$$telemetry_generated_dir/docs"; \
	$(WEAVER) registry generate -r $(TELEMETRY_REGISTRY) --templates $(TELEMETRY_TEMPLATES) go "$$telemetry_generated_dir/go"; \
	gofmt -w "$$telemetry_generated_dir/go"/*.go; \
	diff -ru "$(TELEMETRY_DOCS)" "$$telemetry_generated_dir/docs"; \
	diff -ru "$(TELEMETRY_GO)" "$$telemetry_generated_dir/go"

telemetry-diff: telemetry-check
	@test -n "$(TELEMETRY_BASELINE_REGISTRY)" || { \
		echo "TELEMETRY_BASELINE_REGISTRY must point to the baseline registry" >&2; \
		exit 2; \
	}
	$(WEAVER) registry diff -r $(TELEMETRY_REGISTRY) --baseline-registry $(TELEMETRY_BASELINE_REGISTRY) --format markdown --output $(TELEMETRY_DIFF_OUTPUT)

telemetry-mcp:
	@exec $(WEAVER) registry mcp -r $(TELEMETRY_REGISTRY)

# Weaver's standard OTLP endpoint variables override --endpoint. Unset all of
# them so this target cannot accidentally send synthetic examples to Honeycomb.
telemetry-emit-local: telemetry-check
	env -u OTEL_EXPORTER_OTLP_ENDPOINT \
		-u OTEL_EXPORTER_OTLP_TRACES_ENDPOINT \
		-u OTEL_EXPORTER_OTLP_METRICS_ENDPOINT \
		-u OTEL_EXPORTER_OTLP_LOGS_ENDPOINT \
		-u OTEL_EXPORTER_OTLP_HEADERS \
		-u OTEL_EXPORTER_OTLP_TRACES_HEADERS \
		-u OTEL_EXPORTER_OTLP_METRICS_HEADERS \
		-u OTEL_EXPORTER_OTLP_LOGS_HEADERS \
		$(WEAVER) registry emit -r $(TELEMETRY_REGISTRY) --endpoint http://127.0.0.1:4317

telemetry-live-check:
	sh ./telemetry/live-check.sh

backtest:
	go run $(BACKTEST_PACKAGE)

# This is intentionally explicit: it contacts ASA in one sequential process and
# replaces only the supported historical regular-season snapshots.
backfill-evaluation-data:
	go run $(SYNC_PACKAGE) -backfill-historical

model-evaluation:
	$(MAKE) backfill-evaluation-data
	$(MAKE) backtest

build: build-server build-sync build-backtest

build-linux: build-linux-server build-linux-sync build-linux-backtest

build-server:
	mkdir -p $(BUILD_DIR)
	go build -o $(BUILD_DIR)/$(SERVER_BINARY) $(SERVER_PACKAGE)

build-linux-server:
	mkdir -p $(BUILD_DIR)
	CGO_ENABLED=0 GOOS=$(TARGET_OS) GOARCH=$(TARGET_ARCH) go build -trimpath -ldflags="-s -w" -o $(BUILD_DIR)/$(SERVER_BINARY)-$(TARGET_OS)-$(TARGET_ARCH) $(SERVER_PACKAGE)

build-sync:
	mkdir -p $(BUILD_DIR)
	go build -o $(BUILD_DIR)/$(SYNC_BINARY) $(SYNC_PACKAGE)

build-linux-sync:
	mkdir -p $(BUILD_DIR)
	CGO_ENABLED=0 GOOS=$(TARGET_OS) GOARCH=$(TARGET_ARCH) go build -trimpath -ldflags="-s -w" -o $(BUILD_DIR)/$(SYNC_BINARY)-$(TARGET_OS)-$(TARGET_ARCH) $(SYNC_PACKAGE)

build-backtest:
	mkdir -p $(BUILD_DIR)
	go build -o $(BUILD_DIR)/$(BACKTEST_BINARY) $(BACKTEST_PACKAGE)

build-linux-backtest:
	mkdir -p $(BUILD_DIR)
	CGO_ENABLED=0 GOOS=$(TARGET_OS) GOARCH=$(TARGET_ARCH) go build -trimpath -ldflags="-s -w" -o $(BUILD_DIR)/$(BACKTEST_BINARY)-$(TARGET_OS)-$(TARGET_ARCH) $(BACKTEST_PACKAGE)

clean:
	rm -rf $(BUILD_DIR)
