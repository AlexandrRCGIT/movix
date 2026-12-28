CREATE TABLE auth_sessions (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX auth_sessions_expiry ON auth_sessions(expires_at);

CREATE TABLE library_changes (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    revision BIGINT NOT NULL,
    title_id TEXT NOT NULL,
    fields JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, revision)
);
CREATE INDEX library_changes_title ON library_changes(user_id, title_id, revision DESC);
CREATE TABLE library_operations (
    user_id UUID NOT NULL,
    operation_id UUID NOT NULL,
    revision BIGINT NOT NULL,
    request JSONB NOT NULL,
    PRIMARY KEY (user_id, operation_id),
    FOREIGN KEY (user_id, revision) REFERENCES library_changes(user_id, revision) ON DELETE CASCADE
);

-- Retain provider keys and every old episode. The latest episode is the resume point.
WITH history AS (
    SELECT user_id, provider, anime_id, max(updated_at) AS updated_at,
        jsonb_agg(jsonb_build_object('episode',episode_number,'season',1,
            'position_sec',position_sec,'duration_sec',duration_sec,'watched',is_watched,
            'updated_at',extract(epoch from updated_at)::bigint) ORDER BY updated_at DESC,episode_number DESC) AS episodes
    FROM watch_history GROUP BY user_id, provider, anime_id
), combined AS (
    SELECT user_id,provider,anime_id,l.status,h.episodes,greatest(l.updated_at,h.updated_at) AS updated_at
    FROM user_anime_lists l FULL JOIN history h USING(user_id,provider,anime_id)
)
INSERT INTO library_changes(user_id,revision,title_id,fields,updated_at)
SELECT user_id,row_number() OVER (PARTITION BY user_id ORDER BY provider,anime_id),
    provider || ':' || anime_id,
    jsonb_strip_nulls(jsonb_build_object('legacy',jsonb_build_object('provider',provider,'anime_id',anime_id),
        'status',status,'progress',episodes->0)) || COALESCE((SELECT jsonb_object_agg('episode:1:' || (e->>'episode'),e) FROM jsonb_array_elements(episodes) e),'{}'::jsonb),updated_at
FROM combined;

CREATE VIEW library_current AS
SELECT *,coalesce(fields->'legacy'->>'provider',fields->'summary'->>'provider') AS provider,
    coalesce(fields->'legacy'->>'anime_id',fields->'summary'->>'id') AS anime_id
FROM (SELECT DISTINCT ON (user_id,title_id) * FROM library_changes
      ORDER BY user_id,title_id,revision DESC) latest;
