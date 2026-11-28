# desktopapp: Carpathum Grid desktop

The desktop app for duty officers and compliance analysts. It's a Tauri 2 app: React + Tailwind CSS v4 + shadcn/ui in the webview, Rust for the native parts, and Bun for tooling. All data comes from the Carpathum Grid API ([serverapp](../serverapp)); the default server is `https://carpathum.raudev.fyi`.

## What it does

| Screen | Features |
|---|---|
| **Sign in** | Email and password against the API. The rotating refresh token is stored by Rust in a file only your OS user can read, so you stay signed in between launches. The password is never stored. The server address can be changed under "Server". |
| **Map** | Live vessels coloured by verdict (normal / jammed / dark / suspicious), updated over WebSocket. Layer toggles for anomalies (24 h), GPSJam interference and dark Sentinel-1 targets (7 days). A live anomaly feed. Light and dark basemaps follow the app theme. |
| **Vessel panel** | Click a ship, or use the search box (name, MMSI or IMO): identity, live position, lifetime history (jammed / suspicious / dark / violations), its 90-day anomaly timeline with plain-language reasons, its 24 h track on the map, and **Screen voyage**, which orders a report. |
| **Reports** | Your organisation's reports: verdict, 0–100 risk, the reasons, Sentinel-1 checks (*confirmed* or *not at reported position*), the anomaly timeline and data limits. Record the decision (clear / violation), which feeds rule tuning. |
| **Cases** | Public-sector organisations only (Border Police). Tripwire + dark-radar cases with risk; assign to a user, record the inspection result. Also tripwire units with battery level, and recent Kinéis messages. |
| **Settings** | Public-sector admins only. **Use mock tripwire data**: we don't use real Kinéis tripwires, so tripwire alerts and cases come only from a simulated unit, off by default. The choice applies server-wide and survives restarts. |
| **Status** | Which data sources are live or mocked, ingestion counters, database size, WebSocket state and who you're signed in as. |

Notifications: a finished report and a tripwire alert raise an in-app toast and a native OS notification.

## Develop

Needs [Bun](https://bun.sh), Rust ≥ 1.88 and the [Tauri system prerequisites](https://tauri.app/start/prerequisites/). On Ubuntu/Debian:

```bash
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
```

Then:

```bash
bun install
bun run tauri dev        # native window with hot reload
bun run dev              # UI only, in a browser at http://localhost:1420 (session kept in localStorage)
bun run typecheck
```

For a fully local stack, run the server in mock mode (see [serverapp/README.md](../serverapp/README.md)) and sign in with server `http://127.0.0.1:8080` and `analyst@demo.local` (insurer) or `officer@demo.local` (Border Police).

### API types

`src/lib/api-types.ts` is generated from the server's OpenAPI spec. Regenerate it after any API change:

```bash
bun run gen:api          # from https://carpathum.raudev.fyi/openapi.json
bun run gen:api:local    # from the server code in ../serverapp (needs Rust, no database)
```

## Build installers

```bash
bun run tauri build                    # all formats for this OS
bun run tauri build --bundles deb      # just a .deb (Linux)
```

Output goes to `src-tauri/target/release/bundle/`.

CI (`.github/workflows/desktop.yml`) type-checks and lints every push. To build the **Windows** (`.msi`, `.exe`) and **Linux** (`.deb`, `.AppImage`) installers, either:
- push a tag `desktop-v0.1.0`, or
- run the workflow by hand (Actions → desktop → Run workflow).

The installers land in a draft GitHub release. The builds are unsigned, so Windows SmartScreen will warn ("More info → Run anyway").

## Layout

```
src/
├─ lib/api.ts            typed API client (auto-refresh of rotating tokens)
├─ lib/api-types.ts      generated from the server's OpenAPI spec
├─ lib/live-socket.ts    WebSocket with reconnect + fresh token per connect
├─ lib/session.ts        session persistence (Rust command in Tauri, localStorage in a browser)
├─ hooks/use-app.tsx     auth, navigation and real-time event handling
├─ components/           map, vessel panel, reports, cases, status, shell
└─ components/ui/        shadcn/ui components
src-tauri/
├─ src/lib.rs            session file (0600) commands, notification plugin
└─ tauri.conf.json       window, bundle targets (deb, AppImage, msi, nsis)
```

## Notes

- The webview calls the API directly, so the server must allow the Tauri origins in `CORS_ORIGINS`: `tauri://localhost` (Linux/macOS) and `http://tauri.localhost` (Windows). Both are in the server's defaults and `.env.example`.
- MapLibre 6 renders in a module Web Worker. `vite.config.ts` bundles it as ESM and `map-view.tsx` points MapLibre at it; don't remove either.
- The basemap is CARTO (OpenStreetMap data), free with attribution, and needs internet access.
