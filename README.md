# Watchit

Local movie, series, and anime catalog and player powered by Cinemeta metadata and artwork. No signup or API key is required for catalog access.

## Layout

- [`server/`](server/): Rust backend (`watchit-server`) with SQLite storage in `data/`
- [`web/`](web/): React + Vite web client
- [`desktop/`](desktop/): Windows Tauri desktop app (`watchit-desktop`)
- [`mobile/`](mobile/): Android Tauri mobile app (`watchit-mobile`)

## Quick start

Requires Rust (stable, edition 2024) and Node.js 24+.

Start the server (listens on `0.0.0.0:7171` by default):

```sh
cargo run -p watchit-server
```

Start the web client (proxies `/api` to `http://127.0.0.1:7171`):

```sh
npm --prefix web install
npm --prefix web run dev
```

Key environment variables: `WATCHIT_DATA_DIR` (default `data`), `WATCHIT_LISTEN` (default `0.0.0.0:7171`), `WATCHIT_WEB_DIR`, `WATCHIT_FFMPEG_DIR`, and `WATCHIT_SERVER` (web dev proxy target).

## Checks

```sh
cargo test --locked --workspace --exclude watchit-desktop
npm --prefix web run typecheck
npm --prefix web test
npm --prefix web run build
```

## Links

- [Source records and attribution](attribution/README.md)
- [CI build and verification workflow](.github/workflows/verify.yml) (includes Windows desktop and Android build steps)
