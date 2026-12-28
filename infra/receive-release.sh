#!/usr/bin/env bash
set -euo pipefail
cd /opt/movex
[[ ${SSH_ORIGINAL_COMMAND:-} =~ ^[0-9a-f]{40}$ ]] || exit 64
exec 9>.deploy.lock
flock -n 9
export MOVEX_IMAGE="movex-server:$SSH_ORIGINAL_COMMAND"
compose=(docker compose -p movex -f docker-compose.yml -f infra/production.yml --profile tls)
"${compose[@]}" config --quiet
docker load
docker image inspect "$MOVEX_IMAGE" >/dev/null
previous=$(cat .current-image 2>/dev/null || true)
if "${compose[@]}" up -d --no-build --wait --wait-timeout 180 &&
   curl -fsS --max-time 10 http://127.0.0.1:8080/health | grep -q '"status":"ok"'; then
    echo "$MOVEX_IMAGE" > .current-image.tmp
    mv .current-image.tmp .current-image
    if [[ -f .previous-image ]]; then
        old=$(cat .previous-image)
        if [[ $old =~ ^movex-server:[0-9a-f]{40}$ && $old != "$previous" && $old != "$MOVEX_IMAGE" ]]; then
            docker image rm "$old" || true
        fi
    fi
    echo "$previous" > .previous-image
    echo "Healthy: $MOVEX_IMAGE"
else
    if [[ $previous =~ ^movex-server:[0-9a-f]{40}$ ]]; then
        MOVEX_IMAGE="$previous" "${compose[@]}" up -d --no-build --wait --wait-timeout 180
    fi
    exit 1
fi
