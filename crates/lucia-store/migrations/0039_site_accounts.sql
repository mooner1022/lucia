-- 로그인 계정과 로그인 영역(결정 0080).
--
-- 지금까지 저장된 로그인은 설정 표의 `browser.site.<호스트>.username|login_url`과 자격 증명 파일이었다.
-- 데몬이 처음 뜰 때 그것을 이 표로 옮긴다(자격 증명 이름은 Rust가 계산하므로 여기서 옮기지 않는다).
CREATE TABLE site_accounts (
    id            TEXT PRIMARY KEY,
    -- 로그인 프로필: 내장 사이트의 ID, 또는 로그인 페이지의 호스트.
    site          TEXT NOT NULL,
    -- 사람이 붙인 이름표("학교", "부계정"). 비면 사이트 이름으로 부른다.
    label         TEXT NOT NULL DEFAULT '',
    -- 일반 프로필의 로그인 페이지 주소(내장 사이트는 NULL).
    login_url     TEXT,
    -- 저장한 아이디. NULL이면 저장한 로그인이 없다(비밀번호는 자격 증명 파일에만 있다).
    username      TEXT,
    -- 자격 증명 이름(`<credentials_dir>/<이름>.cred`).
    credential    TEXT NOT NULL,
    -- 사용자가 확인한 영역 호스트(JSON 배열). 로그인 호스트와 같은 등록 도메인의 호스트는 적지 않아도 영역이다.
    realm         TEXT NOT NULL DEFAULT '[]',
    -- "로그인됨" 표지: 로그인하면 생기는 쿠키의 이름(값은 저장하지 않는다).
    marker_cookie TEXT,
    state         TEXT NOT NULL DEFAULT 'unknown'
                  CHECK (state IN ('unknown', 'ok', 'expired', 'needs_human')),
    state_note    TEXT NOT NULL DEFAULT '',
    state_at      TEXT,
    last_login_at TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);
