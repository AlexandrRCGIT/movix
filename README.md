# MoveX

[ТЗ на оптимизацию нативного клиента, замеры и порядок продолжения работы](docs/reborn/PERFORMANCE.md) · ветка `disign-reborn`, база `e84f63d`.

В ветке `disign-reborn` основной клиент AnimeView для Windows и macOS написан на Rust с Iced и libmpv. Для запуска из корня выполните `cargo run --locked -p movex-native`. На macOS установите mpv через Homebrew. На Windows поместите `libmpv-2.dll` рядом с исполняемым файлом.

[Снимки нативного интерфейса и сборка](docs/reborn/README.md) · [Техническое задание](docs/reborn/SPEC.md) · [Ревью и приёмка](docs/reborn/REVIEW.md)

Старый клиент Tauri сохранён для сравнения и проверки переноса данных. Инструкции npm ниже относятся только к нему.

## Структура
- `crates/shared` — общие DTO, модели API, типы `AnimeProvider` и Watch Party.
- `apps/server` — бэкенд на Rust (`axum` + `sqlx` + PostgreSQL + WebSocket Watch Party).
- `apps/native` — клиент на Rust без WebView.
- `crates/desktop-core` — общее ядро каталога, профиля и плеера.
- `apps/desktop` — прежний десктоп-клиент (Tauri v2 + React + TypeScript + Tailwind CSS + i18n).
- `migrations` — SQL-миграции PostgreSQL.

## Запуск Backend в Docker (на ПК)
```bash
./infra/init-env.sh
docker compose up -d --build --wait
```
Проверьте доступность API командой `curl http://localhost:8080/health`. Сбор каталога продолжается в фоне. Настройка токена Kodik, HTTPS и постоянных томов описана в [инструкции для локального стенда](docs/local-dev.md).

## Локальный запуск с Kodik на Windows

Укажите `KODIK_API_TOKEN` в локальном `.env` в корне проекта. Для первой сборки выполните `cargo build -p movex-server`, затем `npm run build` из `apps/desktop` и `cargo build --release -p movex-desktop --features custom-protocol` из корня. Поместите `libmpv-2.dll` рядом с клиентом в `target/release`.

Открывайте `MoveX.cmd`. Если сервер на порту 8080 уже доступен, клиент использует его. Иначе запускается `movex-server --kodik-only` на 127.0.0.1:8080 без PostgreSQL. В этом режиме доступны каталог, кэш изображений и проверка связи. Сервер работает в фоне до завершения процесса или перезагрузки. Для библиотеки и комнат используйте полный сервер. Адрес клиента по умолчанию — `http://localhost:8080`.

## Запуск Desktop-клиента (macOS)
Требуются Node.js 22.18+ для тестов, Rust (`rustup`) и `mpv` (`brew install mpv`).
```bash
cd apps/desktop
npm ci
npm run tauri dev
```
В разделе **Настройки** укажите `http://localhost:8080` и проверьте соединение. По умолчанию Docker публикует порт только на этом компьютере.

## Профиль и история

Для синхронизации нужен сервер с PostgreSQL. В настройках клиента войдите в аккаунт или зарегистрируйтесь. Гостевую библиотеку можно перенести при первом входе. Приложение хранит списки и позицию просмотра локально и отправляет изменения при восстановлении связи.

[Проверка на Windows x64 и результаты локального прогона](docs/reborn-validation.md) · [Протокол сервера комнат](docs/rooms.md). Подключение плееров к комнатам в клиенте пока недоступно.
