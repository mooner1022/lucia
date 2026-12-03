-- 맡은 구역(결정 0078 A4): 끝이 없는 목표. 적용 순서는 lib.rs의 목록 순서다.

-- 목표의 종류(goal: 끝이 있는 목표, zone: 맡은 구역)와 구역의 덮어쓰기(JSON {"<항목 id>":"<수준 id>"}).
-- 덮어쓰기는 그 구역 안의 실행에서만 틀을 넓힌다. 해석은 데몬(luciad::bounds::zones)이 한다.
ALTER TABLE goals ADD COLUMN kind TEXT NOT NULL DEFAULT 'goal' CHECK (kind IN ('goal', 'zone'));
ALTER TABLE goals ADD COLUMN overrides TEXT NOT NULL DEFAULT '{}';

-- 그 쓰기를 한 실행이 속한 목표·구역(없으면 NULL). 주간 통계와 자동 좁히기가 센다.
ALTER TABLE autonomy_actions ADD COLUMN goal TEXT;
CREATE INDEX autonomy_actions_goal ON autonomy_actions (goal, at);

-- 그 작업을 시작한 실행이 속한 목표·구역(없으면 NULL). 작업의 실행은 이것으로 구역 안이 된다.
ALTER TABLE tasks ADD COLUMN goal TEXT;
