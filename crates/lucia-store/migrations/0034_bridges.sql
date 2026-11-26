-- 메신저 브리지(결정 0072): clients.role에 'bridge'를 더하고, 열 platform(대화 ID의 앞머리)과
-- owner_sender(그 메신저에서 소유자를 가리키는 보낸 사람 ID)를 더한다.
--
-- SQLite는 CHECK를 고칠 수 없어 표를 다시 만든다. 마이그레이션은 외래 키가 켜진 트랜잭션 안에서 돌고(이 안에서는
-- 끌 수 없다) app_outbox가 clients를 가리키므로, 순서가 중요하다: 상자를 임시 표로 옮겨 지우고 → clients를 바꾸고
-- → 상자를 원래 모양 그대로 다시 만들어 되돌린다.
CREATE TEMP TABLE app_outbox_keep AS SELECT client_id, seq, kind, frame, created_at FROM app_outbox;
DROP TABLE app_outbox;

CREATE TABLE clients_new (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    role          TEXT NOT NULL CHECK (role IN ('app', 'device', 'bridge')),
    token_hash    TEXT NOT NULL UNIQUE,
    created_at    TEXT NOT NULL,
    last_seen_at  TEXT,
    revoked_at    TEXT,
    scopes        TEXT NOT NULL DEFAULT '[]',
    push_token    TEXT,
    push_platform TEXT,
    push_at       TEXT,
    acked_seq     INTEGER NOT NULL DEFAULT 0,
    out_seq       INTEGER NOT NULL DEFAULT 0,
    platform      TEXT,   -- 브리지의 플랫폼 이름(대화 ID의 앞머리, 예: kakao)
    owner_sender  TEXT    -- 브리지에서 소유자를 가리키는 보낸 사람 ID(비어 있으면 아무 말도 받지 않는다)
);
INSERT INTO clients_new (id, name, role, token_hash, created_at, last_seen_at, revoked_at,
                         scopes, push_token, push_platform, push_at, acked_seq, out_seq)
    SELECT id, name, role, token_hash, created_at, last_seen_at, revoked_at,
           scopes, push_token, push_platform, push_at, acked_seq, out_seq
    FROM clients;
DROP TABLE clients;
ALTER TABLE clients_new RENAME TO clients;

-- 취소하지 않은 브리지의 플랫폼 이름은 하나뿐이다(대화 ID의 앞머리가 겹치면 안 된다).
CREATE UNIQUE INDEX clients_active_bridge_platform
    ON clients (platform) WHERE role = 'bridge' AND revoked_at IS NULL;

CREATE TABLE app_outbox (
    client_id  TEXT NOT NULL REFERENCES clients (id),
    seq        INTEGER NOT NULL,                 -- 클라이언트마다 1부터
    kind       TEXT NOT NULL,                    -- text | note | files | card | card_closed | send | ...
    frame      TEXT NOT NULL,                    -- 클라이언트에 보낸 프레임(JSON, seq 포함)
    created_at TEXT NOT NULL,
    PRIMARY KEY (client_id, seq)
);
-- 주인 없는 상자 줄은 어느 클라이언트도 다시 받을 수 없는 찌꺼기라 옮기지 않는다(옮기면 외래 키 때문에 이 마이그레이션이 멈춘다).
INSERT INTO app_outbox (client_id, seq, kind, frame, created_at)
    SELECT client_id, seq, kind, frame, created_at FROM app_outbox_keep
    WHERE client_id IN (SELECT id FROM clients);
DROP TABLE app_outbox_keep;
