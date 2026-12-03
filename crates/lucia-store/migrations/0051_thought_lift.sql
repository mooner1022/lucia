-- 문지기 판정 때 문턱에 더해진 값(결정 0079 B4). 적용 순서는 lib.rs의 목록 순서다.
-- 빈손이 이어지면 문턱이 올라간다(ponder::wake_theta). 다시 계산이 그 판정의 실제 문턱을 쓰게 줄마다 남긴다.
-- 옛 줄과 문지기가 아닌 줄은 0이다.
ALTER TABLE thoughts ADD COLUMN lift REAL NOT NULL DEFAULT 0;
