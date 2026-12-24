-- OpoTester schema v1. Later versions are additive (V2__*.sql, ...).

-- Key/value settings (selected profile, theme, ...).
CREATE TABLE setting (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

-- Exam profiles are stored as JSON so the user can edit them; `builtin` rows are refreshed on start.
CREATE TABLE exam_profile (
    id      TEXT PRIMARY KEY,
    json    TEXT NOT NULL,
    builtin INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE syllabus (
    id     TEXT PRIMARY KEY,
    name   TEXT NOT NULL,
    source TEXT
) STRICT;

CREATE TABLE block (
    syllabus_id TEXT    NOT NULL REFERENCES syllabus(id) ON DELETE CASCADE,
    number      INTEGER NOT NULL,
    title       TEXT    NOT NULL,
    scope       TEXT CHECK (scope IN ('general', 'specific')),
    PRIMARY KEY (syllabus_id, number)
) STRICT;

CREATE TABLE topic (
    syllabus_id  TEXT    NOT NULL,
    number       INTEGER NOT NULL,
    title        TEXT    NOT NULL,
    block_number INTEGER NOT NULL,
    PRIMARY KEY (syllabus_id, number),
    FOREIGN KEY (syllabus_id, block_number) REFERENCES block(syllabus_id, number) ON DELETE CASCADE
) STRICT;

-- The same material appearing in two syllabi (e.g. Tecnólogos topic 12 = TSE topic 30).
CREATE TABLE topic_mapping (
    from_syllabus TEXT    NOT NULL,
    from_topic    INTEGER NOT NULL,
    to_syllabus   TEXT    NOT NULL,
    to_topic      INTEGER NOT NULL,
    PRIMARY KEY (from_syllabus, from_topic, to_syllabus, to_topic),
    FOREIGN KEY (from_syllabus, from_topic) REFERENCES topic(syllabus_id, number) ON DELETE CASCADE,
    FOREIGN KEY (to_syllabus, to_topic)     REFERENCES topic(syllabus_id, number) ON DELETE CASCADE
) STRICT;

CREATE TABLE question (
    id          INTEGER PRIMARY KEY,
    -- Hash of stem + options, so re-importing a file updates instead of duplicating.
    hash        TEXT    NOT NULL UNIQUE,
    stem        TEXT    NOT NULL,
    explanation TEXT,
    reference   TEXT,
    -- Where it comes from: 'own', 'official:2026', 'official:2023', 'import:<file>'.
    source      TEXT    NOT NULL,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at  INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE option (
    question_id INTEGER NOT NULL REFERENCES question(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,            -- 0 = a, 1 = b, ...
    text        TEXT    NOT NULL,
    is_correct  INTEGER NOT NULL DEFAULT 0 CHECK (is_correct IN (0, 1)),
    PRIMARY KEY (question_id, position)
) STRICT;

CREATE TABLE question_topic (
    question_id INTEGER NOT NULL REFERENCES question(id) ON DELETE CASCADE,
    syllabus_id TEXT    NOT NULL,
    topic       INTEGER NOT NULL,
    PRIMARY KEY (question_id, syllabus_id, topic),
    FOREIGN KEY (syllabus_id, topic) REFERENCES topic(syllabus_id, number) ON DELETE CASCADE
) STRICT;
CREATE INDEX question_topic_by_topic ON question_topic (syllabus_id, topic);

-- Full-text search over stem, options and explanation (filled by the importer and the editor).
CREATE VIRTUAL TABLE question_fts USING fts5 (
    stem, options, explanation,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE test_session (
    id           INTEGER PRIMARY KEY,
    profile_id   TEXT    NOT NULL,
    -- Profile as it was when the test started, so old results keep their own rules.
    profile_json TEXT    NOT NULL,
    mode         TEXT    NOT NULL CHECK (mode IN ('exam', 'practice')),
    config_json  TEXT    NOT NULL DEFAULT '{}',
    started_at   INTEGER NOT NULL,
    -- Absolute end time (unix ms) of a countdown, so the timer survives a restart.
    deadline_ms  INTEGER,
    finished_at  INTEGER,
    score_json   TEXT
) STRICT;

CREATE TABLE session_item (
    session_id   INTEGER NOT NULL REFERENCES test_session(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    question_id  INTEGER NOT NULL REFERENCES question(id),
    section_id   TEXT    NOT NULL,
    is_reserve   INTEGER NOT NULL DEFAULT 0 CHECK (is_reserve IN (0, 1)),
    annulled     INTEGER NOT NULL DEFAULT 0 CHECK (annulled IN (0, 1)),
    -- Position of the option shown at each slot: the answer is stored as the option's own position.
    chosen       INTEGER,
    struck_mask  INTEGER NOT NULL DEFAULT 0,
    flagged      INTEGER NOT NULL DEFAULT 0 CHECK (flagged IN (0, 1)),
    time_spent_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (session_id, position)
) STRICT;

-- Spaced review (Leitner boxes 1-5).
CREATE TABLE review_state (
    question_id  INTEGER PRIMARY KEY REFERENCES question(id) ON DELETE CASCADE,
    box          INTEGER NOT NULL DEFAULT 1 CHECK (box BETWEEN 1 AND 5),
    due_at       INTEGER NOT NULL,
    streak       INTEGER NOT NULL DEFAULT 0,
    last_correct INTEGER,
    last_seen_at INTEGER
) STRICT;
CREATE INDEX review_state_due ON review_state (due_at);

CREATE TABLE question_issue (
    id          INTEGER PRIMARY KEY,
    question_id INTEGER NOT NULL REFERENCES question(id) ON DELETE CASCADE,
    note        TEXT    NOT NULL,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    resolved    INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0, 1))
) STRICT;
