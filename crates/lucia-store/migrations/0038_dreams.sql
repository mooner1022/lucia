-- 꿈(결정 0079): 밤의 정리. 밤마다 한 줄의 일기를 남긴다.
CREATE TABLE dreams (
    -- 그 밤의 날짜(데몬 시간대, YYYY-MM-DD). 하룻밤에 한 번만 돈다.
    night TEXT PRIMARY KEY,
    started_at TEXT NOT NULL,
    finished_at TEXT,
    -- 단계별 결과(JSON: 단계 이름 → {ok, text}).
    stages TEXT NOT NULL DEFAULT '{}',
    -- 청소가 지운 줄 수(JSON: 표 → 수).
    removed TEXT NOT NULL DEFAULT '{}',
    -- 돌아볼 것(JSON 목록: {kind, id, text}). 지우지 않고 자기 평가의 입력으로 넘긴다.
    review TEXT NOT NULL DEFAULT '[]',
    cost_usd REAL NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT ''
);

-- 기억의 사용 기록: 마지막으로 읽은 때와 읽은 횟수(memory_read). 색인에 실리는 것은 세지 않는다.
ALTER TABLE memories ADD COLUMN last_read_at TEXT;
ALTER TABLE memories ADD COLUMN read_count INTEGER NOT NULL DEFAULT 0;

-- 보관함: 색인에서 빠지고, 검색에는 "(보관)"으로 나오며, 읽어서 되살릴 수 있다. 사람 없는 실행은 지우는 대신 보관한다.
ALTER TABLE memories ADD COLUMN archived_at TEXT;
