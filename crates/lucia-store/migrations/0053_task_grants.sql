-- 한 번에 묻기(결정 0078 A3 2절): 작업이 카드 한 장으로 청해 사용자가 [이 작업에만 허용]한 것.
-- 그 작업의 실행(자식 실행 포함)에서만 통하고, 작업이 끝나면 쓰이지 않는다(줄은 남는다).
CREATE TABLE task_grants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL,
    -- site(위임하지 않은 사이트 읽기) | item(틀의 항목: 묻기 → 하고 알림)
    kind TEXT NOT NULL CHECK (kind IN ('site', 'item')),
    -- site면 호스트(소문자), item이면 틀의 항목 id(bounds::Item).
    key TEXT NOT NULL,
    granted_at TEXT NOT NULL,
    -- 허용한 카드(승인 요청 id).
    approval_id TEXT,
    UNIQUE (task_id, kind, key)
);
CREATE INDEX task_grants_task ON task_grants (task_id);
