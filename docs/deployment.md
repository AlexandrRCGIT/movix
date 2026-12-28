# Развёртывание MoveX

После push в `main` GitHub Actions проверяет сервер и клиент Windows, собирает Linux-образ на runner и передаёт его по SSH. Для запуска только через PR включите защиту ветки от прямых push. Для повторной попытки используйте Re-run failed jobs у соответствующего push. Ручной запуск workflow выполняет только проверки.

## Подготовка до слияния

1. Направьте `anime-view.org` на VPS. Для Caddy нужны входящие TCP 80 и 443. API слушает на loopback порту 8080, PostgreSQL доступен внутри Docker.
2. Установите Docker Engine с Compose v2.24.4 или новее. Создайте пользователя `deploy` с доступом к Docker и каталогу `/opt/movex`. Доступ к Docker эквивалентен правам root. Используйте отдельную пару ключей и ограничьте открытый ключ строкой `restrict,command="/opt/movex/infra/receive-release.sh" ssh-ed25519 …` в authorized_keys.
3. Скопируйте `docker-compose.yml` и файлы `infra/{production.yml,Caddyfile.production,receive-release.sh}` в `/opt/movex`, сохранив структуру. Скрипту нужны права на исполнение. При изменении этих файлов обновите их на VPS до слияния. Workflow передаёт только образ.
4. В `/opt/movex/.env` с правами 600 для deploy задайте отдельные случайные `POSTGRES_PASSWORD` и `JWT_SECRET` (каждый через `openssl rand -hex 32`) и `KODIK_API_TOKEN`. Оставьте `SERVER_PORT=8080`. Не перезаписывайте секреты при обновлении.
5. В GitHub Environment `production` разрешите деплой только из `main`. Задайте секреты `DEPLOY_KEY` (закрытый SSH-ключ), `DEPLOY_HOST` (имя или IP VPS) и `DEPLOY_KNOWN_HOSTS` (строка known_hosts для этого адреса, сверенная с консолью VPS).

## Проверка и восстановление

Скрипт проверяет состояние контейнеров и локальный `/health`. После выпуска проверьте `curl -fsS https://anime-view.org/health` и доступность каталога. При неудачном старте скрипт пытается вернуть последний рабочий образ. Миграции БД при этом сохраняются. Перед несовместимыми миграциями сделайте внешнюю резервную копию PostgreSQL и каталога.
