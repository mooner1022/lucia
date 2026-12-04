-- 멀티 에이전트(결정 0077) 단계 1: 에이전트 등록부.
-- lucia 줄은 주 에이전트다. 이름·그림·캐릭터·모델·샌드박스는 지금의 설정(profile.*, 주 모델, 상주 샌드박스)을
-- 그대로 가리키므로 여기에 옮기지 않는다(name·avatar·model은 빈 값).
CREATE TABLE agents (
    id               TEXT PRIMARY KEY,   -- 소문자·숫자·붙임표 2~24자. 만든 뒤 바꾸지 않는다. 'lucia'는 예약
    name             TEXT NOT NULL,      -- 보이는 이름(lucia 줄은 빈 글: profile.name 설정을 쓴다)
    rank             TEXT NOT NULL CHECK (rank IN ('main', 'superior', 'subordinate')),
    intro            TEXT NOT NULL DEFAULT '{}',  -- 소개서(JSON: one_line, specialty, strengths, weaknesses, brief_hints)
    harness          TEXT NOT NULL DEFAULT 'claude-code',
    model            TEXT,               -- 비면 하네스 기본(lucia: 주 모델)
    effort           TEXT,
    auth             TEXT NOT NULL DEFAULT 'subscription' CHECK (auth IN ('subscription', 'key')),
    isolation        TEXT NOT NULL DEFAULT 'shared' CHECK (isolation IN ('own', 'shared')),
    memory_mib       INTEGER,            -- 자기 샌드박스의 메모리 상한
    tools            TEXT NOT NULL DEFAULT '[]',  -- 연 도구 갈래 이름(JSON 배열). 보고·진행은 늘 열린다
    max_grade        TEXT NOT NULL DEFAULT 'read',
    data_boundary    TEXT NOT NULL DEFAULT 'ask' CHECK (data_boundary IN ('ask', 'allow', 'block')),
    room_budget_usd  REAL,
    run_timeout_secs INTEGER,
    daily_budget_usd REAL,
    avatar           TEXT,               -- 프로필 그림(JSON). lucia 줄은 비움(profile.avatar 설정)
    status           TEXT NOT NULL DEFAULT 'off' CHECK (status IN ('on', 'off', 'attention')),
    status_reason    TEXT NOT NULL DEFAULT '',
    harness_version  TEXT,
    sandbox          TEXT,               -- 자기 샌드박스 이름(만들었으면)
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    deleted_at       TEXT                -- 지운 에이전트. 기록(방·원장)은 남는다
);
-- 보이는 이름은 지우지 않은 에이전트끼리만 겹치지 않는다(지운 이름은 다시 쓸 수 있다).
CREATE UNIQUE INDEX agents_live_name ON agents (name) WHERE deleted_at IS NULL AND name <> '';

-- lucia 줄. 최대 등급은 제한하지 않는다(주 에이전트의 등급은 지금의 권한 체계가 정한다).
INSERT INTO agents (id, name, rank, intro, harness, model, effort, auth, isolation, tools, max_grade,
                    data_boundary, status, status_reason, created_at, updated_at)
VALUES ('lucia', '', 'main', '{}', 'claude-code', NULL, NULL, 'subscription', 'shared', '[]',
        'external_write', 'allow', 'on', '', '2026-12-04T00:00:00.000Z', '2026-12-04T00:00:00.000Z');

-- 기록은 누가 한 일인지 남긴다. 기존 줄은 모두 lucia다.
ALTER TABLE sessions ADD COLUMN agent TEXT NOT NULL DEFAULT 'lucia';
ALTER TABLE ledger ADD COLUMN agent TEXT NOT NULL DEFAULT 'lucia';
ALTER TABLE episodes ADD COLUMN agent TEXT NOT NULL DEFAULT 'lucia';
ALTER TABLE character_revisions ADD COLUMN agent TEXT NOT NULL DEFAULT 'lucia';
-- 작업의 맡은 이(계획서 4.8).
ALTER TABLE tasks ADD COLUMN agent TEXT NOT NULL DEFAULT 'lucia';

-- 에이전트별 하루 예산을 세는 데 쓴다.
CREATE INDEX ledger_agent ON ledger (agent, started_at);
CREATE INDEX character_revisions_agent ON character_revisions (agent, id);
