# Repository Guidelines

## Project Structure

MoveX is a Rust 2021 workspace with a React desktop client.

- `apps/server/src/` contains the Axum API, authentication, and WebSocket handlers. Library and Watch Party routes live in `routes/`.
- `crates/shared/src/` defines API models and provider types. When changing a response, check the corresponding TypeScript definitions in `apps/desktop/src/types.ts`.
- `apps/desktop/src/` contains React components, Tailwind styles, and translations in `i18n.ts`.
- `apps/desktop/src-tauri/` holds native commands, the libmpv player, provider integrations, and application assets in `icons/`.
- `migrations/` contains PostgreSQL migrations. Give each new migration the next numeric prefix, such as `0002_add_watch_index.sql`.

## Build and Development

Run `./infra/init-env.sh` from the root on first setup. Keep local credentials out of Git. See `docs/local-dev.md` for Docker volumes and HTTPS.

- `docker compose up -d --build` builds and starts the API and PostgreSQL.
- `curl http://localhost:8080/health` should return `{"status":"ok"}`.
- `cargo check -p movex-server` checks the backend and its shared dependencies.

Run desktop commands from `apps/desktop/` with Node.js and Rust installed. On macOS, install mpv with `brew install mpv`.

- `npm ci` installs dependencies from the lockfile.
- `npm run tauri dev` launches the native client. Use `npm run dev` for Vite alone.
- `npm run build` checks TypeScript and builds the frontend with Vite.

## Coding Style

Use four spaces in Rust, `snake_case` for modules and functions, and `PascalCase` for types. Check formatting with `cargo fmt --all -- --check`. In strict TypeScript, use two spaces, double quotes, and `camelCase` for variables and functions. Match component filenames to their exports, as in `PlayerOverlay.tsx`.

## Testing

Run `cargo test --workspace` from the root and `npm test` from `apps/desktop` with Node.js 22.18+. Place Rust tests beside the implementation in a `#[cfg(test)]` module. Use `apps/desktop/tests/*.test.mjs` for Node tests. Share wire examples through `crates/shared/fixtures/`. For playback changes, verify play, pause, and seeking in the native client.

## Commits and Pull Requests

The initial commit uses `feat:`. Follow that pattern with a short summary, such as `fix: restore playback after seeking`. Describe the change, link related issues, and list checks performed. Include screenshots for visible UI changes.
