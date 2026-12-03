-- 꿈의 모델 단계(결정 0079 B2): 되새김·통합. 일기의 새 칸, 기억의 꺼내 씀 기록, 통합의 연산 장부.

-- 꿈 일기: 그 밤의 실행 id들(JSON 배열, 밤의 비용과 밤 통째 되돌리기가 읽는다), 모델 단계가 미뤄져 기다리는 중인가,
-- 실제로 일한 시간(미룬 밤은 두 번의 합).
ALTER TABLE dreams ADD COLUMN runs TEXT NOT NULL DEFAULT '[]';
ALTER TABLE dreams ADD COLUMN pending INTEGER NOT NULL DEFAULT 0;
ALTER TABLE dreams ADD COLUMN duration_ms INTEGER NOT NULL DEFAULT 0;
-- 되돌리기 기준점: 그 밤의 꿈이 시작할 때의 기억(JSON: {슬러그: {rev, archived}}). B2 전의 밤은 비어 있다.
ALTER TABLE dreams ADD COLUMN checkpoint TEXT;

-- 기억: 생각 틱이 꺼내 쓴 때와 횟수(읽기 last_read_at·read_count와 따로 센다).
ALTER TABLE memories ADD COLUMN last_recalled_at TEXT;
ALTER TABLE memories ADD COLUMN recall_count INTEGER NOT NULL DEFAULT 0;

-- 통합의 연산 하나(B2-나가 쓴다).
CREATE TABLE dream_ops (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    night TEXT NOT NULL,
    at TEXT NOT NULL,
    run_id TEXT,
    -- merge | rewrite | split | archive | retitle | ask
    kind TEXT NOT NULL,
    -- 닿는 항목(JSON 배열).
    slugs TEXT NOT NULL DEFAULT '[]',
    -- 한 줄(무엇을 왜).
    summary TEXT NOT NULL DEFAULT '',
    -- 검증한 연산 그대로(보류한 것을 나중에 적용할 때 쓴다).
    payload TEXT NOT NULL DEFAULT '{}',
    -- applied | held | ask | discarded | undone | dismissed
    status TEXT NOT NULL,
    -- 보류·버림의 까닭.
    reason TEXT NOT NULL DEFAULT '',
    -- 되돌릴 자료(JSON: 항목별 단계).
    undo TEXT,
    -- 자율 장부 줄.
    action INTEGER,
    -- 사용자가 적용·버림·되돌림을 한 때.
    decided_at TEXT
);
CREATE INDEX dream_ops_by_night ON dream_ops (night);
