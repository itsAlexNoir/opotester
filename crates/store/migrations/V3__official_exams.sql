-- A question that must not appear in practice: annulled by the tribunal, or taken out by the user.
-- It stays in the database because official exams and past tests still refer to it.
ALTER TABLE question ADD COLUMN retired INTEGER NOT NULL DEFAULT 0 CHECK (retired IN (0, 1));

-- An imported official exam: its questions in the original order, with its own scoring profile.
CREATE TABLE exam (
    id           TEXT PRIMARY KEY,
    name         TEXT    NOT NULL,
    year         INTEGER,
    profile_id   TEXT    NOT NULL,
    -- The rules of that exam (questions, reserve, penalty, time) as they were published.
    profile_json TEXT    NOT NULL,
    source       TEXT    NOT NULL,
    imported_at  INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE exam_item (
    exam_id     TEXT    NOT NULL REFERENCES exam(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    -- Number printed in the booklet (reserve questions continue after the last one).
    number      INTEGER NOT NULL,
    question_id INTEGER NOT NULL REFERENCES question(id),
    section_id  TEXT    NOT NULL,
    is_reserve  INTEGER NOT NULL DEFAULT 0 CHECK (is_reserve IN (0, 1)),
    annulled    INTEGER NOT NULL DEFAULT 0 CHECK (annulled IN (0, 1)),
    PRIMARY KEY (exam_id, position)
) STRICT;
