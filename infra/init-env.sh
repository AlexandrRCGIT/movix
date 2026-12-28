#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
umask 077

if [ -e .env ]; then
    echo ".env already exists. Keep the existing credentials or edit it manually." >&2
    exit 1
fi

db_password=$(openssl rand -hex 32)
jwt_secret=$(openssl rand -hex 32)
set -C
sed -e "s/^POSTGRES_PASSWORD=$/POSTGRES_PASSWORD=$db_password/" \
    -e "s/^JWT_SECRET=$/JWT_SECRET=$jwt_secret/" .env.example > .env
