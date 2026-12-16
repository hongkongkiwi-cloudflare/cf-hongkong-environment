set shell := ["bash", "-uc"]
set dotenv-load := false

# Run the full check suite.
default: check

# Format check, clippy, tests and wasm check.
check: fmt-check clippy test wasm-check

# Format the source.
fmt:
    cargo fmt --all

# Check formatting without writing.
fmt-check:
    cargo fmt --all -- --check

# Lint every target, warnings are errors.
clippy:
    cargo clippy --all-targets -- -D warnings

# Run the test suite.
test:
    cargo test --all --locked

# Type-check the Worker build for Cloudflare.
wasm-check:
    cargo check --target wasm32-unknown-unknown --locked

# Bundle the Worker with worker-build.
build:
    worker-build --release

# Run the Worker locally on http://localhost:8787 with .dev.vars secrets.
dev:
    npx wrangler dev -c "${WRANGLER_CONFIG:-wrangler.toml}"

# Trigger the cron handler against the local Worker.
dev-cron:
    curl -fsS "http://localhost:8787/cdn-cgi/local/scheduled"

# Audit dependencies for known vulnerabilities.
audit:
    @if command -v cargo-audit >/dev/null 2>&1; then cargo audit; else echo "cargo-audit is not installed; skipping (cargo install cargo-audit)"; fi

# Build the API documentation.
doc:
    cargo doc --no-deps --locked

# Deploy to Cloudflare, then purge and rebuild the KV cache.
# Set WEATHER_BASE_URL to the deployed Worker URL.
deploy: build
    npx wrangler deploy -c "${WRANGLER_CONFIG:-wrangler.toml}"
    bash scripts/refresh-cache.sh "${WEATHER_BASE_URL:?set WEATHER_BASE_URL to the deployed Worker URL}"

# Purge the live KV cache and warm it for every language.
refresh-cache:
    bash scripts/refresh-cache.sh
