-- 숙고(결정 0078 A2-라): Lucia가 스스로 깨어 생각하는 턴(ponder_turns)과, 그 턴을 깨운 것(ponder_wakes, 깨움 줄).
-- 언제 깰지·무엇을 할지는 데몬이 정하고, 여기는 기록만 한다. 둘 다 90일 남긴다(생각 로그와 같다).
CREATE TABLE ponder_turns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    ended_at TEXT,
    run_id TEXT NOT NULL DEFAULT '',
    session TEXT NOT NULL DEFAULT '',
    wakes TEXT NOT NULL DEFAULT '[]',          -- JSON: [{kind, key, text, urgent}]
    outcome TEXT NOT NULL DEFAULT 'running',   -- running | acted | spoke | idle | failed | stopped
    summary TEXT NOT NULL DEFAULT '',          -- report_result의 summary(무엇을 정했고 왜)
    note TEXT NOT NULL DEFAULT '',             -- 다음 턴의 자신에게 남긴 메모
    next_at TEXT,                              -- 이 턴이 정한 다음 때
    next_why TEXT NOT NULL DEFAULT '',
    cost_usd REAL NOT NULL DEFAULT 0,
    label TEXT,                                -- good | bad(사용자의 평가)
    labeled_at TEXT
);
CREATE INDEX ponder_turns_by_at ON ponder_turns (at);

CREATE TABLE ponder_wakes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    kind TEXT NOT NULL,                        -- gate | self | task | card | agenda | agenda_now | chat | node | manual
    key TEXT NOT NULL,
    text TEXT NOT NULL DEFAULT '',
    urgent INTEGER NOT NULL DEFAULT 0,
    tainted INTEGER NOT NULL DEFAULT 1,
    turn INTEGER,                              -- 쓴 턴. NULL이면 기다리는 중
    dropped_at TEXT,                           -- 버린 때(24시간 넘게 기다림, 두 번 실패)
    tries INTEGER NOT NULL DEFAULT 0           -- 이 깨움을 쥔 턴이 실패한 횟수(한 번은 다시 기다리고, 두 번이면 버린다)
);
-- 기다리는 깨움 가운데 같은 key는 하나뿐이다.
CREATE UNIQUE INDEX ponder_wakes_waiting_key ON ponder_wakes (key) WHERE turn IS NULL AND dropped_at IS NULL;
CREATE INDEX ponder_wakes_by_turn ON ponder_wakes (turn);

-- 생각 로그: 숙고가 쓴 말 그대로(speech), 이 줄을 만든·쓴 숙고 턴(turn).
ALTER TABLE thoughts ADD COLUMN speech TEXT;
ALTER TABLE thoughts ADD COLUMN turn INTEGER;
-- 의제: 깨울 조건이 한 번 깨운 때(라-2가 쓴다).
ALTER TABLE agenda_items ADD COLUMN wake_fired_at TEXT;
-- 의제: 깨울 조건을 건 때(메일·상황판 조건은 이 뒤의 것만 본다). 옛 항목은 고친 때로 채운다.
ALTER TABLE agenda_items ADD COLUMN wake_set_at TEXT;
UPDATE agenda_items SET wake_set_at = updated_at;
-- 의제: 다시 볼 때(review_at)가 지나 한 번 깨운 때. review_at을 고치면 비운다.
ALTER TABLE agenda_items ADD COLUMN review_fired_at TEXT;
