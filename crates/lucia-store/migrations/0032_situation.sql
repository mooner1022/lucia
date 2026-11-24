-- 상황판과 생각 로그(결정 0071). 상황판은 실행 사이에 이어지는 작업 기억이다(장기 기억과 따로).
-- 게시판 감시(0022 board_*)와 섞이지 않게 situation이라 부른다.
CREATE TABLE situation_items (
    id          TEXT PRIMARY KEY,           -- sit-xxxxxxxx
    kind        TEXT NOT NULL,              -- schedule | waiting | open_topic | concern | user_state
    summary     TEXT NOT NULL,
    source_kind TEXT NOT NULL,              -- conversation | run | calendar | signal | think | state
    source_ref  TEXT,                       -- 같은 출처 참조는 한 항목(일정 ID, 신호 ID 등)
    tainted     INTEGER NOT NULL DEFAULT 0, -- 외부 글에서 왔다
    links       TEXT NOT NULL DEFAULT '[]', -- JSON ["goal:…", "followup:…", "nudge:…", "item:…"]
    status      TEXT NOT NULL DEFAULT 'open', -- open | resolved | expired
    run_id      TEXT,                       -- 쓴 실행
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    expires_at  TEXT,
    starts_at   TEXT,                       -- 일정의 시작·끝
    ends_at     TEXT,
    review_at   TEXT,                       -- concern의 재평가 시각
    score       REAL                        -- concern의 마지막 점수
);
CREATE UNIQUE INDEX situation_items_source ON situation_items (source_kind, source_ref)
    WHERE source_ref IS NOT NULL;
CREATE INDEX situation_items_status ON situation_items (status, kind);

-- 바뀐 것(생각 틱의 board_diff). 일련번호로 "지난 틱 이후"를 가린다.
CREATE TABLE situation_changes (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id TEXT NOT NULL,
    change  TEXT NOT NULL,                  -- add | update | resolve | expire
    at      TEXT NOT NULL
);
CREATE INDEX situation_changes_item ON situation_changes (item_id);

-- 생각 로그: 모델을 부른 틱마다 한 줄.
CREATE TABLE thoughts (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    at              TEXT NOT NULL,
    mode            TEXT NOT NULL,          -- shadow | live
    reasons         TEXT NOT NULL,          -- JSON [발동 이유 글]
    diff            TEXT NOT NULL,          -- 입력 diff 요약
    user_state      TEXT NOT NULL,
    candidates      TEXT NOT NULL,          -- JSON [{text, stimulus[], scores{}, why{}, rank, action}]
    decision        TEXT NOT NULL,          -- say | do | hold | silent
    decision_reason TEXT NOT NULL,
    level           TEXT,                   -- urgent | normal | low (말하기·하기)
    deliver         TEXT,                   -- 보냈을(보낸) 때: now | when_available | briefing
    score           REAL,                   -- 순위 1위의 최종 점수
    bonus           REAL NOT NULL DEFAULT 0,-- 그때의 경과 가산
    stimulus        TEXT NOT NULL DEFAULT '[]', -- JSON 순위 1위의 계기
    items           TEXT NOT NULL DEFAULT '[]', -- JSON 이 생각의 입력·결과가 된 상황판 항목
    calls           INTEGER NOT NULL DEFAULT 0,
    cost_usd        REAL NOT NULL DEFAULT 0,
    label           TEXT,                   -- should_say | should_not | ok
    labeled_at      TEXT
);
CREATE INDEX thoughts_at ON thoughts (at);
