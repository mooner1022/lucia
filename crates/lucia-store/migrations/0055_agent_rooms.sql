-- 멀티 에이전트(결정 0077) 단계 3: 대화방과 말(계획서 4.8~4.12).
-- 방 하나는 Lucia와 다른 에이전트 하나가 일 하나(맡긴 일 · 묻기)를 두고 주고받는 자리다. 사용자는 관리 화면에서 들여다본다.
CREATE TABLE agent_rooms (
    id            TEXT PRIMARY KEY,   -- 'r' + 8자
    agent         TEXT NOT NULL,      -- 상대 에이전트 id
    kind          TEXT NOT NULL CHECK (kind IN ('assign', 'ask')),
    -- 누가 시작했나: 사람이 대화 중 · 사람이 맡긴 작업 · 스스로
    root          TEXT NOT NULL CHECK (root IN ('human_chat', 'human_task', 'self')),
    origin_run    TEXT,               -- 방을 연 Lucia의 실행
    origin        TEXT NOT NULL,      -- 결과로 Lucia를 깨울 곳: resident | task:<id> | ponder
    conversation  TEXT,               -- 결과를 전할 대화(상주에서 열었으면)
    task_id       TEXT,               -- 맡긴 일의 작업 레코드
    title         TEXT NOT NULL,
    session_id    TEXT,               -- 상대 에이전트의 세션(이어 쓴다)
    cost_usd      REAL NOT NULL DEFAULT 0,
    turns         INTEGER NOT NULL DEFAULT 0,   -- 상대 에이전트의 차례 수(실행 id의 번호이기도 하다)
    budget_usd    REAL NOT NULL,
    status        TEXT NOT NULL DEFAULT 'queued'
                  CHECK (status IN ('queued', 'running', 'waiting_lucia', 'done', 'failed', 'cancelled', 'expired')),
    status_note   TEXT NOT NULL DEFAULT '',
    tainted       INTEGER NOT NULL DEFAULT 0,   -- 외부 글에 닿은 실행이 연 방(결정 0011·0028)
    participation TEXT NOT NULL DEFAULT 'watching',  -- 사용자의 참여(단계 5)
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    closed_at     TEXT
);
CREATE INDEX agent_rooms_status ON agent_rooms (status, updated_at);
CREATE INDEX agent_rooms_agent ON agent_rooms (agent, status);

CREATE TABLE agent_messages (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    room      TEXT NOT NULL REFERENCES agent_rooms (id),
    at        TEXT NOT NULL,
    sender    TEXT NOT NULL,          -- 에이전트 id | user | daemon
    recipient TEXT,                   -- 없으면 방 전체
    kind      TEXT NOT NULL CHECK (kind IN ('instruction', 'request', 'message', 'question', 'progress',
                                            'report', 'advice', 'user', 'notice')),
    body      TEXT NOT NULL,          -- 데몬이 가린 뒤 넣는다. 8KB까지
    files     TEXT NOT NULL DEFAULT '[]',
    run_id    TEXT,                   -- 이 말을 만든 실행
    external  INTEGER NOT NULL DEFAULT 0,
    woke_at   TEXT                    -- 이 말로 Lucia를 깨운 때(하루 깨우기 한도를 센다)
);
CREATE INDEX agent_messages_room ON agent_messages (room, id);
CREATE INDEX agent_messages_woke ON agent_messages (woke_at) WHERE woke_at IS NOT NULL;
