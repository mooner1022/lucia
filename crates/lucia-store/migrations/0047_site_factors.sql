-- 로그인 계정의 2단계 수단(결정 0080, C2-나).
--
-- - factors: 코드 단계가 나오면 차례로 해 볼 수단(JSON 배열, 값은 "totp"·"mail"). 비면 카드만이다.
--   카드(사람이 넣는 코드)는 늘 맨 끝에 있는 것으로 친다(사람이 대화 중인 길에서만).
-- - mail_sender: 메일 수단이 코드를 찾을 발신자(주소 `a@b.c`나 도메인 `@b.c`). 비면 메일 수단은 건너뛴다.
-- TOTP 비밀은 여기 없다: 계정의 자격 증명 이름에 `-totp`를 붙인 자격 증명(systemd-creds)에만 있다.
ALTER TABLE site_accounts ADD COLUMN factors TEXT NOT NULL DEFAULT '[]';
ALTER TABLE site_accounts ADD COLUMN mail_sender TEXT NOT NULL DEFAULT '';
