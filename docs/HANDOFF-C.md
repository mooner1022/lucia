# C 갈래 인계(로그인: C2 → C3 → C4)

> **2026-12-03 13:45 — 지금 다른 계정이 맡을 수 있는 것은 C3(세션 지키기)이다. C2는 건드리지 않는다.** C2는 세션 2(이 계정)가 13:16에 직접 시작했다: 구현 에이전트 둘이 사본 `lucia-wt/c`(C2-가 레시피, 0044)와 `lucia-wt/c2n`(C2-나 2단계 수단, 0051)에서 돌고 있다(설계서는 `docs/HANDOFF.md` 2-15). C3은 바로 아래 "C3을 맡을 때"를 따른다. 아래의 "어디서 일하나"·"호스트 자원"·"넘기는 법"은 그대로 맞되, **사본 경로는 `lucia-wt/c3`, 마이그레이션은 0047**로 읽는다. "C2의 코드 지도"는 C2의 것이라 참고만 한다.

## C3을 맡을 때(세션 2가 씀, 2026-12-03 13:45)

**무엇을**: 계획서 6.10과 7장 C3 — 쿠키 갈무리와 되살리기, 세션 쿠키 수명의 계정별 설정, 밤의 로그인 점검. 단계 0의 PR5(갈무리한 쿠키를 되살렸을 때 세션이 사는가)도 여기서 본다. 결정은 `docs/decisions/0080-login-accounts-and-realms.md`에 "C3" 절로 이어 적을 글을 **이 파일에** 적어 둔다(0080 자체는 세션 2가 C2와 함께 고친다: 두 곳에서 고치면 덮어쓴다).

**왜 지금**: C 갈래가 가장 긴 줄이다(C2 → C3 → C4). C3이 C2와 나란히 가면 C4를 셋째 물결(A4·B4)과 함께 할 수 있다.

**어디서**: 사본 `/home/mooner/RemoteProjects/lucia-wt/c3`(13:44에 만듦. 기준 커밋 `578689ccaca82a6444b0c4f74f9b8323235c115c` = B2 배포본. **C2의 변경은 들어 있지 않다**). 마이그레이션 **0047**(0044~0046은 다른 갈래 것이라 이 사본에 없다. 건너뛴 채로 두고 번호를 바꾸지 않는다. 적용 순서는 `lucia-store/src/lib.rs`의 목록 순서다).

**C2와 부딪히지 않게**(나중에 세션 2가 3방향으로 합친다):
- C2 에이전트들이 지금 고치는 파일: `browser/logins.rs`, `browser/sandbox.rs`(레시피 실행기를 더한다), `browser/mod.rs`(`Browser` 트레이트에 메서드를 더하고 `LoginResult`에 `RecipeFailed` 갈래를 더한다), `browser/sites.rs`, `admin/logins.rs`, `web/admin/src/pages/Logins.svelte`, `lucia-store/src/site_accounts.rs`, `totp.rs`, `lucia-precheck/src/google/assist.rs`, `approvals.rs`·`approvals/kinds.rs`(새 카드 종류 `login_recipe`), `mcp.rs`·`tools.rs`(새 도구 `login_recipe`), `browser/devcheck.rs`(새 분기 `recipe`, `otp`).
- 그래서 C3의 로직은 **새 파일**에 둔다(예: `browser/stash.rs`, 저장소는 `lucia-store/src/`의 새 파일). 위 파일들에는 호출 한두 줄과 새 함수만 더하고, 있는 줄을 옮기거나 다시 정렬하지 않는다. `Logins.svelte`와 `admin/logins.rs`에는 자기 구역만 더한다.
- 꿈의 단계(`dream.rs`의 `STAGES`, `engine/dream.rs`)는 B3 에이전트가 지금 고친다(평가 단계). **밤의 로그인 점검을 꿈의 새 단계로 넣지 않는다**: 계획서대로 "꿈 5단계가 없으면 유휴 준비에 붙인다"(`engine/continuity.rs`의 `idle_prep`). 꿈으로 옮기는 것은 B4다. 사람이 필요한 로그인의 "아침 묶음 카드"도 B3-나가 만들 장치라 지금은 계정 상태와 관리 화면에만 남긴다.

**바뀌지 않는 것**: 쿠키는 비밀이다. 값은 모델·로그·활동 기록·저장소(SQLite)·시험 자료 어디에도 두지 않고 `SecretStore`(`systemd-creds`)에만 둔다. 계정의 로그인 영역 안의 쿠키만 갈무리하고 되살린다. sbx 정책은 건드리지 않는다. `lucia-browser`(운영)는 건드리지 않는다.

**호스트 자원(13:35 기준으로 빠듯하다: 스왑이 다 찼고 빌드 때 남는 메모리가 3 GB)**:
- cargo: `cd <사본> && CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 flock ~/.cache/lucia-cargo.lock cargo …`. 한 번에 하나만(다섯 에이전트가 같은 자물쇠 뒤에 선다. 기다림이 10분을 넘을 수 있으니 출력을 파일로 보내고 기다린다. 두 번째 cargo를 띄우지 않는다).
- npm: `flock ~/.cache/lucia-npm.lock npm test -- --maxWorkers=2`, `npm run check`·`npm run build`도 같은 자물쇠로. e2e(`web/admin/e2e/run.sh`)는 돌리지 않는다(세션 2가 합친 뒤 돌린다).
- 브라우저 점검: `flock ~/.cache/lucia-browser-dev.lock` 안에서만(C2 에이전트 둘과 `lucia-browser-dev`를 나눠 쓴다). 바이너리는 자물쇠 전에 지어 두고, 같은 자물쇠 안에서 끝에 `sbx stop lucia-browser-dev`. 개발 설정은 `data_dir`·`credentials_dir`를 빈 디렉터리로 바꾼 사본으로(운영 자격 증명 디렉터리를 쓰지 않는다).
- PR5의 "실제 위임 사이트 하나"는 사용자의 실제 계정이 필요하다: 사용자에게 묻지 않고는 하지 않는다(시험 페이지로만 잰다).
- 하위 에이전트는 추론 강도 high, 많아야 둘(백엔드와 화면). 디스크는 36 GB 남았다(사본의 `target`은 4~8 GB).

**끝나면**: 아래 "넘기는 법"대로(사본 경로만 c3으로) 트리 해시와 결정 글을 이 파일의 "지금 상태"에 적는다. 배포·커밋은 하지 않는다. 세션 2가 C2를 합친 뒤 C3을 그 위에 합친다.

구조 재개발(계획서 `docs/proposals/autonomy-remodel.md`)의 C 갈래를 **다른 계정의 에이전트가 세션 2와 나란히** 맡을 때 읽는 문서다. 커밋할 문서가 아니다. 이 파일은 C를 맡은 에이전트가 고쳐 쓴다(세션 2는 `docs/HANDOFF.md`를 쓴다. 서로의 파일을 고치지 않는다: 동시에 쓰면 덮어쓴다). 아무도 C를 맡지 않으면 세션 2가 A3·B3 뒤에 C2를 한다(그때는 이 파일에 그렇게 적는다).

## 지금 상태(C를 맡은 에이전트가 고쳐 쓴다)

- 2026-12-03 13:00 KST: 세션 2가 이 문서와 작업 트리 사본을 만들었다.
- 13:16: 세션 2가 C2를 직접 시작했다(사본 `c`, `c2n`).
- 13:45: C3용 사본 `lucia-wt/c3`을 만들었다. **C3은 아직 아무도 시작하지 않았다**(다른 계정이 시작하면 여기에 시각과 함께 적는다. 세션 2는 셋째 물결을 띄우기 전에 이 줄을 확인한다).
- 16:12(세션 2): migration 번호를 다시 매겼다. **`site_sessions`는 이제 0048**(`0048_site_sessions.sql`), `site_factors`는 0047, `dream_suggestions`는 0049다. 아래 글의 "0047"은 옛 번호다.
- 13:48: **다른 계정(세션 1을 이어받은 세션, 이하 세션 3)이 C3을 시작했다.** 사본 `lucia-wt/c3`, 마이그레이션 0047. 끝나면 여기에 트리 해시와 결정 글을 적는다.
- 14:10 **빌드 측정(세션 3, 사본 c3과 그 임시 사본에서. 세션 2가 참고할 것)**: 자물쇠 대기는 108초·127초·233초였다(줄에 3~4개). `luciad` 시험 바이너리 한 번(`cargo test -p luciad --bin luciad --no-run`)은 80초·최대 4.3 GB·CPU 148%(8코어 가운데 1.5개), `cargo check -p luciad --tests`는 40초·2.7 GB였다. **증분을 켜면**(`CARGO_INCREMENTAL=1`, 한 줄 고친 뒤) 시험 바이너리 18초·3.1 GB, check 10초·1.7 GB이고, 증분 캐시는 사본마다 2.2 GB였다(처음 한 번은 90초·50초). 새 사본의 `target`은 다른 사본의 것을 `cp -a`로 베끼면 3초에 의존성 빌드를 건너뛴다(`Cargo.lock`이 같을 때). 사용자에게 제안했다: 사본의 증분 켜기, 고치는 동안은 `cargo check`, fmt·clippy·test를 자물쇠 한 번에 묶기. 사용자가 정하기 전까지 c3은 지금 규칙(`CARGO_INCREMENTAL=0`)대로 한다. **세션 2에게 전할 것은 `docs/HANDOFF-SPEEDUP.md`에 따로 정리했다**(사용자 지시, 14:15. `Redroid-Magisk`는 건드리지 않는다).
- 15:10 **C3(세션 지키기) 끝. 넘긴다(세션 3).**
  - **트리 해시** `43b3e00dd7202631a9c9fab7184fa618867807dd`, 기준 커밋 `578689ccaca82a6444b0c4f74f9b8323235c115c`, 사본 `lucia-wt/c3`. 커밋·배포하지 않았다. 합치기: `git diff 578689c 43b3e00 -- . ':!web/admin/fixtures' ':!web/admin/src/lib/types.gen.ts'`(생성 파일은 주 트리에서 다시 만든다).
  - **새 마이그레이션**: 0047 `site_sessions`(c3에서는 목록의 44번째).
  - **새 파일**: `lucia-store/migrations/0047_site_sessions.sql`, `lucia-store/src/site_sessions.rs`, `luciad/src/browser/stash.rs`(갈무리·되살리기·수명), `browser/session_check.rs`(밤의 로그인 점검), `browser/devcheck/stash.rs`(점검 분기), `engine/login_night.rs`, `admin/logins_keep.rs`(화면 자료와 처리기 셋), `web/admin/tests/logins_keep.test.ts`.
  - **고친 파일(더하기. C2와 겹치는 곳은 ★)**: ★`browser/sandbox.rs`(칸 둘, `ensure`에 되살리기 호출, `keep_session_cookies`의 네 줄을 바꿈 — 이 파일에서 있던 줄을 고친 곳은 여기뿐이다, 끝에 `CookiePort`·`SessionBrowser` 구현과 `set_keeper`·`check_kill`), ★`browser/logins.rs`(칸 하나, `forget`에 갈무리 지우기, `human_step`·`request_code`·`ask_input` 머리에 밤 조용히 분기, 새 함수 넷), ★`browser/mod.rs`(`pub mod` 두 줄), ★`browser/devcheck.rs`(`mod stash;`와 분기 한 덩이), ★`admin/logins.rs`(`page`의 한 줄을 `logins_keep::with_keeping(…)`로 감쌈), ★`web/admin/src/pages/Logins.svelte`(import 둘, 계정마다 `Disclosure "세션 지키기"`, 구역 `login-keeping`), `admin/mod.rs`(`mod` 한 줄, 라우트 셋), `admin/fixtures.rs`(`Page::Logins` 갈래), `app.rs`, `engine.rs`, `engine/continuity.rs`(`idle_prep_if_due` 첫 줄), `credentials.rs`(`read_raw`·`write_raw`를 나눔), `lucia-store/src/lib.rs`, `docs/STATUS.md`, `CLAUDE.md`, `web/admin/docs/derived.md`, `poc/RESULTS.md`(PR5).
  - **확인한 것**(마지막 코드 편집 뒤, 15:06~15:09): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`(경고 없음), `cargo test --workspace`(모두 통과: luciad 1,002개, lucia-store 116개 등). `web/admin`: `npm run check`(오류·경고 0), `npx vitest run`(파일 18개, 746개 통과) — 이 둘은 14:42에 돌렸고 그 뒤 화면·자료 꼴은 고치지 않았다(그 뒤 고친 것은 `stash.rs`의 clippy 지적 둘, `admin/logins.rs`의 호출 꼴, 점검 분기). 브라우저 점검 `LUCIA_BROWSER_CHECK_ONLY=stash`: 14항목 통과(15:08, 15:09 연달아. 결과와 한 번의 실패·까닭은 `poc/RESULTS.md` PR5).
  - **확인하지 못한 것**: (1) 데몬을 띄워 보지 않았다: `app.rs`의 연결(갈무리 주기 작업, 엔진의 밤 점검 호출)은 컴파일과 단위 시험까지다. (2) 밤의 로그인 점검은 가짜 브라우저의 단위 시험 8개로만 봤다(실제 브라우저 분기는 만들지 않았다). (3) 브라우저 점검의 다른 분기(전체, forms 등)는 다시 돌리지 않았다(`do_login` 쪽은 고치지 않았다). (4) e2e는 규칙대로 돌리지 않았다. (5) PR5의 실제 위임 사이트는 재지 않았다(사용자의 계정이 필요하다).
  - **세션 2가 알 것**: `browser/devcheck.rs`의 시험 서버 띄우기가 샌드박스를 멈췄다 켠 뒤 종료 코드 143으로 한 번 실패했다(`/tmp/lucia-fixture.pid`의 옛 PID를 `kill`한다. C2의 파일이라 고치지 않았다). `check_kill`은 점검용이다(`pkill -9 -x chromium`). 결정 글은 아래 "C3 결정 글"에 있다(0080에 옮길 것. 계획서와 다른 점: 밤 점검에 "세션을 빌린 가벼운 읽기"를 쓰지 않았다, 아침 묶음 카드는 없다).
  - **사용자가 알 것**: 새 기능은 바로 켜진다(끄기: 관리 화면 "로그인" → "세션 지키기"). 세션 쿠키 수명의 기본이 계정 영역에 한해 24시간 → 7일로 바뀐다. 밤 02~06시에 위임한 사이트의 로그인 페이지를 한 번씩 연다.
  - c3의 증분 캐시(3.9 GB)는 지웠다(디스크). `target`(2.5 GB)은 C4를 여기서 이어 할 때를 위해 남겼다. 필요하면 지워도 된다.
- 15:20 **빌드 산출물과 캐시를 `/mnt/data`(SATA SSD)로 옮겼다(세션 3, 사용자 지시).** 주 트리와 사본의 `target`은 이제 `/mnt/data/lucia-build/<이름>/target`을 가리키는 심링크다. `.git/info/exclude`에 `/target`을 더했다(심링크가 `git add -A`에 딸려 들어가지 않게). 사용자가 스왑 32 GB를 더했고(15:19) cargo 두 자리 스크립트 `~/.local/bin/lucia-cargo-slot`을 깔았다. 자세한 것과 새 사본을 만들 때 지킬 것은 `docs/HANDOFF-SPEEDUP.md`의 "3차".

## C3 결정 글(결정 0080의 "C3" 절로 옮길 것. 세션 3이 씀)

### C3: 세션 지키기(쿠키 갈무리와 되살리기, 세션 쿠키 수명, 밤의 로그인 점검)

가장 좋은 로그인은 하지 않아도 되는 로그인이다. C1·C2가 "어떻게 다시 로그인하나"를 넓혔다면 C3은 다시 로그인할 일을 줄인다.

**쿠키 갈무리**(`browser/stash.rs`)

- 계정의 **로그인 영역 안의** 쿠키를 호스트의 자격 증명 파일(`<계정의 자격 증명 이름>-cookies`, `systemd-creds`)에 암호화해 둔다. 형식은 `{"v":1,"cookies":[…]}`이고 쿠키마다 CDP가 주는 칸 가운데 13개(이름, 값, 도메인, 경로, 기한, HttpOnly, Secure, 세션 여부, SameSite, 우선순위, 출처 스킴·포트, 분할 키)만 남긴다.
- 언제: 로그인 차례(`session_epoch`)가 바뀌었을 때(로그인됨, 넘겨받기 끝), 브라우저를 쓴 뒤(2분에 한 번까지), 밤의 로그인 점검 뒤. 30초마다 때가 됐는지 본다.
- 브라우저가 떠 있을 때만 한다. 갈무리하려고 띄우지 않고, 쓴 것으로 세지도 않는다(갈무리가 브라우저를 닫히지 않게 붙잡지 않는다). 다른 조작이 브라우저를 쥐고 있으면 기다리지 않고 다음에 본다.
- 상태가 "로그인됨"이고 표지 쿠키가 브라우저에 있는 계정만 갈무리한다(표지를 모르는 계정은 영역 쿠키가 하나라도 있으면). 풀린 세션의 쿠키로 살아 있던 갈무리를 덮지 않기 위해서다.
- 내용의 지문(SHA-256)이 지난번과 같으면 다시 쓰지 않는다. 계정마다 400개·384 KB까지다(자격 증명 파일은 1 MiB까지라서). 넘으면 갈무리하지 않고 경고를 남긴다.
- 계정을 잊으면([잊기]) 갈무리도 지운다. 관리 화면의 [갈무리 지우기]는 갈무리만 지운다(브라우저의 쿠키는 그대로).

**되살리기**

- 브라우저가 뜬 직후(`ensure`, 15초 한도)에, 상태가 "로그인됨"이고 갈무리가 있는 계정의 쿠키 가운데 **브라우저에 없는 것만** 심는다(같은 쿠키인지는 이름·도메인·경로·분할 키로 가린다). 있는 쿠키는 덮지 않는다(브라우저 것이 더 새것이다).
- 표지 쿠키가 브라우저에 남아 있으면 그 계정은 손대지 않는다(세션이 그대로다).
- 풀렸다고 아는 계정(상태가 "풀림"·"사람 필요"·"모름")은 되살리지 않는다. 사용자가 일부러 로그아웃한 것, 사이트가 끊은 세션을 낡은 쿠키로 되돌리지 않기 위해서다.
- 영역 밖의 쿠키(갈무리한 뒤 영역이 줄었을 때)와 기한이 지난 쿠키는 심지 않는다. 호스트 쿠키는 호스트 쿠키로, 도메인 쿠키는 도메인 쿠키로 심는다. 묶음이 거절되면 하나씩 심는다.
- 되살렸으면 로그인 차례를 올리고(세션을 빌려 읽는 쪽이 새 쿠키를 다시 읽는다) 활동 기록에 `login_restore` 한 줄을 남긴다(사이트 이름과 개수만).

**세션 쿠키 수명**

- 결정 0069는 브라우저를 닫을 때 세션 쿠키에 24시간 기한을 붙인다. C3은 **계정 영역 안의** 세션 쿠키에 계정마다 고른 날 수를 붙인다: 기본 7일 [제안], 고르는 값 1·7·30·90일(`site_sessions.keep_days`). 영역 밖의 쿠키는 24시간 그대로다.
- 0069의 "닫을 때 한 번 붙인 기한은 다시 늘지 않는다"는 그대로다(기한이 붙은 쿠키는 더는 세션 쿠키가 아니다). 사이트가 서버에서 끝내는 세션은 늘릴 수 없다.
- 기본을 7일로 둔 까닭: 24시간은 밤마다 닫히는 브라우저에서 하루 건너 풀린다. 30일 이상은 공용 기기가 아닌 홈서버에서도 "브라우저를 닫으면 끝난다"던 사이트의 뜻에서 너무 멀다. 사이트마다 사용자가 고른다.

**밤의 로그인 점검**(`browser/session_check.rs`, `engine/login_night.rs`)

- 02~06시(현지)에 하루 한 번(`browser.night_check.date`), 모델 없이 돈다. 꿈의 단계로 넣지 않고 유휴 준비 자리(`idle_prep_if_due`의 첫 줄)에서 부르되, 유휴 준비의 설정·비용 상한과는 무관하다(B4에서 꿈으로 옮긴다). 자율 멈춤이면 하지 않는다.
- **사이트 위임이 덮는 계정만** 본다(위임이 없는 계정은 밤에 열지 않는다). 사람이 화면을 넘겨받았거나 인증 코드를 기다리는 중이면 그 밤은 건너뛴다.
- 보는 법: 브라우저로 그 계정의 로그인 페이지를 연다. 로그인 폼이 보이거나 표지 쿠키가 없으면 풀렸다. 표지가 있고(표지를 모르는 계정은 표지 없이) 로그인 주소에서 다른 곳으로 넘어갔으면 살아 있다. 그 밖(로그인 주소에 그대로 있다, 영역 밖으로 넘어갔다, 표지를 읽지 못했다)은 가리지 못한 것으로 보고, 다시 로그인해도 되는 계정이면 저장된 로그인 절차에 맡긴다(그 절차가 "이미 로그인됨"을 스스로 가린다). 안 되는 계정이면 상태를 바꾸지 않고 건너뛴다.
  - **계획서의 "세션을 빌린 가벼운 읽기 먼저"는 쓰지 않았다.** 빌려 읽기는 응답이 바꾼 쿠키를 브라우저에 되쓰지 않는다. 그래서 (1) 요청마다 토큰을 돌리는 사이트에서는 브라우저의 쿠키가 낡아 오히려 세션을 끊을 수 있고, (2) 쓸 때마다 만료가 미뤄지는 세션(미끄러지는 만료)을 늘려 주지 못한다. 브라우저로 열면 둘 다 브라우저가 제대로 한다. 대가는 밤에 브라우저가 한 번 뜨는 것이다(이미 떠 있으면 그대로 쓴다).
- 풀렸으면: 위임이 로그인을 허용하고, 저장된 로그인이 있고, 상태가 "사람 필요"가 아니고, 지난 점검의 결과가 "저장된 로그인 거절"이 아닐 때만 저장된 로그인으로 다시 로그인한다(`login_delegated`). 거절당한 비밀번호로 밤마다 다시 두드리지 않는다(계정 잠금).
- **밤에는 사람을 깨우지 않는다**: 이 점검 안에서는 인증 코드 카드, 입력 링크, 넘겨받기 알림을 보내지 않는다(task-local `QUIET`). 사람이 풀어야 하는 것은 계정 상태("사람 필요"와 까닭)와 관리 화면에 남긴다. 계획서의 "아침 묶음 카드"는 B3-나의 장치가 생긴 뒤에 잇는다.
- 결과는 계정마다 `site_sessions`에 남는다(살아 있음, 다시 로그인함, 풀림, 사람 필요, 저장된 로그인 거절, 보지 못함, 건너뜀). 활동 기록에 `login_check` 한 줄. 끝나면 쿠키를 갈무리한다.

**쿠키는 비밀이다**

- 값은 `stash.rs`와 브라우저 구현 사이에서만 오가고 자격 증명 파일에만 남는다. 저장소(`site_sessions`: 개수와 때만. 쿠키의 이름도 없다), 활동 기록, 로그, 모델, 관리 화면의 자료, 시험 자료에 없다.
- 마스킹 목록에는 올리지 않는다(`Credentials::read_raw`·`write_raw`): 값이 계정마다 수백 개고 자주 바뀌어 마스킹 목록이 끝없이 자란다. 대신 값을 글로 만드는 곳을 두지 않는다(시험이 저장소 파일을 통째로 뒤져 확인한다).
- sbx 정책은 건드리지 않았다. 쿠키는 CDP(`Storage.getCookies`·`Storage.setCookies`)로만 오간다.

**끄기**(그림자 기간 없이 바로 켠다): 관리 화면 "로그인"의 "세션 지키기"에서 쿠키 갈무리·되살리기(`browser.stash = off`)와 밤의 로그인 점검(`browser.night_check = off`)을 따로 끈다. 수명은 계정마다 고른다.

**저장소**: 마이그레이션 0047 `site_sessions`(계정, 수명, 갈무리한 때와 개수, 되살린 때와 개수, 점검한 때·결과·까닭).

**한계**

- 쿠키 밖의 기기 표지(localStorage, IndexedDB, 서비스 워커)는 갈무리하지 않는다. "이 기기를 기억"을 그런 곳에 두는 사이트는 샌드박스를 다시 만들면 2단계 인증을 다시 묻는다.
- 서버가 세션을 IP·기기 지문에 묶는 사이트는 쿠키를 되살려도 다시 로그인을 요구할 수 있다(그때는 C1·C2의 길로 간다).
- 갈무리는 마지막 갈무리 뒤 2분 안에 바뀐 쿠키를 놓칠 수 있다(그 사이 브라우저가 죽으면 그만큼 낡은 쿠키를 되살린다).
- 브라우저가 죽으면 디스크의 쿠키 저장소가 30초쯤 낡아 있을 수 있다(Chrome은 쿠키를 모아서 쓴다). 되살리기는 브라우저에 있는 쿠키를 덮지 않으므로, 죽기 직전에 바뀐 쿠키는 디스크의 옛 값이 남는다. 대개는 디스크(30초)가 갈무리(2분)보다 새것이라 덮지 않는 쪽이 맞다고 봤다. 어긋나는 때는 기한 있는 쿠키가 같은 이름의 세션 쿠키로 바뀐 직후에 죽는 경우이고(PR5의 두 번째 실행에서 봤다), 그때 세션이 안 살면 C1·C2의 다시 로그인으로 간다.
- 한 호스트에 계정이 여럿인 경우는 여전히 없다(계정 ID = 사이트 ID).
- PR5의 "실제 위임 사이트 하나"는 재지 않았다(사용자의 실제 계정이 필요하다). 시험 페이지로만 쟀다.

## 먼저 읽을 것

1. `docs/HANDOFF.md`의 "지금 상태"와 "세션 1의 기록"(사용자의 지시, 보호 영역, 비밀, 운영을 건드리지 않는 법, 브라우저 점검 돌리는 법). `CLAUDE.md`.
2. 계획서 6장(갈래 C), 7장, 단계 0의 PR4~PR7. 결정 `docs/decisions/0080-login-accounts-and-realms.md`(C1. C2부터는 이 문서에 이어 적는다).
3. 아래 "C2의 코드 지도"(세션 2가 읽기 전용 조사로 받은 것, 2026-12-03 12:33. 줄 번호는 그때의 것이다).

## 어디서 일하나

- **작업 트리 사본**: `/home/mooner/RemoteProjects/lucia-wt/c`(git worktree, 떠 있는 HEAD). 기준 커밋 `578689ccaca82a6444b0c4f74f9b8323235c115c`는 주 작업 트리의 2026-12-03 13:00 상태(B2 배포본 + 문서)를 그대로 뜬, **브랜치에 달지 않은 임시 커밋**이다(주 트리는 커밋되지 않은 채다).
- **주 작업 트리(`/home/mooner/RemoteProjects/lucia`)의 코드는 고치지 않는다.** 세션 2와 A3 구현 에이전트가 거기서 고치고 빌드한다. 읽는 것은 된다. 이 파일(`docs/HANDOFF-C.md`)만 주 트리에서 고친다.
- 사본에서 커밋·브랜치·푸시를 하지 않는다. 단계가 끝나면 아래 "넘기는 법"대로 트리 해시를 적는다.
- `web/admin/node_modules`는 주 트리의 것을 심링크해 두었다(`git add`에 넣지 않는다). `web/admin/dist`는 베껴 두었다.

## 호스트 자원(운영 데몬이 같은 서버에서 돈다. 메모리 22 GB 가운데 9 GB쯤, 디스크 43 GB쯤이 남아 있다)

- **cargo는 한 번에 하나만**: 모든 cargo 명령을 `flock ~/.cache/lucia-cargo.lock cargo …`로 돌린다(세션 2 쪽 에이전트도 같은 잠금을 쓴다). 사본의 `target`은 사본 안에 생긴다(처음 빌드는 몇 분, 8 GB쯤으로 본다. 디스크를 지켜본다: 2026-12-03에 빌드 캐시로 91%까지 찼었다).
- **개발 샌드박스**: `lucia-browser-dev`(프록시 47821)는 C가 쓴다. `lucia-dev`(MCP 47820)와 `lucia-script-dev`는 세션 2가 측정에 쓴다. `lucia-dev`가 필요하면(PR4: Lucia가 레시피를 짜는 것은 모델 실행이다) 그 명령을 `flock ~/.cache/lucia-dev-sandbox.lock …`로 감싼다(세션 2도 그렇게 한다). 다 쓰면 `sbx stop`.
- 개발 설정은 `data_dir`·`credentials_dir`를 빈 디렉터리로 바꾼 사본으로(HANDOFF "브라우저 점검 돌리는 법"). 운영 설정·운영 저장소로 새 바이너리를 돌리지 않는다. **배포하지 않는다**(세션 2가 합쳐서 한 번에 한다).
- 하위 에이전트: 추론 강도 **high**를 명시하고, 백엔드와 화면처럼 나눌 수 있는 것은 나란히 돌린다(사용자 지시, 2026-12-03).

## 다른 갈래와 부딪히지 않게

- **마이그레이션 번호**: C2 = **0044**, C3 = 0047, C4 = 0050. (A3 = 0045, B3 = 0046, A4 = 0048, B4 = 0049는 세션 2 쪽.) `crates/lucia-store/src/lib.rs`의 목록에는 자기 줄만 더한다.
- **공용 파일**(`mcp.rs`, `tools.rs`, `engine.rs`, `approvals.rs`, `approvals/kinds.rs`, `admin/mod.rs`, `admin/derive.rs`, `admin/snapshot.rs`, `app.rs`, `docs/STATUS.md`, `CLAUDE.md`)은 **더하기만** 한다: 있는 줄을 옮기거나 다시 정렬하지 않는다(세 갈래의 변경을 3방향으로 합친다).
- **만들어지는 파일**(`web/admin/fixtures/**`, `crates/luciad/src/admin/fixtures`의 생성물, `web/admin/src/lib/types.gen.ts`)은 사본에서 다시 만들어 시험해도 되지만, 합칠 때는 버리고 주 트리에서 다시 만든다.
- `character/`, `plugin/hooks/`, plugin의 권한 설정은 건드리지 않는다.

## 넘기는 법(단계 하나가 끝날 때마다)

1. 사본에서 전체 확인: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `web/admin`에서 `npm run check`·`npx vitest run`(Node는 `~/.local/opt/node/bin`), 브라우저 점검(`browser-check`, 새 분기 포함).
2. 사본의 트리 해시를 뜬다(사본의 인덱스만 건드린다): `cd ~/RemoteProjects/lucia-wt/c && git add -A -- . ':!web/admin/node_modules' && git write-tree`.
3. 이 파일의 "지금 상태"에 적는다: 단계, 트리 해시, 기준 커밋, 고친 파일 목록, 새 마이그레이션, 확인한 것과 못 한 것, 사용자가 알아야 할 것.
4. 세션 2가 `git diff <기준 커밋> <트리>`를 주 트리에 합치고, 전체 확인 뒤 배포하고, 새 기준 커밋으로 사본을 다시 맞춘 다음 여기에 적는다. 그 전에는 다음 단계를 **같은 사본에서 이어서** 해도 된다(기준은 그대로).

## C2의 코드 지도(읽기 전용 조사 결과 그대로)

# C2 조사 보고: 레시피와 2단계 수단 (읽기만 했고 빌드·시험·실행은 하지 않았다)

## 1. 단계가 요구하는 것 (계획서 6.3·6.5·6.6, §7 C2, 표 #14·#15, PR4·PR7)

| 항목 | 요구 |
|---|---|
| 6.5 형식 | 계정에 붙는 단계 목록. 단계 종류는 열 개로 고정: 주소 열기, 누르기, 고르기, 아이디·비밀번호·인증 코드 넣기, 기다리기, 프레임 진입, 승인 대기, "로그인됨" 확인. 임의 스크립트는 없다. |
| 6.5 만들기 | 대화 중에만, Lucia가 로그인 화면을 읽고 짠다. 비밀 자리만 가리키고 값은 모른다. |
| 6.5 검증(만들 때와 재생마다) | 단계의 페이지가 영역 안이다. 비밀번호는 보이는 `input[type=password]`에만, 아이디는 글·이메일·전화 칸에만 넣는다. 넣은 뒤 글자 수를 다시 본다. `action`과 도착지가 영역 안이다. 제출 뒤 글에 비밀번호가 보이면 성공이 아니다. |
| 6.5 확인·재생 | 처음 한 번 카드에 단계를 글로 보이고, 승인한 것만 저장한다(바뀌면 다시 확인). 재생에 모델은 없다. 두 번 실패하면 "확인 필요"로 두고 아침 묶음에 올린다. |
| 6.5 내장 사이트 | 퀘이사존을 레시피로 옮긴다. |
| 6.6 수단 | 계정마다 수단과 순서를 고른다. 카드(기본), TOTP(비밀은 비밀번호와 같은 금고, 기본 꺼짐), 메일(로그인 시작 뒤 3분, 계정에 적은 발신자, Gmail 연결, 모델 없음, 확인 링크는 영역 안일 때만). 문자는 §7 C2 범위가 아니다. |
| 6.6 무인 재로그인 | TOTP·메일이 있을 때만 2단계를 넘는다. 없으면 "사람 필요". |
| 6.3 단계 기계 | 화면을 판정하고 다음 단계를 고르는 고리. 계획서 §7은 이것을 C1·C2 어디에도 명시하지 않았다. 레시피 재생이 필요로 하므로 C2에 암묵적으로 든다고 본다(열린 물음 1). |
| PR4 | 시험 페이지(프레임, 다른 호스트, 선택 대화상자, 새 창)에서 Lucia가 레시피를 짜고 데몬이 재생한다. 비밀이 모델 입력에 없는지 본다. 실패하면 레시피를 넘겨받기로만 만든다. |
| PR7 | 메일 코드를 Gmail API로 읽을 수 있을 때까지의 시간. 실패하면 메일 수단을 뺀다. |

PR4와 PR7은 돌린 기록이 없다. `docs/HANDOFF.md:12`가 "PoC 측정은 PR8만 했다, PR1~PR7은 돌리지 않았다"고 적었다.

## 2. 이미 있는 것

| 자리 | 하는 일 | 출처 |
|---|---|---|
| `lucia-store/migrations/0039_site_accounts.sql`, `site_accounts.rs` | 계정 표. 열은 `site, label, login_url, username, credential, realm(JSON), marker_cookie, state, state_note, state_at, last_login_at`. 수단·레시피 열은 없다. `registrable_domain`·`same_site`는 `psl`을 쓴다. | C1 |
| `browser/sites.rs:14-30, 36-50` | `LoginForm`(선택자, `auto`, `marker_cookie`)과 `SiteProfile`(`hosts`, `realm_domain`). `in_realm` 107, `allows` 121, `is_login_path` 136, `credential_name` 153. | C1 |
| `browser/sites.rs:191-209` | 내장 프로필은 퀘이사존 하나다. 선택자 `#login_id`, `#password`, `#login-check`, `#btn-login`, `auto:false`. | 이전 |
| `config.rs:235-238, 729` | `browser.sites` 기본값은 빈 목록이다. 시작할 때 `select()`로 검증한다. 운영 설정은 읽지 않았다. | 이전 |
| `browser/logins.rs:210-226` | `SiteLogins`. 단일 칸 `code: Mutex<Option<PendingCode>>`(5분, `CODE_TTL_MINUTES` 257)과 `awaiting`(넘겨받기 판정)이 있다. | 이전, C1 |
| `logins.rs:442` | `profile_of(account)`가 `self.sites`에서 찾고, 없으면 `https://{a.site}/` 일반 프로필로 떨어진다. | C1 |
| `logins.rs:1800, 1876-1885` | 비밀번호 저장은 JSON `{"password":…}`를 `secrets.write(credential)`로 한다. 읽기는 `login_saved_as` 1863. | 이전 |
| `credentials.rs:3, 51, 89, 138`, `app.rs:232-251` | `<credentials_dir>/<이름>.cred`를 `systemd-creds --user`로 다룬다. 읽은 값은 마스킹에 등록한다. `SecretStore` 트레이트는 `logins.rs:47-63`. | 이전 |
| `browser/mod.rs:409-441` | `Browser` 트레이트의 로그인 입구는 `login()`과 `submit_code()` 둘뿐이다. 한 번 호출로 이동·폼 찾기·입력·제출·판정이 끝난다. 결과는 `LoginResult`(328-348)로 `LoggedIn / AlreadyLoggedIn / Rejected / NeedsCode / NeedsHuman / Elsewhere`다. | 이전, C1 |
| `sandbox.rs:3905-4294 do_login` | 한 줄기 함수. 프레임 찾기 `login_frame` 2701, 로그인 단추 `open_login_form` 2764, 아이디 단계 `username_step` 2942, 새 창 따라가기. 성공 판정은 4242-4252(일반 프로필은 비밀번호 칸이 사라짐, 내장은 `!pw && allows && !is_login_path`). | 이전, C1 |
| `sandbox.rs` 재사용 부품 | `Surface{session,frame,place}` 184, `eval_at`, `login_focus_at`, `type_text_in`, `value_len_at`, `click_js` 1429, `check_js` 1437, `select_js` 1314, `wait_for` 911, `elsewhere` 1619. | C1 |
| `sandbox.rs:1512-1540 detect_code_js`, 4299 `do_submit_code` | 코드 칸은 최상위 문서에서만 찾는다(1518 `window.top !== window`이면 포기). 프레임·새 창의 코드 칸은 결정 0080이 미뤘다. | 이전 |
| `logins.rs:503-552 request_code`, `tools.rs:1076` | `login_code` 카드와 웹 링크(`admin/mod.rs:5682-5735`)를 올린다. 기다리는 동안 `claim()`이 다른 실행을 막는다. | 이전 |
| `logins.rs` NeedsCode 분기 1357, 1919 | 코드 단계의 진입점. 호출자는 `tools.rs:1972`(위임 재로그인)와 `session.rs:308`(감시 재로그인)이다. | 이전 |
| `totp.rs` | `base32_decode` 56, `step_of` 71, `code_at(secret, step) -> u32` 76, `verify` 94. `STEP_SECS`·`DIGITS`는 비공개이고 SHA1·6자리·30초로 고정이다. "현재 코드 만들기" 함수는 없다. 관리 화면 로그인용(`admin/mod.rs:4340-4440`). | 이전 |
| Gmail | `assist.rs:573 search_mail`은 METADATA만 준다(598). `assist.rs:679 read_mail`은 `looks_sensitive`(281)가 걸리면 본문을 버린다(699-701). OTP 메일이 정확히 그 대상이다. 본문 추출 `extract`(452)는 비공개다. 범위 `gmail.readonly`는 있다(`google_auth.rs:25`). 모델 없이 본문을 읽는 함수는 없다. | 이전 |
| 모델용 도구 | `browser_login(site)` 하나다(`mcp.rs:904-909, 2199`, 등급 LocalWrite, `tools.rs:494`). `site_login`은 도구가 아니라 승인 종류(`approvals.rs:43`)다. 읽기·누르기·글·좌표·키·스크롤·`browser_eval`은 `mcp.rs:1880-2190`. | 이전 |
| 요소 이름 | `Element`(`mod.rs:49`)는 `r`(화면마다 새로 매김), `kind`, `tag`, `label`, `href`, `input_type`, `form{method,action}`, `frame`을 가진다. 오래 가는 id·name·선택자는 없다. | 이전 |
| 승인 종류 | `approvals.rs:43-65`의 상수, `kinds.rs:71` 트레이트, `LoginCodeKind` 849, `LoginRealmKind` 902, `LoginInputKind` 952. 카드 틀은 `approvals.rs:540 realm_card`, 1226 `code_card`, 1284 `login_input_card`. 등록은 `with_builtin_kinds` 2020-2030. | 이전, C1 |
| 관리 화면 | `admin/logins.rs:49 extra`와 처리기 5개, 라우트 `admin/mod.rs:5799-5804`. 화면은 `web/admin/src/pages/Logins.svelte`, 타입은 `types.gen.ts:1496 ExtraLoginsLogins`. 수정란은 이름표·영역·표시·잊기뿐이다. | C1 |
| 점검 | `devcheck.rs:51-326` 시험 서버. `/login16`~`/login24`는 프레임·다른 호스트·새 창·가려 둔 폼·섀도·가입 폼·비밀번호 바꾸기·폼 밖 아이디다(C1). OTP는 `/login8`+`/otp`, 1680-1702. 분기는 `run` 1313, `only` 1422-1465(`probe/session/control/downloads/popup/forms/frames`). | 이전, C1 |

## 3. 없는 것과 고칠 곳

| 없는 것 | 고칠 곳 |
|---|---|
| 레시피 자료(형식, 단계 10종, 승인한 해시, "확인 필요" 상태, 실패 횟수) | 새 마이그레이션 `0044_*.sql`, `site_accounts.rs`(열 추가나 새 표), `lucia-store/src/lib.rs`의 MIGRATIONS(122-165)와 `pub use`. |
| 계정별 수단 목록과 순서, 메일 발신자, TOTP 보유 여부(값은 아님) | 같은 마이그레이션과 `site_accounts.rs`. TOTP 비밀은 별도 자격 증명 이름이다(`logins.rs:1806`의 JSON에 넣으면 `forget`·`has_saved`와 얽힌다). |
| 단계 단위 브라우저 원자 동작(열기, 누르기, 고르기, 넣기, 기다리기, 프레임 진입, 상태 읽기) | `browser/mod.rs`의 `Browser` 트레이트와 `fake`(611~)에 메서드를 더하고, `sandbox.rs`에서 `do_login`의 부품을 단계 함수로 쪼갠다(`eval_at`, `login_focus_at`, `value_len_at` 재사용). |
| 레시피 검증기(영역, 칸 종류, `action`, 글자 수, 비밀번호 노출) | 새 모듈(`browser/recipe.rs` 같은 것)과 `sandbox.rs`의 검증 호출. |
| 단계 기계와 재생(두 번 실패 시 "확인 필요") | `logins.rs`(`attempt`, `login_saved_as`의 새 분기). `login_saved_as`가 `browser.login(...)` 대신 레시피를 먼저 쓰도록 한다. |
| Lucia가 레시피를 짜고 제안하는 도구 | `mcp.rs`에 인자 구조체와 `#[tool]`, `tools.rs:449-499`에 `ToolSpec`(`human_only=true` 권장), `script/mod.rs:88-89`의 막는 이름 목록, `engine.rs:383`(활동 문구)과 `engine.rs:590-596`(지침). 비밀 자리를 이름 없이 가리키는 방법이 필요하다(열린 물음 2). |
| 레시피 확인 카드(새 승인 종류, 예: `login_recipe`) | `approvals.rs`(상수, 카드 틀, 등록), `kinds.rs`(`ApprovalKind` 구현), `SiteLoginExec`(`approvals.rs:276`, 필요하면 메서드 추가), `admin/snapshot.rs:698`(이름)·`:722`(색), `admin/derive.rs:190`, `docs/STATUS.md:450`의 표. C1의 `login_realm` 발자국이 점검표다. |
| 내장 퀘이사존을 레시피로 | `sites.rs:191`, `config.rs:229-238, 729`(`select()` 검증), `logins.rs:442`(`profile_of`), `session.rs:413`, `mcp.rs:9817, 10301, 11888`과 `logins.rs:3184`의 시험 준비(`builtin()` 사용). |
| TOTP 현재 코드 계산 | `totp.rs`에 공개 함수(현재 칸의 6자리 문자열). 자릿수와 알고리즘을 계정이 고르게 할지는 열린 물음 5. |
| 메일 코드 읽기 | `lucia-precheck/src/google/assist.rs`에 새 함수(본문 추출 + 코드 뽑기, `looks_sensitive` 우회, 발신자·시각 필터). `luciad` 쪽에서 `SiteLogins`가 `GoogleAssist`를 받도록 `app.rs:232-251`에서 넘긴다. 이 블록은 `Some(setup)` 갈래 안이라 `setup.google`에 닿는다. |
| 코드 칸의 프레임·새 창 지원 | `sandbox.rs` `detect_code_js`·`do_submit_code`(최상위 한정을 푼다). 안 하면 자동 수단도 최상위 문서에서만 된다. |
| 2단계 자동 분기 | `logins.rs` 1357과 1919의 `NeedsCode` 분기에서 수단 순서대로(TOTP·메일은 `browser.submit_code` 직행, 카드는 `request_code`). `tools.rs:1985`와 `session.rs:308`은 반환 모양이 바뀌면 같이 본다. |
| 관리 화면 | `admin/logins.rs`(수단·TOTP 비밀 입력·레시피 상태와 "확인 필요" 표시, 처리기), `admin/mod.rs` 라우트, `Logins.svelte`, `types.gen.ts`, `admin/fixtures/samples.rs`, `web/admin/fixtures/pages/*.json`. |
| 점검 시험 페이지 | `devcheck.rs`에 "선택 대화상자" 페이지만 새로 필요하다. 프레임·다른 호스트·새 창은 `/login16`~`19`가 이미 있다. TOTP 코드는 시험 서버가 계산하게 한다. |

## 4. 닿는 파일

| 구분 | 파일 |
|---|---|
| 공용(다른 단계와 부딪힐 수 있음) | `mcp.rs`, `tools.rs`, `engine.rs`, `script/mod.rs`, `runner.rs`(허용 도구 시험 1064-1079), `approvals.rs`, `approvals/kinds.rs`, `admin/mod.rs`, `admin/snapshot.rs`, `admin/derive.rs`, `app.rs`, `config.rs`, `lucia-store/src/lib.rs`와 migrations(다음 번호 0044. 0043은 B2의 것으로 미배포이고 A3·B3와 번호가 겹칠 수 있다), `lucia-precheck/src/google/assist.rs`, `totp.rs`, `session.rs`, `web/admin/src/lib/types.gen.ts`, `web/admin/fixtures/pages/*.json`, `docs/STATUS.md`, `CLAUDE.md`(점검 명령 줄 76-78) |
| C2 중심 | `browser/sites.rs`, `browser/logins.rs`, `browser/sandbox.rs`, `browser/mod.rs`, `browser/tools.rs`, `browser/devcheck.rs`, `lucia-store/src/site_accounts.rs`, `admin/logins.rs`, `web/admin/src/pages/Logins.svelte`, 새 레시피 모듈과 새 마이그레이션 |

## 5. 건드릴 시험과 수용 기준

**시험**
- `browser/logins.rs`: `first_login_goes_through_a_one_time_link_and_is_saved`, `code_step_waits_for_one_code_and_holds_the_browser`, `code_from_the_web_link_logs_in`, `saved_login_waiting_for_a_code_is_not_logged_in`, `generic_sites_are_bound_to_their_https_origin`, `legacy_saved_logins_become_accounts_once`, `logins_that_leave_the_realm_stop_and_ask`, `first_login_catches_a_marker_and_rejection_marks_expired`.
- `logins.rs`의 보조 `assert_absent_from_store`(2693)는 비밀이 저장소에 없는지 보는 기존 도구라 새 시험이 쓸 수 있다.
- `browser/sites.rs`: `builtin_profile_paths_and_credential_name`(254), `host_patterns`.
- `browser/tools/tests.rs`: `open_checks_the_address_and_login_takes_an_origin`(469), `login_tool_reports_the_input_card_when_the_notify_target_is_an_app`(508), `delegated_sites_log_in_again_without_asking`(1134), `login_grants_on_a_content_host_reach_the_account_that_logs_in_elsewhere`(1201).
- `approvals/tests.rs`: `login_code_card_takes_a_value_once_and_never_records_it`(1308), `login_realm_cards_show_the_host_and_add_it_once`(648), `site_login_approvals_use_their_own_card_and_executor`(584).
- `mcp.rs`: `browser_open_gates_wraps_and_requests_login`(10288)와 `browser_server`(11871)를 쓰는 시험.
- `tools.rs:807, 848`(도구 선언 점검), `session.rs:602~`.
- `admin/tests.rs`: `logins_page_edits_labels_realms_and_state`(2011), `site_login_link_works_once_without_a_session`(2103). `admin/logins.rs:275`(`extra_names_states_and_realms_without_secrets`). `web/admin/tests/logins.test.ts`. `lucia-store/src/site_accounts.rs`의 시험.
- `lucia-precheck/src/google/tests.rs`와 `assist/tests.rs`(새 메일 읽기 함수를 더할 때). `devcheck.rs`의 `LUCIA_BROWSER_CHECK_ONLY` 분기(새 `recipe` 분기 후보)와 OTP 구간(1680-1702).

**수용 기준**
- 계획서 §7의 C2 줄에는 수용 문장이 없다. 결정 0080 머리는 C2를 같은 문서에 이어 적는다고 한다.
- 근거가 되는 것은 §2 "C. 로그인"이다. 비밀번호·TOTP 비밀·인증 코드가 모델 입력, 로그, 활동 기록, 레시피에 없다(시험으로 확인). 비밀번호는 확인한 영역 안에서만 들어간다. 선택 단계가 앞에 있는 사이트가 풀린다. 사람이 필요한 것만 사람에게 간다.
- PR4와 PR7의 통과·실패 조건은 위 §1에 적었다.

## 6. 열린 물음과 위험

1. **단계 기계의 소속.** `do_login`이 한 호출짜리 덩어리다. 단계 단위로 쪼개는 것은 `sandbox.rs`의 가장 큰 수술이다. 판정은 C1의 표지(쿠키 이름 하나)뿐이라, 계획서 6.3의 "요소·주소" 표지는 형식이 아직 없다.
2. **모델이 짚는 이름.** `Element.r`은 화면마다 새로 매겨지고 프레임 요소는 참조가 없다(결정 0023). 레시피에 저장할 오래 가는 지정 방법(선택자, 역할+라벨, 프레임 순번)을 정해야 한다. 이것이 PR4의 핵심이다. 비밀 자리는 "여기에 비밀번호"를 가리키는 것이라 값이 없는 지정이다.
3. **내장 사이트 이전의 부작용.**
   - `config.rs:729`의 `select()`가 설정의 `browser.sites`를 검증하므로, `builtin()`을 없애면 운영 설정이 시작 때 거절될 수 있다(운영 설정은 읽지 않아 확인하지 못했다).
   - `logins.rs:442`는 `quasarzone` 행의 `site`가 호스트가 아니라서 `https://quasarzone/`로 떨어진다. 계정 행의 이전과 `login_url` 채우기가 필요하다.
   - `!auto`에 걸린 동작이 있다. 성공 판정(`sandbox.rs:4023, 4242-4252`), 페이지를 열다 로그인으로 튕기면 바로 로그인을 청하는 것(`tools.rs:1443, 1469`: 일반 프로필은 이 감지가 없다), `credential_name`의 `site-quasarzone`(`sites.rs:153`, 이름을 바꾸면 저장된 비밀번호를 잃는다).
4. **메일 읽기 위반.** `looks_sensitive`가 OTP 메일을 일부러 숨긴다. 데몬 전용 읽기는 이를 우회하되 반환값이 모델 도구로 새지 않아야 한다. `assist.rs`와 `mail_read`가 같은 모듈을 공유한다. 발송 후 Gmail에 보이기까지의 지연은 PR7이 정한다.
5. **TOTP 한계.** 6자리·SHA1·30초만 된다. 8자리·SHA256 사이트는 못 한다. 동시에 `verify`의 재사용 방지(`last_used`)는 관리 화면용이다. 같은 칸에서 재시도하면 코드가 같아 거절될 수 있다.
6. **관리 화면의 비밀 입력.** `admin/logins.rs:3-7`은 "비밀번호를 받지 않는다"고 적었다. TOTP 비밀을 이 화면에서 받으려면 그 문구와 `local_only`(`admin/mod.rs:4349`처럼 LAN만) 여부를 정해야 한다.
7. **코드 대기 칸이 하나뿐.** `SiteLogins.code`(단일)라 둘 이상의 계정이 동시에 코드를 기다리면 덮어쓴다. 또 브라우저가 하나라 TOTP·메일 자동 입력도 `claim()` 경쟁을 만든다.
8. **프레임·새 창 코드 칸.** 지금은 최상위에서만 찾는다. 자동 수단도 같은 한계를 물려받는다. 풀지 정해야 한다.
9. **번호와 문서.** 마이그레이션 번호가 다른 갈래와 겹칠 수 있다. 계획서 §7과 결정 0080 머리(C2는 이 문서에 잇는다)가 새 결정 번호를 요구하는지 불명확하다. `web/admin/fixtures/pages/*.json` 갱신이 따른다.
