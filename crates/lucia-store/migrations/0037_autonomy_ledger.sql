-- 자율 장부(결정 0078): 사람 없는 실행이 묻지 않고 한 쓰기를 적는다. 되돌릴 자료(undo)를 함께 둔다.
-- 활동 기록(activity)은 모든 사건의 기록이고, 이 표는 "묻지 않고 한 쓰기"만 모아 되돌리기를 붙이려는 것이다.
CREATE TABLE autonomy_actions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    -- 그 일을 한 실행과, 작업 세션이면 그 작업.
    run_id TEXT,
    task_id TEXT,
    tool TEXT NOT NULL,
    -- 틀의 항목 id(예: memory_topic), 동작의 성질, 그때 적용된 수준.
    item TEXT NOT NULL,
    nature TEXT NOT NULL,
    level TEXT NOT NULL,
    summary TEXT NOT NULL,
    -- 계기: 무엇이 이 실행을 돌렸나(후속 조치, 루틴, 목표, 브리핑 등).
    cause TEXT NOT NULL DEFAULT '',
    -- 되돌릴 자료(JSON). NULL이면 되돌릴 수단이 없다.
    undo TEXT,
    undone_at TEXT,
    undone_by TEXT
);
CREATE INDEX autonomy_actions_at ON autonomy_actions (at);
CREATE INDEX autonomy_actions_item ON autonomy_actions (item, undone_at);
