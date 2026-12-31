CREATE TABLE IF NOT EXISTS room (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    session TEXT NOT NULL,
    mcp_token TEXT NOT NULL UNIQUE,
    main_profile TEXT NOT NULL,
    allowance INTEGER NOT NULL DEFAULT 0 CHECK (allowance BETWEEN 0 AND 12),
    goal TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS memory (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    evidence TEXT NOT NULL,
    status TEXT NOT NULL,
    author TEXT NOT NULL,
    run TEXT NOT NULL,
    supersedes INTEGER,
    updated INTEGER NOT NULL DEFAULT (unixepoch()),
    verified_by TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE IF NOT EXISTS work (
    id TEXT PRIMARY KEY,
    mcp_token TEXT UNIQUE,
    role TEXT NOT NULL,
    task TEXT NOT NULL,
    acceptance TEXT NOT NULL,
    risk TEXT NOT NULL,
    state TEXT NOT NULL,
    profile TEXT NOT NULL,
    base TEXT NOT NULL DEFAULT '',
    excludes_changes INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT '',
    parent TEXT NOT NULL DEFAULT '',
    depth INTEGER NOT NULL DEFAULT 0 CHECK (depth BETWEEN 0 AND 2),
    outcome TEXT NOT NULL DEFAULT '',
    evidence TEXT NOT NULL DEFAULT '',
    summary TEXT NOT NULL DEFAULT '',
    answer TEXT NOT NULL DEFAULT '',
    archived INTEGER NOT NULL DEFAULT 0,
    resume INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL DEFAULT (unixepoch()),
    updated INTEGER NOT NULL DEFAULT (unixepoch()),
    warnings TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS work_state ON work(state, archived);
CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY,
    work TEXT NOT NULL,
    kind TEXT NOT NULL,
    created INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE IF NOT EXISTS room_automation (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    mode TEXT NOT NULL CHECK (mode IN ('chat','off','limited')),
    chain_limit INTEGER NOT NULL DEFAULT 4 CHECK (chain_limit BETWEEN 1 AND 12),
    worker_override TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS chat_authorization (
    id TEXT PRIMARY KEY,
    user_message TEXT NOT NULL,
    scope TEXT NOT NULL,
    identity TEXT NOT NULL,
    max_handoffs INTEGER NOT NULL CHECK (max_handoffs BETWEEN 1 AND 12),
    started INTEGER NOT NULL DEFAULT 0 CHECK (started >= 0 AND started <= max_handoffs),
    created INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE IF NOT EXISTS authorized_work (
    work TEXT PRIMARY KEY,
    authorization TEXT NOT NULL,
    assignment TEXT NOT NULL,
    legacy_goal TEXT NOT NULL DEFAULT '',
    UNIQUE(authorization, assignment)
);
CREATE INDEX IF NOT EXISTS chat_authorization_identity ON chat_authorization(identity);
CREATE TABLE IF NOT EXISTS authorization_turn (
    turn TEXT PRIMARY KEY,
    authorization TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS memory_peer (
    provider TEXT PRIMARY KEY CHECK(provider IN ('claude','codex')),
    token TEXT NOT NULL UNIQUE
);
CREATE INDEX IF NOT EXISTS memory_kind_id ON memory(kind,id DESC);
CREATE TABLE IF NOT EXISTS room_workspace (
    id INTEGER PRIMARY KEY CHECK(id=1),
    mode TEXT NOT NULL CHECK(mode IN ('git','folder')),
    git_dir TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS memory_meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS main_prompt (
    id INTEGER PRIMARY KEY CHECK(id=1),
    session TEXT NOT NULL,
    turn TEXT NOT NULL,
    prompt TEXT NOT NULL
);

-- Pre-v7 chat grants were self-attested and cannot authorize new follow-ups.
CREATE TABLE IF NOT EXISTS verified_grant (authorization TEXT PRIMARY KEY);

CREATE INDEX IF NOT EXISTS events_work_kind ON events(work,kind);
CREATE TABLE IF NOT EXISTS mission_calls (
    work TEXT NOT NULL,
    stage TEXT NOT NULL,
    provider TEXT NOT NULL,
    micros INTEGER,
    elapsed_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS calls_work ON mission_calls(work);
