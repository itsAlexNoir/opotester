-- Order in which a question's options were shown (JSON array of original option indices), so a
-- shuffled test looks the same after a restart. `chosen` and `struck_mask` always use the
-- original indices, which are the ones the answer key refers to.
ALTER TABLE session_item ADD COLUMN option_order TEXT NOT NULL DEFAULT '[]';
CREATE INDEX session_item_question ON session_item (question_id);
