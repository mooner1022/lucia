-- 꿈의 제안과 스킬 돌보기(결정 0079 B3-나). 적용 순서는 lib.rs의 목록 순서다.

-- 제안: 꿈이 스스로 고칠 수 없는 것을 사용자에게 묻는다. [진행]은 payload에 고정한 대상 하나에 데몬의 정해진 코드가 한다.
CREATE TABLE dream_suggestions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- 만든 밤(YYYY-MM-DD, 데몬 시간대).
    night TEXT NOT NULL,
    -- mute_sender | drop_rule | revoke_grant | stalled_goal | stop_routine | stop_watch | skill_merge | structure | widen_bounds
    kind TEXT NOT NULL,
    -- 같은 것을 다시 내지 않는 열쇠(열려 있거나 최근 30일에 정해졌으면 다시 만들지 않는다).
    key TEXT NOT NULL,
    -- 한 줄.
    title TEXT NOT NULL,
    -- 글(600자까지).
    detail TEXT NOT NULL DEFAULT '',
    -- 진행할 때 쓸 고정된 자료(JSON).
    payload TEXT NOT NULL DEFAULT '{}',
    -- open | done | skipped | expired
    status TEXT NOT NULL DEFAULT 'open',
    -- 만든 평가 실행(코드가 만들었으면 NULL).
    run_id TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    -- admin(관리 화면) | card(아침 묶음 카드) | daemon(기한)
    decided_by TEXT,
    -- 결과 글("이미 달라져 하지 않았다" 등).
    outcome_note TEXT NOT NULL DEFAULT ''
);
CREATE INDEX dream_suggestions_by_status ON dream_suggestions (status, created_at);
CREATE INDEX dream_suggestions_by_key ON dream_suggestions (key);
CREATE INDEX dream_suggestions_by_night ON dream_suggestions (night);

-- 스킬 돌보기: 실패 수(스킬을 읽은 작업이 [아직]이나 실패로 끝난 횟수)와 오래됨일 때 읽으려다 막힌 기록.
ALTER TABLE skills ADD COLUMN failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE skills ADD COLUMN blocked_reads INTEGER NOT NULL DEFAULT 0;
ALTER TABLE skills ADD COLUMN last_blocked_at TEXT;
-- 이 사용을 실패로 셌다(같은 작업의 같은 스킬은 한 번만).
ALTER TABLE skill_uses ADD COLUMN failed_at TEXT;

-- 반응 규칙이 마지막으로 맞은 때(1년 동안 맞지 않은 규칙의 지우기 제안이 읽는다).
ALTER TABLE notice_rules ADD COLUMN last_matched_at TEXT;
