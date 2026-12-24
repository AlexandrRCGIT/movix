# MoveX

Кроссплатформенное десктоп-приложение для просмотра аниме (Tauri v2 + Rust + React + Axum + PostgreSQL).

## Структура
- `crates/shared` — общие DTO, модели API, типы `AnimeProvider` и Watch Party.
- `apps/server` — бэкенд на Rust (`axum` + `sqlx` + PostgreSQL + WebSocket Watch Party).
- `apps/desktop` — десктоп-клиент (Tauri v2 + React + TypeScript + Tailwind CSS + i18n).
- `migrations` — SQL-миграции PostgreSQL.

## Запуск Backend в Docker (на ПК)
```bash
cp .env.example .env
docker compose up -d --build
```
Проверка: `curl http://localhost:8080/health` -> `{"status":"ok"}`.

## Запуск Desktop-клиента (macOS)
Требуются Node.js, Rust (`rustup`) и (для следующих этапов плеера) `mpv` (`brew install mpv`).
```bash
cd apps/desktop
npm install
npm run tauri dev
```
В разделе **Настройки** клиента можно указать адрес ПК с Docker-бэкендом (например, `http://192.168.1.50:8080`) и проверить соединение.
