-- 세션 지키기(결정 0080 C3): 계정마다 세션 쿠키 수명, 갈무리한 쿠키의 기록, 밤의 로그인 점검 결과.
--
-- 쿠키의 값도 이름도 여기 없다(갈무리한 쿠키는 호스트의 자격 증명 파일에만 있다). 개수와 때만 적는다.
-- 계정 표(site_accounts)와 따로 둔다: 계정을 잊으면 데몬이 이 줄도 지운다.
CREATE TABLE site_sessions (
    account       TEXT PRIMARY KEY,
    -- 브라우저를 닫을 때 이 계정 영역의 세션 쿠키에 붙이는 기한(날 수). NULL이면 기본값.
    keep_days     INTEGER CHECK (keep_days IS NULL OR keep_days BETWEEN 1 AND 90),
    -- 마지막 갈무리(없으면 NULL)와 그때의 쿠키 수.
    stashed_at    TEXT,
    stash_count   INTEGER NOT NULL DEFAULT 0,
    -- 마지막으로 되살린 때와 되살린 쿠키 수.
    restored_at   TEXT,
    restore_count INTEGER NOT NULL DEFAULT 0,
    -- 밤의 로그인 점검: 마지막으로 본 때와 결과.
    checked_at    TEXT,
    check_result  TEXT NOT NULL DEFAULT ''
                  CHECK (check_result IN ('', 'alive', 'relogin', 'expired', 'needs_human', 'rejected', 'failed', 'skipped')),
    check_note    TEXT NOT NULL DEFAULT '',
    updated_at    TEXT NOT NULL
);
