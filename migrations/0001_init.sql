CREATE TABLE IF NOT EXISTS users (
    id UUID PRIMARY KEY,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS user_anime_lists (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    anime_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('watching', 'planned', 'completed', 'dropped', 'on_hold')),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, provider, anime_id)
);

CREATE TABLE IF NOT EXISTS watch_history (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    anime_id TEXT NOT NULL,
    episode_number INT NOT NULL,
    position_sec DOUBLE PRECISION NOT NULL DEFAULT 0,
    duration_sec DOUBLE PRECISION NOT NULL DEFAULT 0,
    is_watched BOOLEAN NOT NULL DEFAULT false,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, provider, anime_id, episode_number)
);

CREATE INDEX IF NOT EXISTS idx_watch_history_user_updated
    ON watch_history (user_id, updated_at DESC);
