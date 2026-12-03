-- 로그인 레시피(결정 0080 C2): 계정마다 사용자가 확인한 로그인 길(단계의 JSON). 비밀은 없다.
-- 승인 전의 초안은 여기 두지 않는다(승인 카드의 payload에만 있다). 계정을 지우면 함께 지운다.
CREATE TABLE login_recipes (
    account_id TEXT PRIMARY KEY REFERENCES site_accounts(id) ON DELETE CASCADE,
    steps TEXT NOT NULL,
    hash TEXT NOT NULL,
    -- approved | needs_check(재생이 두 번 이어 실패해 재생하지 않는다)
    state TEXT NOT NULL DEFAULT 'approved',
    -- lucia(Lucia가 짜고 사용자가 확인) | builtin(내장 사이트)
    source TEXT NOT NULL,
    approved_at TEXT NOT NULL,
    fail_count INTEGER NOT NULL DEFAULT 0,
    last_ok_at TEXT,
    last_fail_at TEXT,
    last_fail_note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
