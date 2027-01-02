# AnimeView — experimental GPUI migration

Target: replace the complete React/Tauri desktop UI with one GPUI native window while keeping the player engine, data and API boundaries independent. The existing client remains a fallback until parity is verified.

## Architecture

- `apps/gpui`: separate Cargo workspace, GPUI/D3D11 window and controls. Catalog, library, account and settings use the extracted core instead of Tauri IPC. Direct streams are handed to the Rust player.
- `crates/desktop-core`: standalone data modules ported from `disign-reborn` (catalog and cache, accounts, library and providers); no old mpv/torrent code.
- `crates/video-player-engine`: FFmpeg input, decoding, queues, audio clock and controls; D3D11VA opt-in/auto with a software fallback, GPUI mailbox for display. Hardware-decoded textures are currently transferred to CPU BGRA and uploaded to GPUI. **This is not zero-copy.** The previous Tauri/GDI path stays available.
- `apps/server`: unchanged API and services.

## Acceptance criteria

Measure a release build, use a reproducible 1080p30 synthetic H.264/AAC clip and isolated data directories, and compare the same machine, driver, playback source, window size and scaling on the old and new clients. Record actual decoder and display path; GPU utilization alone does not prove hardware decoding. Verify frame content and colors, full-screen and resize, pause/seek/resume, sound and sync, 10 open/stop cycles, and EOF. Do not equate unit tests with visual acceptance.

- 60 seconds of stationary pause: do not redraw frames or poll status on each tick; resize, user action and seek still wake the player.
- After stop: memory should return near that profile’s baseline without accumulating between cycles. Distinguish private bytes, working set and GPU allocations.
- Sustained 1080p playback: no visible artifacts, dropped frames or regressions in audio; report CPU, RAM, GPU utilization and decoder identity. Prefer same quality at lower resource consumption.
- Catalog, profile, history, favorites, settings, search and episode selection must work before migration is considered complete. Verify data migration, offline behavior, keyboard focus, Russian/English, and scaled display; do not silently substitute placeholders.

## Run (Windows developer setup)

From repository root, initialize the pinned FFmpeg SDK in each shell with `./tools/player/prepare-engine.ps1`. The GPUI app has its own lockfile; run `cargo check --manifest-path apps/gpui/Cargo.toml` to validate it. Use `node tools/player/qa-fixture.mjs` in a separate terminal for local synthetic QA; then run the GPUI app with an explicit fixture URL via `cargo run --release --manifest-path apps/gpui/Cargo.toml -- http://127.0.0.1:17862/qa-1080p.mp4`. The `sample-engine.ps1` tool records CPU/memory and optionally NVIDIA GPU stats. Test software decode and strict D3D11VA separately. Never log signed playback URLs or credentials.

Remaining engineering work includes a true GPU-resident frame path (platform-specific texture import/render shaders rather than CPU readback), selective frame resource reuse, sound-device latency compensation, and complete UI parity before replacing Tauri. No performance promise is made without measured results.
