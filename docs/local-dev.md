# Локальный стенд MoveX

Для Mac с Apple Silicon нужен Docker Desktop, для Linux x86-64 — Docker Engine с Compose v2 и BuildKit. Сборка выбирает архитектуру Docker-хоста. Все команды выполняются из корня проекта в POSIX-совместимой оболочке.

## Первый запуск

```sh
./infra/init-env.sh
docker compose config --quiet
docker compose up -d --build --wait
curl -fsS http://127.0.0.1:8080/health
```

Скрипт использует OpenSSL, генерирует отдельные значения `POSTGRES_PASSWORD` и `JWT_SECRET` и создаёт `.env` с правами 0600. Если файл уже есть, проверьте его вручную. Задайте пароль и секрет командой `openssl rand -hex 32` по отдельности. Для существующей базы сохраните текущий пароль в `.env`. PostgreSQL применяет переменные инициализации при создании пустого тома. Используйте URL-безопасные значения реквизитов, так как Compose подставляет их в `DATABASE_URL`. Для проверки конфигурации используйте `config --quiet`, обычный вывод содержит секреты.

Добавьте выданный вам `KODIK_API_TOKEN` в `.env` для загрузки данных Kodik. Адреса `KODIK_API_BASE` и `KODIK_PLAYER_BASE` задаются по отдельности. После изменения настроек примените их командой `docker compose up -d --wait server`.

В клиенте на этой машине укажите `http://127.0.0.1:8080`. Порт меняется через `SERVER_PORT`. Для ссылок на изображения старых клиентов `MOVEX_PUBLIC_BASE` по умолчанию использует `http://localhost` с этим портом. При работе через TLS задайте `MOVEX_PUBLIC_BASE=https://localhost:8443` с выбранным HTTPS-портом. API доступен только на loopback. PostgreSQL доступен через `docker compose exec postgres psql -U movex -d movex` при стандартных именах пользователя и базы. Сервер применяет миграции при запуске.

- `/health` отвечает `{"status":"ok"}`, когда HTTP-сервер запущен. Начальная загрузка каталога может ещё продолжаться.
- `docker compose logs --tail 50 server` показывает ход синхронизации.
- `MOVEX_CORS_ORIGINS` позволяет задать список разрешённых источников через запятую. Пустое значение использует настройки сервера.
- `MOVEX_IMAGE_HOSTS` задаёт разрешённые HTTPS-хосты изображений через запятую. Бюджет кэша по умолчанию указан в `.env.example`.

## Локальные HTTPS и WSS

```sh
docker compose --profile tls up -d --build --wait
docker compose exec -T caddy cat /data/caddy/pki/authorities/local/root.crt > $HOME/.movex-ca.crt
curl --cacert $HOME/.movex-ca.crt https://localhost:8443/health
```

Caddy выдаёт сертификаты внутреннего центра для localhost и 127.0.0.1. Файл `$HOME/.movex-ca.crt` содержит публичный сертификат. Укажите его через `--cacert` в curl или добавьте в доверенные сертификаты тестового профиля клиента. Для подключения используйте `https://localhost:8443`. Caddy автоматически проксирует WebSocket по `wss://localhost:8443/ws/rooms/{code}`. `HTTPS_PORT` меняет внешний порт. Для Windows на другом компьютере можно пробросить оба локальных порта с Windows через SSH на Docker-хост, например `ssh -N -L 8443:127.0.0.1:8443 -L 8080:127.0.0.1:8080 user@host`.

## Данные и обновление

Compose сохраняет учётные записи и библиотеку в томе `movex_pg_data`. Том `movex_catalog` содержит каталог SQLite и кэш изображений в `/app/.movex`. Caddy сохраняет локальный центр сертификации в `movex_caddy_data`. Имена томов включают префикс проекта Compose. Используйте прежнее имя проекта для повторного подключения данных.

При переходе с образа, который запускал API от root, остановите сервер и один раз передайте старый том пользователю нового образа, если сервер сообщает об ошибке доступа к каталогу.

```sh
docker compose stop server
docker compose run --rm --no-deps --user 0 server chown -R 10001:10001 /app/.movex
docker compose up -d --build --wait
```

Остановить стенд с сохранением томов можно командой `docker compose --profile tls down`. Для обновления кода повторите запуск с `--build`.

## CI

GitHub Actions проверяет форматирование Rust, сервер, общую библиотеку, Compose и сборку API на Linux x86-64. Отдельная задача на Windows x64 запускает `npm ci`, сборку и тесты интерфейса, затем собирает EXE в режиме release с локальными ресурсами интерфейса. Запуск клиента и воспроизведение проверяются вручную на Windows с `libmpv-2.dll` рядом с EXE.
