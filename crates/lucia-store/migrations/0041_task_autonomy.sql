-- 스스로 만든 작업(결정 0078 A2-다): 사람 없는 실행(과 대화 중의 Lucia)이 만든 "조용한 작업"의 계기와 외부 글 출처.
-- 작업 표는 결정 0014 그대로 쓰고(시작한 이 initiator = autonomous), 칸 둘만 더한다.
ALTER TABLE tasks ADD COLUMN cause TEXT NOT NULL DEFAULT '';        -- 계기: 무엇 때문에 만들었나(200자)
ALTER TABLE tasks ADD COLUMN tainted INTEGER NOT NULL DEFAULT 0;    -- 외부 글을 읽은 실행이 만들었거나, 그 작업의 실행이 외부 글에 닿았다(결정 0011)
CREATE INDEX tasks_by_initiator ON tasks (initiator, created_at);
