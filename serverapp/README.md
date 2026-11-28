# serverapp: Carpathum Grid API server

The Rust backbone for every Carpathum Grid app: desktop, mobile and the static site. It runs 24/7 on a VPS and does five things:

1. **Ingests** live AIS (aisstream.io), Sentinel-1 radar (Copernicus Data Space / Sentinel Hub), GPSJam interference maps and Kinéis tripwire messages (All Things Talk MQTT).
2. **Detects** AIS anomalies on the live stream: impossible jumps, frozen positions and gaps.
3. **Tells victims from liars**: it compares each anomaly with every ship within 30 km and ±15 min. If many neighbours are affected, it's area jamming. If only this ship is affected, it's suspicious.
4. **Checks with radar**: it looks where the ship *claimed* to be at a Sentinel-1 pass, finds dark targets, and links tripwire alerts with dark targets into cases.
5. **Serves** per-voyage screening reports (verdict, 0–100 risk score, plain-language reasons, evidence and data limits) over a REST + WebSocket API.

Every external source has a **mock**, so the whole system runs end-to-end with no credentials. That's useful for frontend work and as a demo fallback.

## Layout

```
serverapp/
├─ crates/
│  ├─ domain/        shared types (also usable from the Tauri apps' Rust side; `openapi` feature off)
│  ├─ kineis-codec/  the 23-byte tripwire payload (firmware contract, see below)
│  ├─ engine/        pure logic: tracker, victim-vs-liar classifier, radar blob detection, scoring
│  ├─ store/         PostgreSQL + PostGIS (runtime queries, embedded migrations)
│  ├─ ingest/        aisstream, replay, Kinéis MQTT, GPSJam, Sentinel Hub, mock world
│  ├─ api/           axum routes, auth, WebSocket hub, OpenAPI
│  └─ server/        the `carpathum-server` binary: pipeline, workers, CLI
├─ migrations/       SQL schema
├─ deploy/           Caddy / nginx snippets
├─ Dockerfile, docker-compose.yml, .env.example
```

## Run locally

Needs Rust ≥ 1.88 and Docker.

```bash
# throwaway PostGIS
docker run -d --name cg-db -e POSTGRES_USER=carpathum -e POSTGRES_PASSWORD=dev -e POSTGRES_DB=carpathum \
  -p 127.0.0.1:55432:5432 postgis/postgis:17-3.5-alpine

export DATABASE_URL=postgres://carpathum:dev@127.0.0.1:55432/carpathum DEV_MODE=true
cargo run -p server -- bootstrap --email admin@example.com --password 'a-long-password' --demo
cargo run -p server            # serve; all sources mocked; http://127.0.0.1:8080/docs
```

`--demo` creates two organisations, **Demo Insurer** (`analyst@demo.local`) and **Romanian Border Police (demo)** (`officer@demo.local`), both with the same password. It also registers tripwire node 1 on the Sulina branch.

**The sound tripwire is simulated and off by default**, because no real Kinéis units are planted yet. A public-sector admin switches it on with the checkbox in the desktop app's **Settings** tab (or `PUT /v1/tripwires/simulation {"enabled": true}`). The setting is stored in the database and survives restarts. While it's on, node 1 sends a simulated message every `KINEIS_MOCK_INTERVAL_MIN` (20) minutes, the first about 30 s after switching on. It is only available while the Kinéis source is `mock`; real MQTT data is never mixed with simulated alerts.

### What the mock world shows

| Vessel | Behaviour | Expected verdict |
|---|---|---|
| `DANUBE TRADER`, `MARE NIGRUM`, … (8 ships) | jammed **together** every 30 min, teleported to Gelendzhik airport | **jammed** (victims), low risk |
| `OCEAN VOYAGER` (626000123) | spoofs its position 55 km away, alone, 3 h of every 6 h | **suspicious** + radar mismatch, critical |
| `SEA FALCON` (620999777) | stops AIS for 80 min of every 3 h while neighbours keep broadcasting | **dark** |
| unnamed vessel off Sulina | never broadcasts AIS; only radar sees it | dark radar target; linked with tripwire alerts into a **high**-risk case while the tripwire simulation is on |

Mock Sentinel-1 "passes" happen every `MOCK_RADAR_INTERVAL_H` (3 h). They see the *true* positions, so radar contradicts the liar's reported position.

## CLI

```
carpathum-server serve                      # default
carpathum-server migrate
carpathum-server bootstrap --email … --password … [--org NAME] [--demo]
carpathum-server record --out ais.ndjson    # record raw aisstream (no DB needed)
carpathum-server import ais.ndjson          # load a recording as history (timestamps shifted to end now), then classify
carpathum-server decode <46-hex-chars>      # decode a Kinéis payload
```

Recording plus import is how we get a "90-day timeline" without paid historical AIS. Record during the hackathon (`AIS_RECORD_FILE` while serving, or `record`), then `import` the file, or replay it live with `AIS_SOURCE=replay`.

## API

Interactive docs: **`/docs`** (Scalar). The raw spec, **`/openapi.json`**, can generate the TypeScript client for the apps.

Authentication works three ways:
- `POST /v1/auth/login` returns a JWT access token (15 min) and a rotating refresh token (30 days, `POST /v1/auth/refresh`).
- Machine clients use organisation API keys: `Authorization: Bearer cgk_…` or `X-API-Key: cgk_…`.
- Roles, from least to most access: `viewer` < `analyst` < `admin` < `superadmin` (operators: rule tuning, all orgs).

| Area | Endpoints |
|---|---|
| system | `GET /health`, `GET /v1/status` |
| auth | `POST /v1/auth/login`, `/refresh`, `/logout`, `GET /v1/auth/me` |
| admin | `/v1/users`, `/v1/api-keys`, `/v1/orgs` |
| vessels | `GET /v1/vessels?q=`, `/v1/vessels/{mmsi}`, `/track`, `/events`, `/history` |
| map | `GET /v1/map/live` (from memory), `/v1/events`, `/v1/interference`, `/v1/radar/detections`, `/v1/radar/checks/{id}` |
| reports | `POST /v1/reports {mmsi, from?, to?}` returns 202 at once; then `report_ready` over WebSocket. `GET /v1/reports[/{id}]`, `POST /v1/reports/{id}/outcome` |
| public sector | `/v1/tripwires`, `GET/PUT /v1/tripwires/simulation` (switch the simulated tripwire on/off), `/v1/tripwires/alerts`, `POST /v1/tripwires/messages` (inject a hex payload), `/v1/cases`, `PATCH /v1/cases/{id}` (assign a patrol), `POST /v1/cases/{id}/outcome` |
| tuning | `GET/PUT /v1/rules`, `GET /v1/rules/outcomes` |
| real time | `GET /v1/ws?token=…`: events `positions`, `event_classified`, `tripwire_alert`, `case_updated`, `report_ready`, `radar_check_done`. Send `{"op":"subscribe","positions":true,"bbox":[minLon,minLat,maxLon,maxLat]}` to receive live positions |

Tripwires and cases are visible only to **public**-sector organisations (and superadmins). Reports are scoped to the caller's organisation.

### Performance (measured)

Measured on a laptop: release build, 32 concurrent clients, the mock world.

| Endpoint | req/s | p50 | p99 |
|---|---:|---:|---:|
| `/v1/map/live` (served from memory) | 14,700 | 2.2 ms | 4.0 ms |
| `/v1/vessels?q=` | 12,800 | 2.4 ms | 4.2 ms |
| `/v1/vessels/{mmsi}/events` | 8,600 | 3.6 ms | 5.2 ms |
| `/v1/vessels/{mmsi}/history` | 5,800 | 5.4 ms | 9.1 ms |
| single 8 h track (960 points) | | 6 ms | |

- **Ingest:** 79,000 messages (6 h of mock backfill) were processed in under 1 s.
- **Memory:** the container idles at about 10 MB of RAM and the image is 40 MB.
- **On the VPS:** expect several times less throughput on a single shared core, still far above what the apps need.

## The Kinéis payload (firmware contract)

All multi-byte fields are big-endian, 23 bytes = 184 bits. The Arduino sketch must write the bytes in exactly this order.

| Offset | Size | Field |
|---:|---:|---|
| 0 | 1 | event type: 0 engine, 1 manual report, 2 tamper, 3 heartbeat |
| 1 | 4 | Unix timestamp, seconds (u32) |
| 5 | 2 | peak sound level (raw ADC) |
| 7 | 2 | sound duration, seconds |
| 9 | 2 | light level (raw ADC) |
| 11 | 1 | tamper flag |
| 12 | 2 | temperature, centi-°C (i16) |
| 14 | 1 | battery % |
| 15 | 2 | sequence number (deduplication) |
| 17 | 2 | **node id**: register its location with `PUT /v1/tripwires/{node_id}` (the kit has no GNSS) |
| 19 | 4 | reserved (0) |

The MQTT reader accepts raw bytes, hex or base64 text, or JSON containing the payload (`value`, `RAW_DATA`, nested). If MQTT is unavailable, `POST /v1/tripwires/messages {"hex": "…"}` takes the same payload. A platform webhook can call it too.

## Deploy to the VPS (1 vCPU, 2 GB, 25 GB, next to another app)

Compiling Rust needs several GB of RAM, so **never build on the VPS**. GitHub Actions (`.github/workflows/server.yml`) tests, lints and builds the image, then pushes it to `ghcr.io/floriniulianpopescu/carpathum-grid-server`. The VPS only pulls it.

```bash
# on the VPS, once
sudo mkdir -p /opt/carpathum-grid && sudo chown $USER /opt/carpathum-grid
git clone https://github.com/floriniulianpopescu/carpathum-grid /opt/carpathum-grid
cd /opt/carpathum-grid/serverapp
cp .env.example .env && nano .env        # POSTGRES_PASSWORD, JWT_SECRET, API_DOMAIN, keys
mkdir -p data && sudo chown 10001 data   # for AIS recordings
docker compose pull && docker compose up -d
docker compose exec server carpathum-server bootstrap --email you@example.com --password '…'
```

**Public address:** `https://carpathum.raudev.fyi` (an A record pointing to the VPS IP `91.192.10.30`). The fallback name `api-91-192-10-30.sslip.io` is on the same certificate, but some home routers and ISPs rewrite sslip.io answers, so give apps and people the `raudev.fyi` name.

**HTTPS:** the VPS's existing **host nginx** owns ports 80/443, so **don't** start the `proxy` profile. Add one nginx site for the API instead:

```bash
sudo ss -ltn | grep ':8080 '      # must print nothing; otherwise set SERVER_PORT and edit proxy_pass
sudo cp deploy/nginx-snippet.conf /etc/nginx/sites-available/carpathum-api
sudo ln -s /etc/nginx/sites-available/carpathum-api /etc/nginx/sites-enabled/
sudo nginx -t && sudo systemctl reload nginx
sudo certbot --nginx -d carpathum.raudev.fyi -d api-91-192-10-30.sslip.io --redirect   # apt install certbot python3-certbot-nginx
curl https://carpathum.raudev.fyi/health
```

Change `SERVER_PORT` in `.env` if the other app already uses 8080.

**Image visibility:** the repo is public, so the VPS needs no registry login. After the first CI run, check that the `carpathum-grid-server` package is public: GitHub → your profile → Packages → package settings → Change visibility.

**Auto-deploy.** Set the repository variable `DEPLOY_ENABLED=true` and the secrets `VPS_HOST`, `VPS_USER` and `VPS_SSH_KEY`. Every push to `main` that touches `serverapp/` then redeploys.

**Memory budget.** Postgres is limited to 700 MB (`shared_buffers` 192 MB) and the server to 300 MB, which leaves about 1 GB for your other app and the OS.

**Disk budget.** Real Black Sea AIS volume is still unknown, so watch `db_size_mb` in `GET /v1/status`. The defaults keep the database well under 25 GB:
- one stored position per ship per minute (the engine still sees every message)
- 14 days at full resolution, then 15-minute points for 180 days
- anomaly events kept forever
- `DB_MAX_SIZE_MB=12000`: above this, the oldest raw days are downsampled early

## Honest limits

- **Free data is non-commercial.** aisstream and the CDSE free tier are not licensed for commercial use, so selling reports needs a licensed AIS provider (see BUSINESSMODEL.md).
- **Radar.** Ships are detected by thresholding sigma0 VV. Small craft can be missed and coastal clutter can create false targets. Every report lists its data limits.
- **Sentinel Hub requests are an untested assumption.** They follow the documented Catalog/Process API but haven't been run against real credentials yet. Try one report as soon as `CDSE_CLIENT_ID`/`SECRET` are in `.env`.
- **The ATT MQTT topic and payload format are assumptions.** The parser is deliberately lenient. Check the server logs (`kinéis message …`) the first time the kit transmits.
