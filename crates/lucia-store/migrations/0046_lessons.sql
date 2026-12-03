-- 꿈의 자기 평가와 교훈(결정 0079 B3). 0044·0045는 다른 갈래의 번호다(적용 순서는 lib.rs의 목록 순서).

-- 꿈 일기: 되새김이 대화에서 읽은 정정(JSON 목록: 한 줄씩). 평가 단계의 입력이다.
ALTER TABLE dreams ADD COLUMN corrections TEXT NOT NULL DEFAULT '[]';

-- 교훈: Lucia가 지난 일에서 스스로 얻은 일하는 요령(꿈의 평가가 쓰고, 사용자가 관리 화면에서 고친다).
CREATE TABLE lessons (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- 200자까지.
    text TEXT NOT NULL,
    -- 범위(JSON: {"runs": [...], "words": [...]}). 비면 모든 실행·늘.
    scope TEXT NOT NULL DEFAULT '{"runs":[],"words":[]}',
    -- hypothesis | applied | firm | retired
    status TEXT NOT NULL,
    -- dream | user
    origin TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    -- 사용자가 고쳤다(그 뒤로 꿈이 고치거나 내리지 못한다).
    user_edited INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    -- 근거가 마지막으로 더해진 때(가설의 기한과 굳히기가 읽는다). 적용이 된 때는 applied_at.
    supported_at TEXT NOT NULL,
    applied_at TEXT,
    retired_at TEXT,
    retire_reason TEXT NOT NULL DEFAULT '',
    negative_count INTEGER NOT NULL DEFAULT 0,
    shown_count INTEGER NOT NULL DEFAULT 0,
    last_shown_at TEXT,
    -- 근거(JSON 목록: {night, kind, weight, text}).
    evidence TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX lessons_by_status ON lessons (status);

-- 교훈의 판(되돌리기와 화면의 이력). before는 바뀌기 전의 줄(JSON, 더하기는 NULL): 밤 되돌리기가 이리로 돌아간다.
CREATE TABLE lesson_revisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lesson_id INTEGER NOT NULL,
    at TEXT NOT NULL,
    -- dream | user | daemon
    author TEXT NOT NULL,
    run_id TEXT,
    night TEXT,
    -- add | revise | retire | restore | support | contradict | pin | unpin | firm | apply
    action TEXT NOT NULL,
    text TEXT NOT NULL,
    status TEXT NOT NULL,
    scope TEXT NOT NULL,
    before TEXT
);
CREATE INDEX lesson_revisions_by_lesson ON lesson_revisions (lesson_id, id);
CREATE INDEX lesson_revisions_by_night ON lesson_revisions (night);
