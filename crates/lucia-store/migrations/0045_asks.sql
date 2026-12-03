-- 묻기(결정 0078 A3): 사람 없는 실행이 올린 확인 카드의 꼬리표(카드 예산, 같은 종류 열쇠)와 거절 기억.

-- 사람 없는 실행이 올린 확인 카드 하나(승인 요청 하나에 한 줄). 사람이 대화 중인 실행의 카드는 적지 않는다.
CREATE TABLE ask_cards (
    approval_id TEXT PRIMARY KEY,
    -- 틀의 항목 id(bounds::Item).
    item TEXT NOT NULL,
    -- "같은 종류"를 가리는 열쇠(대상의 이름·id·호스트, 없으면 항목 이름). 글 내용은 넣지 않는다.
    key TEXT NOT NULL,
    tool TEXT NOT NULL,
    -- 카드 예산을 세는 단위: 작업의 실행이면 작업 id, 아니면 실행 id.
    scope TEXT NOT NULL,
    run_id TEXT,
    -- 외부 글을 읽은 실행이 청했다.
    tainted INTEGER NOT NULL DEFAULT 0,
    -- 카드로 올린(하루 예산에 센) 때. 예산을 넘어 미룬 동안은 NULL.
    asked_at TEXT,
    -- 예산을 넘어 미룬 때(미룬 적이 없으면 NULL).
    deferred_at TEXT,
    -- 결과를 청한 작업에 이어서 알린 때(작업의 카드 기다림, 알리지 않았으면 NULL).
    reported_at TEXT
);
CREATE INDEX ask_cards_asked ON ask_cards (asked_at);
CREATE INDEX ask_cards_scope ON ask_cards (scope);
CREATE INDEX ask_cards_key ON ask_cards (item, key);

-- [안 됨]을 누른 것(거절 기억). 지워도 줄은 남는다(꿈의 평가 재료).
CREATE TABLE ask_refusals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    item TEXT NOT NULL,
    tool TEXT NOT NULL,
    key TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    run_id TEXT,
    card_id TEXT,
    cleared_at TEXT
);
CREATE INDEX ask_refusals_key ON ask_refusals (item, key, at);
