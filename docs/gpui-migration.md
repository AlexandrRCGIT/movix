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

## Decoder baseline — Windows / RTX 4060, 2027-01-02

Synthetic 1920×1080 30 fps H.264/AAC, first 600 frames (20 seconds of media), separate release processes, ABBA software / hardware / hardware / software. Hardware strictly required D3D11 frames; both returned identical PTS range 0–19.966667 s, 600 frames per run. This diagnostic includes demux, decode, GPU readback and BGRA conversion, not sound playback, UI/presentation or VRAM. It is not a full app benchmark.

| Mean of two runs | CPU decode | D3D11VA + readback |
|---|---:|---:|
| Process CPU seconds | 2.797 | 3.508 |
| Wall time seconds | 2.811 | 3.435 |
| Peak sampled working set MiB | 52.60 | 93.01 |
| Peak sampled private commit MiB | 68.24 | 140.41 |
| Private commit after drop MiB | 32.43 | 81.83 |

Resource retention after drop is not proof of a leak. This measured path uses more CPU and RAM, so software is the default for now. `MOVEX_HWDEC=d3d11va` selects strict hardware mode; `MOVEX_HWDEC=auto` opts in to hardware with software fallback during initialization/format negotiation; `MOVEX_HWDEC=software` explicitly selects CPU. A transfer/device failure during playback is reported. Until a GPU-resident path is implemented, do not claim hardware decode makes the app more efficient. Ten engine unit tests passed after changing the default; 18 desktop-core tests and 31 legacy Tauri tests passed (live provider/account tests excluded).

## GPUI playback smoke — Windows, 2027-01-02

Release build, isolated profile (catalog network startup suppressed for the explicit local test source); synthetic 1080p30 H.264/AAC, default CPU decode, GPU-backed GPUI display. Audio output was muted by the smoke option. Render-tree instrumentation, not a physical screen capture or audibility test. First image at 241 ms; 898 frame tree updates in 30.018 s (PTS 29.900 s). Pause acknowledged without additional frame updates for 60.010 s. Stop acknowledged in 4 ms and stopped state held for 60.002 s. Excluded first 2 s and last 1 s of each phase for process averages.

| Phase | Samples | Mean CPU (% of one logical core) | Mean working set (MiB) | Mean private commit (MiB) |
|---|---:|---:|---:|---:|
| Playing | 27 | 25.71 | 168.00 | 222.32 |
| Paused | 57 | 0.77 | 171.35 | 225.16 |
| Stopped | 57 | 0.52 | 96.18 | 149.29 |

Raw local files are in `target/qa-metrics/gpui-smoke-20270102T075358455Z/` (events.csv, samples.csv, samples.gpu.csv). Whole-device GPU utilization also included other running apps, so do not assign it to AnimeView. The memory delta after Stop is encouraging but does not prove a leak-free long session. This is the initial GPUI native baseline, measured before later overlay, settings and visibility changes; no matched full Tauri measurement yet. Live catalog, profile, provider streams, audible sound, visual quality and full feature parity still require acceptance.
