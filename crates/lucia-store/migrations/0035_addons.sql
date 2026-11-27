-- 애드온(제안 docs/proposals/addons.md): 데몬이 설치하고 격리된 자식 프로세스로 띄우는 기능 묶음.
--
-- 애드온 하나(addons)에 설치한 판이 여럿(addon_versions) 있다. 판의 상태:
--   review   설치했지만 사용자가 관리 화면에서 확인하지 않았다(띄우지 않는다)
--   active   지금 쓰는 판(애드온마다 하나)
--   previous 바로 앞에 쓰던 판([이전 판으로])
--   retired  더 쓰지 않는 판(디렉터리는 데몬이 치운다)
-- 비밀 값은 여기에 두지 않는다(자격 증명 디렉터리, systemd-creds).
--
-- 주의: 이 마이그레이션은 2026-11-27 운영 저장소에 이미 적용됐다(배포 전 점검 명령이 예시 설정의 data_dir로 운영 저장소를
-- 열었다). 내용을 고치지 말고, 바꿀 것은 새 마이그레이션(0036 이후)으로 한다.
CREATE TABLE addons (
    id         TEXT PRIMARY KEY,
    enabled    INTEGER NOT NULL DEFAULT 0,
    settings   TEXT NOT NULL DEFAULT '{}',   -- 설정 칸의 값(JSON 객체)
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE addon_versions (
    addon_id     TEXT NOT NULL REFERENCES addons (id) ON DELETE CASCADE,
    version      TEXT NOT NULL,
    dir          TEXT NOT NULL,              -- 설치본 디렉터리(읽기 전용으로 복사한 것)
    hash         TEXT NOT NULL,              -- 설치본 파일들의 sha256
    manifest     TEXT NOT NULL,              -- 선언(addon.toml을 확인해 JSON으로 옮긴 것)
    status       TEXT NOT NULL CHECK (status IN ('review', 'active', 'previous', 'retired')),
    installed_at TEXT NOT NULL,
    reviewed_at  TEXT,
    PRIMARY KEY (addon_id, version)
);
CREATE UNIQUE INDEX addon_versions_one_active ON addon_versions (addon_id) WHERE status = 'active';

-- 도구마다 사용자가 확정한 등급. decl_hash가 지금 선언의 지문과 다르면(업데이트로 선언이 바뀌면) 확인 전으로 본다.
CREATE TABLE addon_tool_grades (
    addon_id   TEXT NOT NULL REFERENCES addons (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,                 -- <id>.<동작>
    decl_hash  TEXT NOT NULL,
    grade      TEXT NOT NULL CHECK (grade IN ('read', 'write', 'money', 'off')),
    unattended INTEGER NOT NULL DEFAULT 0,    -- 사람 없는 실행(브리핑·루틴·스크립트)에서도 부른다(읽기만)
    updated_at TEXT NOT NULL,
    PRIMARY KEY (addon_id, name)
);
