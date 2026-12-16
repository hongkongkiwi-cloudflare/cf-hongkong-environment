# hk-weather-api

Hong Kong weather from HKO open data, served as a Cloudflare Worker in Rust.

It exposes the weather in the [Bonjourr weather API format](https://github.com/victrme/bonjourr-apis/blob/main/docs/WEATHER.md)
and as an MCP server. Data comes from HKO's keyless JSON feeds (`rhrread`, `fnd`,
`flw`, `warnsum`, `swt`). The Worker caches a snapshot per language in Workers KV.
A cron trigger refreshes it every 5 minutes, and a request after a failed refresh
serves the stale snapshot.

## Endpoints

| Method | Path       | Auth       | Description                                            |
| ------ | ---------- | ---------- | ------------------------------------------------------ |
| GET    | `/weather` | none       | Weather in Bonjourr "simple" format                    |
| POST   | `/mcp`     | Bearer key | MCP JSON-RPC (`initialize`, `tools/list`, `tools/call`) |
| GET    | `/health`  | none       | Liveness check                                         |

`/` is an alias for `/weather`.

### Bonjourr weather

Query parameters:

| Parameter | Values                                    | Default  | Description                        |
| --------- | ----------------------------------------- | -------- | ---------------------------------- |
| `lang`    | `en`, `zh-hk` (also `tc`), `zh-cn` (`sc`) | `en`     | Response language                  |
| `unit`    | `C`, `F`                                  | `C`      | Temperature unit                   |
| `data`    | `simple`                                  | `simple` | Only `simple` is produced for now  |

Example for a Bonjourr custom weather source:

```text
https://<your-worker-url>/weather?lang=en&unit=C
```

```json
{
  "meta": { "url": "https://www.hko.gov.hk/en/index.html", "lang": "en", "provider": "hko" },
  "geo": { "lat": 22.302, "lon": 114.174, "city": "Hong Kong", "country": "HK" },
  "now": { "icon": "brokenclouds", "temp": 20, "feels": 20, "description": "Cloudy" },
  "sun": { "rise": [6, 56], "set": [17, 44] },
  "daily": [
    { "time": "2026-12-17T04:00:00.000Z", "high": 20, "low": 17 }
  ]
}
```

Mapping notes (full review in [`docs/bonjourr-mapping.md`](docs/bonjourr-mapping.md)):

- `meta.url` points at the HKO home page in the response language, so clicking the
  weather link in Bonjourr opens HKO rather than the JSON. If you use Bonjourr's
  custom "more info" link, set it to the HKO page too.
- `now.icon` is one of the Bonjourr simple icons (`clearsky`, `fewclouds`,
  `brokenclouds`, `overcastclouds`, `lightrain`, `rain`, `thunderstorm`, `mist`),
  mapped from the HKO icon code. `sunnyrain` is avoided because Bonjourr has no
  night sprite for it.
- `now.description` is the HKO icon caption in the requested language. Active
  HKO warnings are appended: `Cloudy. Red Rainstorm Warning Signal in force` or
  `多雲，紅色暴雨警告信號生效`.
- `sun.rise` and `sun.set` are local Hong Kong times, computed from the HKO
  coordinates.
- `now.feels` uses the Australian BOM apparent temperature when it is 27 C or
  hotter and humidity is known. Otherwise it equals `now.temp`, because HKO
  `rhrread` has no wind speed.
- `daily` has 5 days, at noon Hong Kong time (`04:00Z`).

### MCP

The MCP endpoint needs an API key, stored as the Worker secret `MCP_API_KEY`:

```bash
npx wrangler secret put MCP_API_KEY
```

Send `Authorization: Bearer <key>` on every request. A missing or wrong key
returns `401`. An unset secret denies every request.

The server is stateless and answers JSON on `POST /mcp`. Tools:

| Tool                 | Arguments      | Returns                                                                           |
| -------------------- | -------------- | --------------------------------------------------------------------------------- |
| `get_weather`        | `lang`, `unit` | Bonjourr simple JSON                                                              |
| `get_weather_details`| `lang`         | Current readings, 9-day forecast, local forecast, warnings, special weather tips  |

Example:

```bash
curl -X POST http://localhost:8787/mcp \
  -H "Authorization: Bearer $MCP_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

MCP client config:

```json
{
  "mcpServers": {
    "hk-weather": {
      "type": "http",
      "url": "https://<your-worker-url>/mcp",
      "headers": { "Authorization": "Bearer <key>" }
    }
  }
}
```

## Cache and freshness

- Each language (`en`, `tc`, `sc`) has its own KV key, `weather:snapshot:v1:<lang>`.
- A snapshot is fresh for 300 seconds (`FRESH_SECS`). A request inside that window
  is served from KV. A request after it fetches live HKO data and updates KV.
- The cron in `wrangler.toml` (`*/5 * * * *`) rewrites all three snapshots.
  Keep the cron interval equal to `FRESH_SECS`.
- If HKO fails, the last good snapshot is served and `503` is returned only when
  there is no snapshot at all.
- `/weather` responses send `Cache-Control: public, max-age=60`, so clients and
  edge caches pick up new data within a minute.
- Every deploy purges the KV keys and rebuilds them (see Deploy).

HKO updates its readings at most every few minutes. A 5-minute refresh loop and
60-second response cache keep our data within a few minutes of HKO without
calling HKO on every request. Bonjourr's own client only refetches once an hour,
which this service cannot change.

## Development

`just` runs the same checks as CI:

```bash
just check          # fmt check, clippy, tests, wasm check
just test           # cargo test
just wasm-check     # cargo check --target wasm32-unknown-unknown
just build          # worker-build --release
just dev            # local Worker on http://localhost:8787
just deploy         # build, deploy, then purge and warm the cache
just refresh-cache  # purge and warm the cache only
```

Without `just`:

```bash
cargo test
cargo check --target wasm32-unknown-unknown
worker-build --release
npx wrangler dev
```

Local secret: create `.dev.vars` with `MCP_API_KEY=dev-key`.

## Deploy

Each person or team deploys to their own Cloudflare account. Nothing
installation-specific is stored in this repo.

1. Create the KV namespace and paste its id into `wrangler.toml`:

   ```bash
   npx wrangler kv namespace create WEATHER_CACHE
   ```

2. Set the MCP key:

   ```bash
   npx wrangler secret put MCP_API_KEY
   ```

3. Set the deployed URL and deploy. `just deploy` refreshes the cache afterwards:

   ```bash
   WEATHER_BASE_URL="https://<your-worker-url>" just deploy
   ```

   Or with plain Wrangler:

   ```bash
   npx wrangler deploy
   bash scripts/refresh-cache.sh "https://<your-worker-url>"
   ```

`scripts/refresh-cache.sh` deletes every `weather:snapshot:*` key from KV and
then calls `/weather` for all three languages to rebuild them. `WRANGLER_CONFIG`
selects another Wrangler config file if you keep a private one.

### Optional custom domain

Add a custom domain route in your own Wrangler config:

```toml
routes = [
  { pattern = "weather.example.com", custom_domain = true, zone_name = "example.com" }
]
```

The domain's zone must be in the same Cloudflare account as the Worker.

### GitHub Actions deploy

`.github/workflows/deploy.yml` deploys on push to `main` when the repository
variable `DEPLOY_ENABLED` is `true`, then refreshes the cache. Add these
repository secrets and variables (Settings → Secrets and variables → Actions):

| Name | Kind | Value |
| --- | --- | --- |
| `CLOUDFLARE_API_TOKEN` | secret | API token with Workers and KV edit permission |
| `CLOUDFLARE_ACCOUNT_ID` | secret | Your Cloudflare account id |
| `WEATHER_CACHE_KV_ID` | variable | KV namespace id from step 1 |
| `WEATHER_BASE_URL` | variable | Deployed Worker URL, used to warm the cache |
| `DEPLOY_ENABLED` | variable | `true` to turn on deploys |

CI (`.github/workflows/ci.yml`) runs format, clippy, tests, wasm check and
`worker-build`. `audit.yml` runs `cargo audit` weekly and on PRs.
`require-signed-commits.yml` rejects unsigned commits on `main`.
Dependabot updates Cargo and GitHub Actions weekly.

## Layout

| Path                      | Purpose                                                               |
| ------------------------- | --------------------------------------------------------------------- |
| `src/model.rs`            | Canonical snapshot types and HKO icon captions                        |
| `src/hko.rs`              | HKO feed URLs, JSON parsing, snapshot builder                         |
| `src/bonjourr.rs`         | Snapshot → Bonjourr simple format                                     |
| `src/sun.rs`              | Sunrise and sunset calculation                                        |
| `src/mcp.rs`              | JSON-RPC dispatch and MCP tools                                       |
| `src/auth.rs`             | Bearer API key check                                                  |
| `src/worker_app.rs`       | Worker routes, KV cache, cron handler (wasm32 only)                   |
| `tests/`                  | Tests with captured HKO feed fixtures                                 |
| `docs/bonjourr-mapping.md`| Full HKO to Bonjourr mapping review                                   |
| `scripts/refresh-cache.sh`| Purge KV snapshots and warm them after deploy                         |
| `justfile`                | Local task shortcuts                                                  |
| `.github/workflows/`      | CI, deploy, security audit, signed-commit check                       |

New formats go in a new module next to `bonjourr.rs`. New data sources (AQHI,
beach water quality) go in a new module next to `hko.rs` with their own model.
