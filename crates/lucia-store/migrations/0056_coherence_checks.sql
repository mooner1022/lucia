-- 보내기 전 앞뒤 맞추기(결정 0085): 사람 없이 사용자에게 보내는 말을 앞서 오간 말과 맞춰 본 기록.
-- 판정기의 정확도를 재고, 막지 않는 반복 판정의 자료를 모은다.
CREATE TABLE coherence_checks (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    at          TEXT NOT NULL,
    point       TEXT NOT NULL,                -- speech(먼저 건 말을 보낼 때) | report(사람 없는 실행의 보고)
    run_id      TEXT,                         -- 말을 쓴 실행
    purpose     TEXT NOT NULL DEFAULT '',     -- followup | evening_preview | morning_briefing | routine | ponder ...
    draft       TEXT NOT NULL,                -- 보내려던 말(가려서 600자까지)
    candidates  TEXT NOT NULL DEFAULT '[]',   -- JSON [에피소드 id]: 판정기에 넘긴 앞의 말
    verdict     TEXT NOT NULL,                -- ok | conflict | skipped | failed
    conflicts   TEXT NOT NULL DEFAULT '[]',   -- JSON [{episode, claim}]
    repeats     TEXT NOT NULL DEFAULT '[]',   -- JSON [에피소드 id]
    note        TEXT NOT NULL DEFAULT '',     -- 건너뛴·실패한 까닭
    cost_usd    REAL NOT NULL DEFAULT 0,
    outcome     TEXT NOT NULL DEFAULT ''      -- sent | fixed | sent_unfixed | withheld
);
CREATE INDEX coherence_checks_at ON coherence_checks (at);
