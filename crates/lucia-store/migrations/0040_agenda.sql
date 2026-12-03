-- 의제(결정 0078 A2-나): Lucia가 하려는 것의 목록. 상황판이 "세상과 사용자의 지금"이라면 의제는 "내가 하려는 것"이다.
-- 어느 실행에서든 읽고 쓰고(도구 agenda_*), 사용자는 관리 화면 "자율"에서 보고 넣고 접고 순서를 바꾼다.
CREATE TABLE agenda_items (
    id         TEXT PRIMARY KEY,                -- ag-xxxxxxxx
    title      TEXT NOT NULL,                   -- 하려는 일(120자)
    why        TEXT NOT NULL DEFAULT '',        -- 까닭(300자)
    next_step  TEXT NOT NULL DEFAULT '',        -- 다음 걸음(300자)
    status     TEXT NOT NULL
               CHECK (status IN ('planned', 'doing', 'waiting', 'done', 'dropped')),
    review_at  TEXT,                            -- 다시 볼 때(UTC)
    wake       TEXT NOT NULL DEFAULT '[]',      -- 깨울 조건(JSON 배열, 지켜보는 코드는 다음 조각)
    links      TEXT NOT NULL DEFAULT '[]',      -- 이어진 것(JSON ["task:…", "goal:…", "item:sit-…", …])
    note       TEXT NOT NULL DEFAULT '',        -- 생각 메모(600자)
    position   INTEGER NOT NULL,                -- 순서(작을수록 위)
    origin     TEXT NOT NULL,                   -- lucia | user
    tainted    INTEGER NOT NULL DEFAULT 0,      -- 외부 글을 읽은 실행이 썼다
    run_id     TEXT,                            -- 쓴 실행
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    closed_at  TEXT                             -- 끝·접음으로 닫은 때
);
CREATE INDEX agenda_items_status ON agenda_items (status, position);
