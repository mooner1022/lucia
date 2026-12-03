-- 애드온 도구의 자율 실행(결정 0075): 사용자가 관리 화면에서 켠 쓰기·돈 도구는 카드 없이 애드온의 한도 안에서 실행한다.
-- 선언에 self_limited가 있는 도구만 켤 수 있다. 선언이 바뀌면(지문) 등급과 함께 확인 전으로 돌아간다.
ALTER TABLE addon_tool_grades ADD COLUMN autonomous INTEGER NOT NULL DEFAULT 0;
