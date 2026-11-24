-- Code mode 프로그램 기록(결정 0070). 프로그램 본문, 내부 호출(도구·인자·권한 판단·결과 크기·시간), 최종 값을
-- 부른 실행에 이어서 남긴다. 본문과 값은 가려서 넣는다. 30일 지난 것은 지운다.
CREATE TABLE repl_programs (
    id          TEXT PRIMARY KEY,          -- prog-xxxxxxxx
    run_id      TEXT NOT NULL,             -- 부른 대화 실행
    started_at  TEXT NOT NULL,
    finished_at TEXT,
    status      TEXT NOT NULL,             -- running | done | error | timeout | aborted
    background  INTEGER NOT NULL DEFAULT 0,
    code        TEXT NOT NULL,
    calls       TEXT NOT NULL DEFAULT '[]', -- JSON [{seq, tool, arg, decision, why?, ok, result, ms}]
    value       TEXT,                      -- 모델에게 간 최종 값(상한까지)
    value_chars INTEGER,                   -- 잘리기 전 최종 값의 글자 수
    error       TEXT,
    duration_ms INTEGER,
    hardening   TEXT                       -- 실행기가 스스로를 묶은 결과(JSON)
);
CREATE INDEX repl_programs_run ON repl_programs (run_id);
CREATE INDEX repl_programs_started ON repl_programs (started_at);
