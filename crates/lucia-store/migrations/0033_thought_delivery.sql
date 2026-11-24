-- 생각 틱의 실제 전달(결정 0071 `live`, 플래그로 꺼 둔다). 그림자 모드의 생각은 delivery가 비어 있다.
ALTER TABLE thoughts ADD COLUMN delivery TEXT;      -- pending | briefing | sent | quiet | briefed | dropped | failed | done
ALTER TABLE thoughts ADD COLUMN delivered_at TEXT;
ALTER TABLE thoughts ADD COLUMN delivery_note TEXT; -- 보낸 글·하기의 결과 요약·버린 까닭
CREATE INDEX thoughts_delivery ON thoughts (delivery);
