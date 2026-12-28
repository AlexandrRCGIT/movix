PRAGMA user_version=1;
CREATE TABLE publication(dataset TEXT NOT NULL, revision INTEGER NOT NULL, applied_at INTEGER NOT NULL);
CREATE TABLE titles(
    title_id TEXT PRIMARY KEY NOT NULL,
    search TEXT NOT NULL,
    name TEXT NOT NULL,
    stamp TEXT NOT NULL,
    year INTEGER,
    episodes INTEGER,
    featured INTEGER NOT NULL,
    source INTEGER NOT NULL,
    status INTEGER NOT NULL,
    era INTEGER NOT NULL,
    length INTEGER NOT NULL,
    genre_factor REAL NOT NULL,
    rating REAL
);
CREATE INDEX latest ON titles(stamp DESC, title_id);
CREATE INDEX by_year ON titles(year, stamp DESC, title_id);
CREATE INDEX by_name ON titles(name, stamp DESC, title_id);
CREATE INDEX by_episodes ON titles(episodes DESC, stamp DESC, title_id);
CREATE INDEX by_featured ON titles(featured, stamp DESC, title_id);
-- Keep result payloads out of scans for counts and substring searches.
CREATE TABLE summaries(
    title_id TEXT PRIMARY KEY REFERENCES titles ON DELETE CASCADE,
    summary TEXT NOT NULL
);
CREATE TABLE details(
    title_id TEXT PRIMARY KEY REFERENCES titles ON DELETE CASCADE,
    document TEXT NOT NULL
);
CREATE TABLE genres(
    title_id TEXT REFERENCES titles ON DELETE CASCADE,
    genre TEXT,
    PRIMARY KEY(title_id,genre)
) WITHOUT ROWID;
CREATE INDEX by_genre ON genres(genre,title_id);
-- Merged aliases and materials can move before their old title is deleted
-- in the same delta. Check uniqueness at the end of the transaction.
CREATE TABLE aliases(
    title_id TEXT REFERENCES titles ON DELETE CASCADE,
    alias TEXT,
    PRIMARY KEY(title_id,alias)
) WITHOUT ROWID;
CREATE INDEX by_alias ON aliases(alias);
CREATE TABLE sources(
    id INTEGER PRIMARY KEY,
    title_id TEXT NOT NULL REFERENCES titles ON DELETE CASCADE,
    provider TEXT NOT NULL,
    material_id TEXT NOT NULL,
    available INTEGER,
    player TEXT,
    UNIQUE(title_id,provider,material_id)
);
CREATE INDEX by_material ON sources(provider,material_id);
CREATE TABLE translations(
    source INTEGER PRIMARY KEY REFERENCES sources ON DELETE CASCADE,
    translation_id TEXT,
    name TEXT,
    kind TEXT,
    quality TEXT
);
CREATE INDEX by_translation ON translations(translation_id);
CREATE TABLE seasons(
    id INTEGER PRIMARY KEY,
    source INTEGER NOT NULL REFERENCES sources ON DELETE CASCADE,
    label TEXT NOT NULL,
    available INTEGER,
    player TEXT,
    UNIQUE(source,label)
);
CREATE TABLE episodes(
    season INTEGER NOT NULL REFERENCES seasons ON DELETE CASCADE,
    episode_id TEXT NOT NULL,
    label TEXT,
    available INTEGER,
    player TEXT,
    PRIMARY KEY(season,episode_id)
) WITHOUT ROWID;
CREATE INDEX by_episode ON episodes(episode_id);
